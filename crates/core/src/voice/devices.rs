//! Microfono e altoparlante con cpal (ADR 0032). Ogni flusso audio vive nel
//! suo thread, che lo crea e lo chiude: su alcuni sistemi un flusso non si
//! può passare da un thread all'altro.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;

use crate::audio::{Resampler, SAMPLE_RATE};
use crate::error::{Error, Result};

/// Una registrazione dura al massimo 5 minuti.
pub const MAX_RECORDING_SECS: u32 = 5 * 60;
/// Ogni quanto si manda il livello del microfono all'interfaccia.
const LEVEL_EVERY: Duration = Duration::from_millis(50);

/// L'errore di un microfono negato da Windows: l'interfaccia porta alle
/// impostazioni di privacy. Il testo resta scritto per intero (lo cerca la
/// prova delle traduzioni).
#[cfg(windows)]
pub const NOTICE_MIC_DENIED: &str = "Windows non lascia usare il microfono a questa app. Apri Impostazioni → Privacy e sicurezza → Microfono e consenti l'accesso alle app desktop.";
#[cfg(not(windows))]
pub const NOTICE_MIC_DENIED: &str = "Il sistema non lascia usare il microfono a questa app. Controlla i permessi del microfono nelle impostazioni audio di sistema.";

/// Un dispositivo audio, come lo mostra l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    /// L'identificatore che si salva nelle impostazioni.
    pub id: String,
    pub name: String,
}

/// Microfoni e altoparlanti del sistema.
pub fn list(input: bool) -> Vec<AudioDevice> {
    let host = cpal::default_host();
    let devices = if input {
        host.input_devices().map(|d| d.collect::<Vec<_>>())
    } else {
        host.output_devices().map(|d| d.collect::<Vec<_>>())
    };
    devices
        .unwrap_or_default()
        .into_iter()
        .filter_map(|device| {
            Some(AudioDevice {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_string(),
            })
        })
        .collect()
}

/// Il dispositivo scelto, o quello predefinito del sistema se non c'è più.
fn device(id: Option<&str>, input: bool) -> Result<cpal::Device> {
    let host = cpal::default_host();
    let chosen = id
        .and_then(|id| id.parse::<cpal::DeviceId>().ok())
        .and_then(|id| host.device_by_id(&id));
    let device = match chosen {
        Some(device) => Some(device),
        None if input => host.default_input_device(),
        None => host.default_output_device(),
    };
    device.ok_or_else(|| {
        Error::msg(if input {
            "Non trovo un microfono: collegane uno o sceglilo in Impostazioni → Voce."
        } else {
            "Non trovo un altoparlante o delle cuffie: collegali o sceglili in Impostazioni → Voce."
        })
    })
}

fn audio_error(error: cpal::Error, input: bool) -> Error {
    let text = error.to_string();
    if error.kind() == cpal::ErrorKind::PermissionDenied
        || text.contains("0x80070005")
        || text.to_lowercase().contains("access is denied")
    {
        return Error::msg(NOTICE_MIC_DENIED);
    }
    // I testi restano interi: la prova delle traduzioni li cerca così.
    Error::msg(if input {
        format!("Non riesco ad aprire il microfono: {text}")
    } else {
        format!("Non riesco ad aprire l'altoparlante: {text}")
    })
}

// ── Registrazione ────────────────────────────────────────────────────────

/// Una registrazione in corso, nel suo thread.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Vec<f32>>>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Recorder {
    /// Apre il microfono e registra (mono, 16 kHz) finché non lo si ferma.
    /// Torna quando il microfono è aperto davvero, o con l'errore.
    /// `on_level` riceve il volume (0–1) mentre si parla; `on_limit` quando
    /// si arriva al limite di durata.
    pub fn start(
        device_id: Option<String>,
        on_level: impl Fn(f32) + Send + 'static,
        on_limit: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        Self::start_with_rate(
            device_id,
            SAMPLE_RATE,
            MAX_RECORDING_SECS,
            on_level,
            on_limit,
        )
    }

    /// Come [`Recorder::start`], ma con frequenza di campionamento e durata
    /// massima personalizzate (per esempio 24 kHz per campionare una voce).
    pub fn start_with_rate(
        device_id: Option<String>,
        target_rate: u32,
        max_secs: u32,
        on_level: impl Fn(f32) + Send + 'static,
        on_limit: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("microfono".into())
            .spawn(move || {
                record(
                    device_id,
                    target_rate,
                    max_secs,
                    thread_stop,
                    ready_tx,
                    on_level,
                    on_limit,
                )
            })
            .map_err(|e| Error::msg(e.to_string()))?;
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                Err(Error::msg("Il microfono non risponde."))
            }
        }
    }

    /// Chiude il microfono e restituisce ciò che ha registrato.
    pub fn finish(mut self) -> Vec<f32> {
        self.stop.store(true, Ordering::SeqCst);
        self.thread
            .take()
            .and_then(|t| t.join().ok())
            .unwrap_or_default()
    }
}

fn record(
    device_id: Option<String>,
    target_rate: u32,
    max_secs: u32,
    stop: Arc<AtomicBool>,
    ready: std::sync::mpsc::Sender<Result<()>>,
    on_level: impl Fn(f32) + Send + 'static,
    on_limit: impl FnOnce() + Send + 'static,
) -> Vec<f32> {
    let opened = (|| -> Result<(cpal::Stream, Arc<Mutex<Capture>>)> {
        let device = device(device_id.as_deref(), true)?;
        let supported = device
            .default_input_config()
            .map_err(|e| audio_error(e, true))?;
        let config = supported.config();
        let channels = usize::from(config.channels.max(1));
        let capture = Arc::new(Mutex::new(Capture::new(
            config.sample_rate,
            target_rate,
            max_secs,
        )));
        let sink = capture.clone();
        let err = |e: cpal::Error| crate::log::warn(format!("microfono: {e}"));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                config,
                move |data: &[f32], _: &_| lock(&sink).push(data, channels, |s| s),
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                config,
                move |data: &[i16], _: &_| {
                    lock(&sink).push(data, channels, |s| f32::from(s) / 32768.0)
                },
                err,
                None,
            ),
            cpal::SampleFormat::I32 => device.build_input_stream(
                config,
                move |data: &[i32], _: &_| {
                    lock(&sink).push(data, channels, |s| s as f32 / 2_147_483_648.0)
                },
                err,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                config,
                move |data: &[u16], _: &_| {
                    lock(&sink).push(data, channels, |s| (f32::from(s) - 32768.0) / 32768.0)
                },
                err,
                None,
            ),
            other => {
                return Err(Error::msg(format!(
                    "Il microfono usa un formato che non so leggere ({other:?})."
                )));
            }
        }
        .map_err(|e| audio_error(e, true))?;
        stream.play().map_err(|e| audio_error(e, true))?;
        Ok((stream, capture))
    })();
    let (stream, capture) = match opened {
        Ok(opened) => {
            let _ = ready.send(Ok(()));
            opened
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return Vec::new();
        }
    };
    let mut on_limit = Some(on_limit);
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(LEVEL_EVERY);
        let (level, full) = {
            let mut capture = lock(&capture);
            (capture.take_level(), capture.full())
        };
        on_level(level);
        if full && let Some(limit) = on_limit.take() {
            limit();
        }
    }
    drop(stream);
    let mut capture = lock(&capture);
    capture.finish()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// I campioni registrati, già in mono alla frequenza richiesta.
struct Capture {
    resampler: Resampler,
    max_samples: usize,
    mono: Vec<f32>,
    samples: Vec<f32>,
    /// Il picco dall'ultima lettura del livello.
    peak: f32,
}

impl Capture {
    fn new(rate: u32, target_rate: u32, max_secs: u32) -> Self {
        Self {
            resampler: Resampler::new(rate, target_rate),
            max_samples: (max_secs as usize).saturating_mul(target_rate as usize),
            mono: Vec::new(),
            samples: Vec::new(),
            peak: 0.0,
        }
    }

    fn full(&self) -> bool {
        self.samples.len() >= self.max_samples
    }

    fn push<T: Copy>(&mut self, data: &[T], channels: usize, to_f32: impl Fn(T) -> f32) {
        if self.full() {
            return;
        }
        self.mono.clear();
        for frame in data.chunks(channels) {
            let sum: f32 = frame.iter().map(|&s| to_f32(s)).sum();
            let sample = sum / channels as f32;
            self.peak = self.peak.max(sample.abs());
            self.mono.push(sample);
        }
        let mono = std::mem::take(&mut self.mono);
        self.resampler.push(&mono, &mut self.samples);
        self.mono = mono;
    }

    fn take_level(&mut self) -> f32 {
        std::mem::take(&mut self.peak).min(1.0)
    }

    fn finish(&mut self) -> Vec<f32> {
        let mut samples = std::mem::take(&mut self.samples);
        self.resampler.finish(&mut samples);
        samples.truncate(self.max_samples);
        samples
    }
}

// ── Riproduzione ─────────────────────────────────────────────────────────

/// L'altoparlante aperto: i campioni da suonare stanno in una coda che il
/// flusso consuma. Si apre quando si inizia a leggere e si chiude a lettura
/// finita.
pub struct Player {
    _stream: cpal::Stream,
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
}

impl Player {
    /// Apre l'altoparlante, che suona i campioni di `queue` (già alla sua frequenza).
    pub fn open(device_id: Option<&str>, queue: Arc<Mutex<VecDeque<f32>>>) -> Result<Self> {
        let device = device(device_id, false)?;
        let supported = device
            .default_output_config()
            .map_err(|e| audio_error(e, false))?;
        let config = supported.config();
        let channels = usize::from(config.channels.max(1));
        let rate = config.sample_rate;
        let source = queue.clone();
        let err = |e: cpal::Error| crate::log::warn(format!("altoparlante: {e}"));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config,
                move |out: &mut [f32], _: &_| fill(&source, out, channels, |s| s),
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                config,
                move |out: &mut [i16], _: &_| {
                    fill(&source, out, channels, |s| {
                        (s.clamp(-1.0, 1.0) * 32767.0) as i16
                    })
                },
                err,
                None,
            ),
            cpal::SampleFormat::I32 => device.build_output_stream(
                config,
                move |out: &mut [i32], _: &_| {
                    fill(&source, out, channels, |s| {
                        (f64::from(s.clamp(-1.0, 1.0)) * 2_147_483_647.0) as i32
                    })
                },
                err,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_output_stream(
                config,
                move |out: &mut [u16], _: &_| {
                    fill(&source, out, channels, |s| {
                        (s.clamp(-1.0, 1.0) * 32767.0 + 32768.0) as u16
                    })
                },
                err,
                None,
            ),
            other => {
                return Err(Error::msg(format!(
                    "L'altoparlante usa un formato che non so usare ({other:?})."
                )));
            }
        }
        .map_err(|e| audio_error(e, false))?;
        stream.play().map_err(|e| audio_error(e, false))?;
        Ok(Self {
            _stream: stream,
            queue,
            rate,
        })
    }

    /// La frequenza dell'altoparlante.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Mette in coda dei campioni mono a `rate` Hz, se `still_wanted` lo
    /// conferma quando la coda è in mano (chi ferma la lettura la svuota).
    pub fn play_if(&self, samples: &[f32], rate: u32, still_wanted: impl Fn() -> bool) {
        let mut out =
            Vec::with_capacity(samples.len() * self.rate as usize / rate.max(1) as usize + 1);
        let mut resampler = Resampler::new(rate, self.rate);
        resampler.push(samples, &mut out);
        resampler.finish(&mut out);
        let mut queue = lock(&self.queue);
        if still_wanted() {
            queue.extend(out);
        }
    }
}

fn fill<T: Copy>(
    queue: &Mutex<VecDeque<f32>>,
    out: &mut [T],
    channels: usize,
    from_f32: impl Fn(f32) -> T,
) {
    let mut queue = lock(queue);
    for frame in out.chunks_mut(channels) {
        let sample = queue.pop_front().unwrap_or(0.0);
        let value = from_f32(sample);
        for slot in frame {
            *slot = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registrazione_mescolata_e_ricampionata() {
        let mut capture = Capture::new(48_000, SAMPLE_RATE, MAX_RECORDING_SECS);
        // Un secondo di stereo a 48 kHz, i due canali opposti: in mono è silenzio.
        let stereo: Vec<f32> = (0..96_000)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        capture.push(&stereo, 2, |s| s);
        assert_eq!(capture.take_level(), 0.0);
        let mono: Vec<f32> = vec![0.25; 48_000];
        capture.push(&mono, 1, |s| s);
        assert!((capture.take_level() - 0.25).abs() < 1e-6);
        assert_eq!(capture.take_level(), 0.0);
        let samples = capture.finish();
        assert!(
            (samples.len() as i64 - 32_000).abs() <= 2,
            "{}",
            samples.len()
        );
    }

    #[test]
    fn la_coda_riempie_tutti_i_canali() {
        let queue = Mutex::new(VecDeque::from(vec![0.5, -0.5]));
        let mut out = [0i16; 6];
        fill(&queue, &mut out, 2, |s| (s * 32767.0) as i16);
        assert_eq!(out, [16383, 16383, -16383, -16383, 0, 0]);
    }
}
