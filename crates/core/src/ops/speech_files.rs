//! Sintesi vocale in file (ADR 0039): dalla pagina, dallo strumento
//! `create_audio` e da `POST /v1/audio/speech`. La coda e il thread sono in
//! `voice/files.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transcription::JobPhase;
use crate::voice::encode::AudioFormat;
use crate::voice::files::{self, Plan, SpeechJob, SpeechJobInfo, SpeechSource};
use crate::voice::speech_text::{self, SpeechLanguage};
use crate::voice::{self, PIPER_VOICES, SynthVoice, VoiceEngine, VoiceRef, windows_tts};
use crate::*;

/// I file temporanei dell'API stanno in `tmp/` con questo prefisso.
const API_TMP_PREFIX: &str = "sintesi-";
/// Il file di testo più grande che si apre nella pagina.
const MAX_TEXT_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Quante frasi si fanno sentire con "Ascolta".
const PREVIEW_SENTENCES: usize = 3;
/// La chiave della lettura di prova, tra quelle della voce.
pub const PREVIEW_KEY: &str = "sintesi-anteprima";
/// I nomi delle voci di OpenAI: un programma scritto per OpenAI li manda
/// così come sono, e con l'app valgono "la voce della lingua del testo".
const OPENAI_VOICES: &[&str] = &[
    "alloy", "ash", "ballad", "coral", "echo", "fable", "onyx", "nova", "sage", "shimmer", "verse",
    "marin", "cedar",
];

/// Che cosa dire e dove.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpeechFileRequest {
    /// Testo semplice o Markdown.
    pub text: String,
    /// Il file da creare. L'estensione decide il formato, se `format` manca.
    pub destination: String,
    pub format: Option<AudioFormat>,
    /// `None` = la voce scelta per la lingua del testo.
    pub voice: Option<VoiceRef>,
    /// `it` o `en`; `None` = dedotta dal testo.
    pub language: Option<String>,
    /// `None` = la velocità delle impostazioni.
    pub rate: Option<f32>,
}

/// Una voce utilizzabile, per la pagina e per `GET /api/voices`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SpeechVoice {
    pub engine: VoiceEngine,
    pub id: String,
    pub name: String,
    pub language: String,
    pub license: Option<&'static str>,
    pub license_url: Option<&'static str>,
    /// La licenza permette l'uso commerciale (`None` = da verificare: le voci di Windows).
    pub commercial: Option<bool>,
}

/// Il file di un lavoro dell'API, letto e già cancellato.
pub struct SpeechAudio {
    pub bytes: Vec<u8>,
    pub format: AudioFormat,
}

impl Core {
    /// I lavori della sintesi in file.
    pub fn speech_jobs(&self) -> Vec<SpeechJobInfo> {
        self.speech_files.list()
    }

    pub fn cancel_speech_job(&self, id: u64) {
        self.speech_files.cancel(id);
    }

    /// Toglie un lavoro concluso dall'elenco (uno in corso lo ferma soltanto).
    pub fn dismiss_speech_job(&self, id: u64) {
        self.speech_files.dismiss(id);
    }

    /// Il file di un lavoro finito, se c'è ancora: per mostrarlo in Esplora
    /// file. Il percorso lo decide il nucleo, mai l'interfaccia.
    pub fn speech_job_file(&self, id: u64) -> Result<PathBuf> {
        self.speech_files
            .list()
            .into_iter()
            .find(|j| j.id == id && j.phase == JobPhase::Done && j.source != SpeechSource::Api)
            .map(|j| PathBuf::from(j.destination))
            .filter(|p| p.is_file())
            .ok_or_else(|| Error::msg("Il file audio non c'è più."))
    }

    /// Le voci con cui si può creare un file: quelle di Windows e le Piper scaricate.
    pub fn speech_voices(&self) -> Vec<SpeechVoice> {
        windows_tts::init_thread();
        let mut out: Vec<SpeechVoice> = windows_tts::voices()
            .unwrap_or_default()
            .into_iter()
            .map(|v| SpeechVoice {
                engine: VoiceEngine::Windows,
                language: v
                    .language
                    .split('-')
                    .next()
                    .unwrap_or_default()
                    .to_lowercase(),
                id: v.id,
                name: v.name,
                license: None,
                license_url: None,
                commercial: None,
            })
            .collect();
        if voice::sherpa_installed(&self.data_dir) {
            out.extend(
                PIPER_VOICES
                    .iter()
                    .filter(|v| voice::piper_files(&self.data_dir, v.id).is_some())
                    .map(|v| SpeechVoice {
                        engine: VoiceEngine::Piper,
                        id: v.id.to_string(),
                        name: v.name.to_string(),
                        language: v.language.to_string(),
                        license: Some(v.license),
                        license_url: Some(v.license_url),
                        commercial: Some(v.commercial),
                    }),
            );
            let fallback = voice::any_espeak_data(&self.data_dir);
            out.extend(
                self.custom_voices()
                    .into_iter()
                    .filter(|v| {
                        let dir = voice::custom_voice_dir(&self.data_dir, v);
                        voice::sherpa::TtsModelFiles::find(&dir, fallback.as_deref()).is_some()
                    })
                    .map(|v| SpeechVoice {
                        engine: VoiceEngine::Custom,
                        id: v.id,
                        name: v.name,
                        language: v.language,
                        license: None,
                        license_url: None,
                        commercial: None,
                    }),
            );
            let custom_cloning = self.custom_cloning_model();
            if voice::pocket_files(&self.data_dir, custom_cloning.as_deref()).is_some() {
                out.extend(
                    self.voice_samples()
                        .into_iter()
                        .filter(|v| voice::voice_sample_wav(&self.data_dir, &v.id).is_file())
                        .map(|v| SpeechVoice {
                            engine: VoiceEngine::Sample,
                            id: v.id,
                            name: v.name,
                            language: v.language,
                            license: None,
                            license_url: None,
                            commercial: None,
                        }),
                );
            }
        }
        out
    }

    /// Il testo di un file `.txt` o `.md`, per la pagina.
    pub fn read_speech_text(&self, path: &Path) -> Result<String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(ext.as_str(), "txt" | "md" | "markdown") {
            return Err(Error::msg("Si possono aprire solo file .txt e .md."));
        }
        if std::fs::metadata(path)?.len() > MAX_TEXT_FILE_BYTES {
            return Err(Error::msg(too_long()));
        }
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::msg("Il file non è in UTF-8: salvalo in UTF-8 e riprova."))?;
        let text = text.trim_start_matches('\u{feff}').to_string();
        if text.chars().count() > files::MAX_CHARS {
            return Err(Error::msg(too_long()));
        }
        Ok(text)
    }

    /// Mette in coda la creazione di un file audio e ne restituisce il numero.
    pub fn start_speech_file(&self, request: &SpeechFileRequest) -> Result<u64> {
        self.queue_speech(request, SpeechSource::Page, None)
    }

    /// Fa sentire l'inizio del testo con la voce e la velocità scelte.
    pub fn preview_speech_file(&self, request: &SpeechFileRequest) -> Result<()> {
        let prepared = self.prepare_speech(request)?;
        let text: Vec<String> = prepared
            .units
            .iter()
            .take(PREVIEW_SENTENCES)
            .map(|u| u.text.clone())
            .collect();
        // Una chiave nuova ogni volta: "Ascolta" di nuovo riparte da capo.
        self.stop_reading();
        self.speak_with(
            PREVIEW_KEY,
            &text.join(" "),
            true,
            Some((prepared.voice, prepared.rate)),
        )
    }

    /// Lo strumento `create_audio`: crea il file nella cartella concessa e
    /// aspetta che sia pronto. Il percorso è già stato controllato.
    pub(crate) async fn run_create_audio_tool(
        &self,
        call: &tools::ToolCall,
        folders: &[PathBuf],
    ) -> tools::ToolOutput {
        let result = async {
            let args = &call.arguments;
            let get = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
            let text = get("text").ok_or_else(|| Error::msg("Manca il parametro \"text\"."))?;
            let path = get("path").ok_or_else(|| Error::msg("Manca il parametro \"path\"."))?;
            let initial = tools::files::resolve(&path, folders)?;
            if initial.is_dir() {
                return Err(Error::msg("La destinazione è una cartella, non un file."));
            }
            let format_arg = get("format").and_then(|f| match f.to_ascii_lowercase().as_str() {
                "wav" => Some(AudioFormat::Wav),
                "mp3" => Some(AudioFormat::Mp3),
                _ => None,
            });
            let effective_format = format_arg
                .or_else(|| AudioFormat::from_extension(&initial))
                .unwrap_or_default();
            let with_ext = with_audio_extension(initial, effective_format);
            // Ri-controlla il percorso dopo aver aggiunto l'estensione (evita che `.` diventi `cartella.mp3` fuori confine).
            let destination = tools::files::resolve(&with_ext.to_string_lossy(), folders)?;
            if destination.is_dir() {
                return Err(Error::msg("La destinazione è una cartella, non un file."));
            }
            let voice = match get("voice").filter(|v| !v.trim().is_empty()) {
                Some(name) => self.find_voice(&name)?,
                None => None,
            };
            let request = SpeechFileRequest {
                text,
                destination: destination.to_string_lossy().into_owned(),
                format: format_arg,
                voice,
                language: get("language"),
                rate: args.get("speed").and_then(Value::as_f64).map(|s| s as f32),
            };
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let id = self.queue_speech(&request, SpeechSource::Tool, Some(sender))?;
            let finished = WaitGuard::new(self, id).wait(receiver).await?;
            // Le due frasi per intero: l'interfaccia le traduce (locales/core-en.ts).
            Ok::<_, Error>(format!(
                "Creato il file audio {} ({}).",
                tools::files::shown(&finished.path, folders),
                duration_text(finished.audio_secs)
            ))
        }
        .await;
        match result {
            Ok(text) => tools::ToolOutput::ok(text),
            Err(e) => tools::ToolOutput::error(e.to_string()),
        }
    }

    /// `POST /v1/audio/speech`: crea il file in `tmp/`, lo legge e lo cancella.
    pub async fn speech_to_bytes(
        &self,
        text: &str,
        voice: Option<&str>,
        format: AudioFormat,
        rate: Option<f32>,
    ) -> Result<SpeechAudio> {
        let voice = match voice {
            Some(name) => self.find_voice(name)?,
            None => None,
        };
        static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = self.data_dir.join("tmp");
        crate::instance::ensure_private_dir(&dir)?;
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let destination = dir.join(format!(
            "{API_TMP_PREFIX}{unique}-{seq}.{}",
            format.extension()
        ));
        let request = SpeechFileRequest {
            text: text.to_string(),
            destination: destination.to_string_lossy().into_owned(),
            format: Some(format),
            voice,
            language: None,
            rate,
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let id = self.queue_speech(&request, SpeechSource::Api, Some(sender))?;
        let finished = WaitGuard::new(self, id).wait(receiver).await?;
        let path = finished.path.clone();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path))
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let _ = std::fs::remove_file(&finished.path);
        // Il file non esiste più: nell'elenco resta solo come lavoro fatto.
        self.speech_files.dismiss(id);
        Ok(SpeechAudio {
            bytes: bytes?,
            format,
        })
    }

    /// Cancella i file temporanei dell'API rimasti da una chiusura improvvisa
    /// (dalla manutenzione, solo a coda vuota).
    pub(crate) fn clean_speech_tmp(&self) {
        let busy = self
            .speech_files
            .list()
            .iter()
            .any(|j| matches!(j.phase, JobPhase::Queued | JobPhase::Running));
        if busy {
            return;
        }
        let Ok(entries) = std::fs::read_dir(self.data_dir.join("tmp")) else {
            return;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(API_TMP_PREFIX)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Una voce dal suo nome per lo strumento e per l'API: l'id di una voce
    /// Piper o di Windows, oppure il nome mostrato ("Paola", "Microsoft
    /// Elsa"). `auto` e i nomi delle voci di OpenAI = la voce della lingua.
    pub fn find_voice(&self, name: &str) -> Result<Option<VoiceRef>> {
        let wanted = name.trim().to_lowercase();
        if wanted.is_empty() || wanted == "auto" || OPENAI_VOICES.contains(&wanted.as_str()) {
            return Ok(None);
        }
        let voices = self.speech_voices();
        let found = voices
            .iter()
            .find(|v| v.id.to_lowercase() == wanted)
            .or_else(|| voices.iter().find(|v| v.name.to_lowercase() == wanted))
            .or_else(|| {
                voices.iter().find(|v| {
                    v.name
                        .to_lowercase()
                        .split_whitespace()
                        .any(|w| w == wanted)
                })
            });
        match found {
            Some(v) => Ok(Some(VoiceRef {
                engine: v.engine,
                id: v.id.clone(),
            })),
            None => Err(Error::msg(format!(
                "Voce sconosciuta: {name}. Le voci disponibili: {}.",
                voices
                    .iter()
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    /// Controlla la richiesta, sceglie lingua e voce e divide il testo.
    fn prepare_speech(&self, request: &SpeechFileRequest) -> Result<Prepared> {
        if request.text.chars().count() > files::MAX_CHARS {
            return Err(Error::msg(too_long()));
        }
        let fallback = self.reading_fallback_language();
        let unwrapped = files::unwrap_paragraphs(&request.text);
        let language = match request.language.as_deref().map(str::trim) {
            Some(code) if !code.is_empty() && code != "auto" => SpeechLanguage::from_code(code)
                .ok_or_else(|| Error::msg("Lingua non disponibile: scegli italiano o inglese."))?,
            _ => {
                let preview = speech_text::to_speech(&unwrapped, fallback);
                speech_text::guess_language(&preview).unwrap_or(fallback)
            }
        };
        let text = speech_text::to_speech(&format!("{unwrapped}\n"), language);
        let units = files::units(&text);
        if units.is_empty() {
            return Err(Error::msg("Non c'è niente da leggere in questo testo."));
        }
        let (voice, voice_name) = match &request.voice {
            Some(chosen) => (self.resolve_voice(chosen)?, self.voice_name(chosen)),
            None => {
                let voice = self.reading_voice(language)?;
                let name = match &voice {
                    SynthVoice::Windows(id) => self.voice_name(&VoiceRef {
                        engine: VoiceEngine::Windows,
                        id: id.clone(),
                    }),
                    SynthVoice::Sherpa {
                        files,
                        reference_wav,
                        ..
                    } => {
                        if let Some(wav) = reference_wav {
                            self.voice_samples()
                                .into_iter()
                                .find(|s| voice::voice_sample_wav(&self.data_dir, &s.id) == *wav)
                                .map(|s| s.name)
                                .unwrap_or_default()
                        } else if let voice::sherpa::TtsModelFiles::Vits(vits) = files.as_ref() {
                            PIPER_VOICES
                                .iter()
                                .find(|v| {
                                    voice::piper_files(&self.data_dir, v.id).as_ref() == Some(vits)
                                })
                                .map(|v| v.name.to_string())
                                .or_else(|| {
                                    let fallback = voice::any_espeak_data(&self.data_dir);
                                    self.custom_voices()
                                        .into_iter()
                                        .find(|v| {
                                            let dir = voice::custom_voice_dir(&self.data_dir, v);
                                            voice::sherpa::TtsModelFiles::find(
                                                &dir,
                                                fallback.as_deref(),
                                            )
                                            .as_ref()
                                                == Some(files.as_ref())
                                        })
                                        .map(|v| v.name)
                                })
                                .unwrap_or_default()
                        } else {
                            let fallback = voice::any_espeak_data(&self.data_dir);
                            self.custom_voices()
                                .into_iter()
                                .find(|v| {
                                    let dir = voice::custom_voice_dir(&self.data_dir, v);
                                    voice::sherpa::TtsModelFiles::find(&dir, fallback.as_deref())
                                        .as_ref()
                                        == Some(files.as_ref())
                                })
                                .map(|v| v.name)
                                .unwrap_or_default()
                        }
                    }
                };
                (voice, name)
            }
        };
        let rate = request
            .rate
            .unwrap_or_else(|| self.voice_settings().rate)
            .clamp(0.5, 2.0);
        Ok(Prepared {
            units,
            voice,
            voice_name,
            rate,
            language,
        })
    }

    fn voice_name(&self, voice: &VoiceRef) -> String {
        match voice.engine {
            VoiceEngine::Piper => voice::piper_voice(&voice.id)
                .map(|v| v.name.to_string())
                .unwrap_or_else(|| voice.id.clone()),
            VoiceEngine::Custom => self
                .custom_voices()
                .into_iter()
                .find(|v| v.id == voice.id)
                .map(|v| v.name)
                .unwrap_or_else(|| voice.id.clone()),
            VoiceEngine::Sample => self
                .voice_samples()
                .into_iter()
                .find(|v| v.id == voice.id)
                .map(|v| v.name)
                .unwrap_or_else(|| voice.id.clone()),
            VoiceEngine::Windows => {
                windows_tts::init_thread();
                windows_tts::voices()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|v| v.id == voice.id)
                    .map(|v| v.name)
                    .unwrap_or_else(|| voice.id.clone())
            }
        }
    }

    fn queue_speech(
        &self,
        request: &SpeechFileRequest,
        source: SpeechSource,
        notify: Option<tokio::sync::oneshot::Sender<Result<files::Finished>>>,
    ) -> Result<u64> {
        let destination = PathBuf::from(request.destination.trim());
        if request.destination.trim().is_empty() || !destination.is_absolute() {
            return Err(Error::msg("Scegli dove salvare il file audio."));
        }
        if destination.is_dir() {
            return Err(Error::msg("La destinazione è una cartella, non un file."));
        }
        let format = request
            .format
            .or_else(|| AudioFormat::from_extension(&destination))
            .unwrap_or_default();
        let destination = with_audio_extension(destination, format);
        if destination.is_dir() {
            return Err(Error::msg("La destinazione è una cartella, non un file."));
        }
        if !destination.parent().is_some_and(Path::is_dir) {
            return Err(Error::msg(
                "La cartella in cui salvare il file audio non esiste.",
            ));
        }
        let prepared = self.prepare_speech(request)?;
        let total = prepared.units.len() as u32;
        self.speech_files.push(SpeechJob {
            info: SpeechJobInfo {
                id: 0,
                destination: destination.to_string_lossy().into_owned(),
                file_name: destination
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                format,
                phase: JobPhase::Queued,
                done: 0,
                total,
                audio_secs: 0.0,
                elapsed_secs: 0.0,
                voice_name: prepared.voice_name,
                language: prepared.language.code().to_string(),
                source,
                size_bytes: None,
                error: None,
            },
            plan: Some(Plan {
                units: prepared.units,
                voice: prepared.voice,
                rate: prepared.rate,
                destination,
            }),
            cancel: std::sync::Arc::new(AtomicBool::new(false)),
            started: None,
            notify,
        })
    }
}

struct Prepared {
    units: Vec<files::Unit>,
    voice: SynthVoice,
    voice_name: String,
    rate: f32,
    language: SpeechLanguage,
}

/// Aspetta un lavoro; se chi aspetta se ne va (risposta interrotta, client
/// dell'API che chiude), il lavoro si ferma.
struct WaitGuard<'a> {
    core: &'a Core,
    id: u64,
    done: bool,
}

impl<'a> WaitGuard<'a> {
    fn new(core: &'a Core, id: u64) -> Self {
        Self {
            core,
            id,
            done: false,
        }
    }

    async fn wait(
        mut self,
        receiver: tokio::sync::oneshot::Receiver<Result<files::Finished>>,
    ) -> Result<files::Finished> {
        let result = receiver
            .await
            .unwrap_or_else(|_| Err(Error::msg("il thread della sintesi vocale si è fermato")));
        self.done = true;
        result
    }
}

impl Drop for WaitGuard<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.core.speech_files.cancel(self.id);
        }
    }
}

fn too_long() -> String {
    format!(
        "Il testo è troppo lungo: al massimo {} caratteri (circa 3-4 ore di parlato).",
        files::MAX_CHARS
    )
}

/// L'estensione segue il formato: "voce" diventa "voce.mp3" e "voce.wav",
/// chiesto in MP3, "voce.mp3" (non "voce.wav.mp3"). Il file resta nella
/// stessa cartella: cambia solo il nome.
fn with_audio_extension(destination: PathBuf, format: AudioFormat) -> PathBuf {
    match AudioFormat::from_extension(&destination) {
        Some(current) if current == format => destination,
        Some(_) => destination.with_extension(format.extension()),
        None => {
            let mut name = destination.file_name().unwrap_or_default().to_os_string();
            name.push(".");
            name.push(format.extension());
            destination.with_file_name(name)
        }
    }
}

/// "3 min 20 s", "45 s".
fn duration_text(secs: f64) -> String {
    let secs = secs.round() as u64;
    match (secs / 3600, secs % 3600 / 60, secs % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durate() {
        assert_eq!(duration_text(45.2), "45 s");
        assert_eq!(duration_text(200.0), "3 min 20 s");
        assert_eq!(duration_text(3_725.0), "1 h 2 min");
    }

    #[test]
    fn l_estensione_segue_il_formato() {
        let path = |p: &str| PathBuf::from(p);
        let mp3 = AudioFormat::Mp3;
        assert_eq!(
            with_audio_extension(path(r"C:\a\voce"), mp3),
            path(r"C:\a\voce.mp3")
        );
        assert_eq!(
            with_audio_extension(path(r"C:\a\voce.mp3"), mp3),
            path(r"C:\a\voce.mp3")
        );
        assert_eq!(
            with_audio_extension(path(r"C:\a\voce.WAV"), mp3),
            path(r"C:\a\voce.mp3")
        );
        assert_eq!(
            with_audio_extension(path(r"C:\a\voce.wav"), AudioFormat::Wav),
            path(r"C:\a\voce.wav")
        );
        // Un'estensione che non è audio resta nel nome.
        assert_eq!(
            with_audio_extension(path(r"C:\a\cap.1"), mp3),
            path(r"C:\a\cap.1.mp3")
        );
    }
}
