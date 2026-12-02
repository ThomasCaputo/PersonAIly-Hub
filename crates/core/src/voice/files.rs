//! La sintesi vocale in file (ADR 0039): i lavori in coda e il thread che li
//! esegue, con la sua istanza della voce, separata da quella che legge in
//! chat. I metodi di [`Core`](crate::Core) sono in `ops/speech_files.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::encode::{self, AudioFormat, AudioWriter};
use super::{SynthVoice, lock, say, sherpa, windows_tts};
use crate::error::{Error, Result};
use crate::transcription::JobPhase;

/// Il testo più lungo che si accetta (circa 3-4 ore di parlato).
pub const MAX_CHARS: usize = 200_000;
/// La voce del thread si chiude dopo questo tempo a coda vuota.
const IDLE: Duration = Duration::from_secs(30);
/// Le pause dopo una frase e dopo un paragrafo.
const SENTENCE_PAUSE: f32 = 0.15;
const PARAGRAPH_PAUSE: f32 = 0.5;
/// I lavori conclusi che restano nell'elenco.
const MAX_FINISHED: usize = 20;

/// Da dove arriva un lavoro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechSource {
    /// La pagina Sintesi vocale.
    Page,
    /// Lo strumento `create_audio` di un modello.
    Tool,
    /// `POST /v1/audio/speech` dell'API locale.
    Api,
}

/// Un lavoro come lo vede l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechJobInfo {
    pub id: u64,
    /// Il file che si crea (per l'API, un file temporaneo).
    pub destination: String,
    pub file_name: String,
    pub format: AudioFormat,
    pub phase: JobPhase,
    /// Frasi dette e frasi in tutto.
    pub done: u32,
    pub total: u32,
    /// Secondi di audio già scritti.
    pub audio_secs: f64,
    /// Da quanto lavora.
    pub elapsed_secs: f64,
    pub voice_name: String,
    /// `it` o `en`.
    pub language: String,
    pub source: SpeechSource,
    /// La dimensione del file finito.
    pub size_bytes: Option<u64>,
    pub error: Option<String>,
}

/// Un pezzo da dire, con la pausa che lo segue.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Unit {
    pub text: String,
    pub pause: f32,
}

/// Ciò che serve al thread per un lavoro.
pub(crate) struct Plan {
    pub units: Vec<Unit>,
    pub voice: SynthVoice,
    pub rate: f32,
    pub destination: PathBuf,
}

/// Il risultato di un lavoro finito, per chi lo aspetta (strumento, API).
#[derive(Debug, Clone)]
pub(crate) struct Finished {
    pub path: PathBuf,
    pub audio_secs: f64,
}

pub(crate) struct SpeechJob {
    pub info: SpeechJobInfo,
    pub plan: Option<Plan>,
    pub cancel: Arc<AtomicBool>,
    pub started: Option<Instant>,
    pub notify: Option<tokio::sync::oneshot::Sender<Result<Finished>>>,
}

#[derive(Default)]
pub(crate) struct SpeechFilesState {
    pub jobs: Arc<Mutex<Vec<SpeechJob>>>,
    pub next_id: AtomicU64,
    pub worker: Mutex<Option<Sender<u64>>>,
}

impl SpeechFilesState {
    /// Mette in coda un lavoro già preparato; restituisce il suo numero.
    pub fn push(&self, mut job: SpeechJob) -> Result<u64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        job.info.id = id;
        {
            let mut jobs = lock(&self.jobs);
            // I lavori conclusi più vecchi lasciano il posto ai nuovi.
            let finished =
                |j: &SpeechJob| !matches!(j.info.phase, JobPhase::Queued | JobPhase::Running);
            while jobs.iter().filter(|j| finished(j)).count() >= MAX_FINISHED {
                let Some(oldest) = jobs.iter().position(finished) else {
                    break;
                };
                jobs.remove(oldest);
            }
            jobs.push(job);
        }
        let sender = self.worker()?;
        sender
            .send(id)
            .map_err(|_| Error::msg("il thread della sintesi vocale si è fermato"))?;
        Ok(id)
    }

    fn worker(&self) -> Result<Sender<u64>> {
        let mut worker = lock(&self.worker);
        if let Some(sender) = worker.as_ref() {
            return Ok(sender.clone());
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let jobs = self.jobs.clone();
        std::thread::Builder::new()
            .name("sintesi-file".into())
            .spawn(move || work(receiver, jobs))
            .map_err(|e| Error::msg(e.to_string()))?;
        *worker = Some(sender.clone());
        Ok(sender)
    }

    pub fn list(&self) -> Vec<SpeechJobInfo> {
        lock(&self.jobs)
            .iter()
            .map(|j| {
                let mut info = j.info.clone();
                if let Some(started) = j.started
                    && info.phase == JobPhase::Running
                {
                    info.elapsed_secs = started.elapsed().as_secs_f64();
                }
                info
            })
            .collect()
    }

    pub fn cancel(&self, id: u64) {
        if let Some(job) = lock(&self.jobs).iter().find(|j| j.info.id == id) {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn dismiss(&self, id: u64) {
        self.cancel(id);
        lock(&self.jobs).retain(|j| {
            j.info.id != id || matches!(j.info.phase, JobPhase::Queued | JobPhase::Running)
        });
    }
}

/// Il file temporaneo accanto alla destinazione, rinominato alla fine.
pub(crate) fn part_path(destination: &std::path::Path) -> PathBuf {
    let mut name = destination.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    destination.with_file_name(name)
}

/// Il thread dei file: un lavoro alla volta, nell'ordine d'arrivo.
fn work(ids: Receiver<u64>, jobs: Arc<Mutex<Vec<SpeechJob>>>) {
    windows_tts::init_thread();
    let mut windows: Option<windows_tts::Synth> = None;
    let mut library: Option<Arc<sherpa::Library>> = None;
    let mut piper: Option<sherpa::Voice> = None;
    loop {
        let id = match ids.recv_timeout(IDLE) {
            Ok(id) => id,
            Err(RecvTimeoutError::Timeout) => {
                // Coda vuota da un po': la voce lascia la memoria.
                piper = None;
                windows = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let taken = {
            let mut jobs = lock(&jobs);
            jobs.iter_mut().find(|j| j.info.id == id).and_then(|job| {
                let plan = job.plan.take()?;
                if job.cancel.load(Ordering::SeqCst) {
                    job.info.phase = JobPhase::Cancelled;
                    return None;
                }
                job.info.phase = JobPhase::Running;
                job.started = Some(Instant::now());
                Some((plan, job.cancel.clone(), job.info.format))
            })
        };
        let Some((plan, cancel, format)) = taken else {
            finish(&jobs, id, Err(Error::msg("Interrotto.")), true);
            continue;
        };
        let result = run(
            &plan,
            format,
            &cancel,
            &mut windows,
            &mut library,
            &mut piper,
            |done, secs| {
                if let Some(job) = lock(&jobs).iter_mut().find(|j| j.info.id == id) {
                    job.info.done = done;
                    job.info.audio_secs = secs;
                }
            },
        );
        let cancelled = cancel.load(Ordering::SeqCst);
        finish(&jobs, id, result, cancelled);
    }
}

/// Segna la fine di un lavoro e avvisa chi lo aspetta.
fn finish(jobs: &Mutex<Vec<SpeechJob>>, id: u64, result: Result<Finished>, cancelled: bool) {
    let mut jobs = lock(jobs);
    let Some(job) = jobs.iter_mut().find(|j| j.info.id == id) else {
        return;
    };
    if let Some(started) = job.started {
        job.info.elapsed_secs = started.elapsed().as_secs_f64();
    }
    // Un'interruzione arrivata a file già finito non conta: il file c'è.
    let result = match result {
        Err(_) if cancelled => {
            job.info.phase = JobPhase::Cancelled;
            Err(Error::msg(
                "La creazione del file audio è stata interrotta.",
            ))
        }
        Ok(done) => {
            job.info.phase = JobPhase::Done;
            job.info.size_bytes = std::fs::metadata(&done.path).ok().map(|m| m.len());
            crate::log::info(format!(
                "sintesi in file: {:.0} s di audio in {:.0} s",
                done.audio_secs, job.info.elapsed_secs
            ));
            Ok(done)
        }
        Err(e) => {
            crate::log::error(format!("sintesi in file: {e}"));
            job.info.phase = JobPhase::Failed;
            job.info.error = Some(e.to_string());
            Err(e)
        }
    };
    if let Some(notify) = job.notify.take() {
        let _ = notify.send(result);
    }
}

/// Dice tutte le frasi e le scrive nel file `.part`, poi lo rinomina.
fn run(
    plan: &Plan,
    format: AudioFormat,
    cancel: &AtomicBool,
    windows: &mut Option<windows_tts::Synth>,
    library: &mut Option<Arc<sherpa::Library>>,
    piper: &mut Option<sherpa::Voice>,
    mut progress: impl FnMut(u32, f64),
) -> Result<Finished> {
    let part = part_path(&plan.destination);
    // Un `.part` rimasto (o un collegamento con quel nome, che porterebbe la
    // scrittura altrove) si toglie prima di scriverci.
    if std::fs::symlink_metadata(&part).is_ok() {
        std::fs::remove_file(&part)?;
    }
    let mut writer: Option<(Box<dyn AudioWriter>, u32)> = None;
    let mut samples_written: u64 = 0;
    let result = (|| -> Result<()> {
        for (index, unit) in plan.units.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err(Error::msg("interrotto"));
            }
            let (mut audio, rate) =
                say(windows, library, piper, &plan.voice, &unit.text, plan.rate)?;
            let writer_rate = match &writer {
                Some((_, rate)) => *rate,
                None => {
                    writer = Some((encode::create(&part, format, rate)?, rate));
                    rate
                }
            };
            if rate != writer_rate {
                // Non succede con la stessa voce, ma per sicurezza si adatta.
                let mut resampler = crate::audio::Resampler::new(rate, writer_rate);
                let mut out = Vec::new();
                resampler.push(&audio, &mut out);
                resampler.finish(&mut out);
                audio = out;
            }
            let pause = (unit.pause * writer_rate as f32) as usize;
            audio.extend(std::iter::repeat_n(0.0, pause));
            let (open, _) = writer.as_mut().expect("aperto sopra");
            open.write(&audio)?;
            samples_written += audio.len() as u64;
            progress(
                index as u32 + 1,
                samples_written as f64 / f64::from(writer_rate),
            );
        }
        Ok(())
    })();
    let audio_secs = writer
        .as_ref()
        .map_or(0.0, |(_, rate)| samples_written as f64 / f64::from(*rate));
    let result = result.and_then(|()| {
        let (open, _) = writer
            .take()
            .ok_or_else(|| Error::msg("Non c'è niente da leggere in questo testo."))?;
        open.finish()?;
        if plan.destination.exists() {
            std::fs::remove_file(&plan.destination)?;
        }
        std::fs::rename(&part, &plan.destination)?;
        Ok(())
    });
    if result.is_err() {
        drop(writer);
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| Finished {
        path: plan.destination.clone(),
        audio_secs,
    })
}

/// Il testo da dire, diviso in frasi con le loro pause. `text` è già pulito
/// dal Markdown (`speech_text::to_speech`): un paragrafo per riga.
pub(crate) fn units(text: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    for paragraph in text.lines().filter(|l| !l.trim().is_empty()) {
        let (sentences, _) = super::speech_text::sentences(paragraph, 0, true);
        for sentence in sentences {
            out.push(Unit {
                text: sentence,
                pause: SENTENCE_PAUSE,
            });
        }
        if let Some(last) = out.last_mut() {
            last.pause = PARAGRAPH_PAUSE;
        }
    }
    out
}

/// Riunisce le righe spezzate a mano di uno stesso paragrafo (un `.txt`
/// scritto a 80 colonne, o un Markdown con gli a capo morbidi): altrimenti
/// ogni riga diventerebbe un paragrafo, con la sua pausa e il suo punto.
/// Blocchi di codice, titoli, elenchi, citazioni, tabelle e formule restano
/// come sono.
pub fn unwrap_paragraphs(text: &str) -> String {
    let block_start = |line: &str| {
        let t = line.trim_start();
        t.starts_with('#')
            || t.starts_with("- ")
            || t.starts_with("* ")
            || t.starts_with("+ ")
            || t.starts_with('>')
            || t.starts_with('|')
            || t.starts_with("```")
            || t.starts_with("~~~")
            || t.starts_with("$$")
            || t.split_once(['.', ')']).is_some_and(|(n, rest)| {
                !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && rest.starts_with(' ')
            })
    };
    let mut out = String::with_capacity(text.len());
    let mut fence = false;
    let mut previous_joinable = false;
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line);
            previous_joinable = false;
            continue;
        }
        if fence {
            out.push('\n');
            out.push_str(line);
            continue;
        }
        if line.trim().is_empty() {
            out.push('\n');
            previous_joinable = false;
            continue;
        }
        if previous_joinable && !block_start(line) {
            out.push(' ');
            out.push_str(line.trim());
        } else {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line);
        }
        // Dopo un titolo o una riga di tabella si va a capo comunque.
        let t = line.trim_start();
        previous_joinable = !(t.starts_with('#') || t.starts_with('|') || t.starts_with("$$"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frasi_e_pause() {
        let units = units("Prima frase. Seconda frase!\nNuovo paragrafo");
        let texts: Vec<_> = units.iter().map(|u| u.text.as_str()).collect();
        assert_eq!(texts, ["Prima frase.", "Seconda frase!", "Nuovo paragrafo"]);
        assert_eq!(units[0].pause, SENTENCE_PAUSE);
        assert_eq!(units[1].pause, PARAGRAPH_PAUSE);
        assert_eq!(units[2].pause, PARAGRAPH_PAUSE);
        assert!(super::units("  \n```").iter().all(|u| !u.text.is_empty()));
    }

    #[test]
    fn righe_spezzate_riunite() {
        let text = "Una frase lunga\nche continua qui.\n\nAltro paragrafo.\n# Titolo\nTesto\n- uno\n- due\n1. primo\n```\nx = 1\ny = 2\n```";
        assert_eq!(
            unwrap_paragraphs(text),
            "Una frase lunga che continua qui.\n\nAltro paragrafo.\n# Titolo\nTesto\n- uno\n- due\n1. primo\n```\nx = 1\ny = 2\n```"
        );
        assert_eq!(unwrap_paragraphs("a\r\nb"), "a b");
    }

    /// Con una voce di Windows vera: si lancia a mano (`--ignored`).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn mp3_con_una_voce_di_windows() {
        windows_tts::init_thread();
        let Some(voice) = windows_tts::voices().unwrap().into_iter().next() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("sintesi-voce-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("prova.mp3");
        let plan = Plan {
            units: units("Ciao, questa è una prova. Seconda frase.\nUn altro paragrafo."),
            voice: SynthVoice::Windows(voice.id),
            rate: 1.0,
            destination: destination.clone(),
        };
        let mut steps = Vec::new();
        let done = run(
            &plan,
            AudioFormat::Mp3,
            &AtomicBool::new(false),
            &mut None,
            &mut None,
            &mut None,
            |n, secs| steps.push((n, secs)),
        )
        .unwrap();
        assert_eq!(steps.len(), 3);
        assert!(done.audio_secs > 2.0, "{} s", done.audio_secs);
        assert!(!part_path(&destination).exists());
        let size = std::fs::metadata(&destination).unwrap().len();
        println!("{:.1} s di audio, {size} byte", done.audio_secs);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_temporaneo_accanto() {
        assert_eq!(
            part_path(std::path::Path::new("C:\\x\\voce.mp3")),
            PathBuf::from("C:\\x\\voce.mp3.part")
        );
    }
}
