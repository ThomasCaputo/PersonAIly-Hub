//! Lettura dei file audio da trascrivere (ADR 0031).
//!
//! I formati si leggono con symphonia (MP3, AAC/M4A, ALAC, FLAC, OGG/Vorbis,
//! WAV), si mescolano in mono e si portano a 16 kHz, come vuole Whisper. Il
//! file si legge a pezzi: in memoria c'è al massimo un pezzo da trascrivere
//! (circa 10 minuti, 40 MB), non l'intera registrazione.
//!
//! I pezzi si tagliano dove c'è silenzio, vicino alla lunghezza voluta: una
//! parola tagliata a metà verrebbe trascritta male in tutti e due i pezzi.

use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as AudioError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::error::{Error, Result};

/// La frequenza che vuole Whisper.
pub const SAMPLE_RATE: u32 = 16_000;

/// Le estensioni dei file che si sanno leggere.
pub const EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "mp4", "aac", "m4b", "flac", "ogg", "oga", "wav",
];

/// `true` se il file ha l'estensione di un formato audio che si sa leggere.
pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Un pezzo di audio pronto per Whisper: mono, 16 kHz.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Dove inizia, in secondi dall'inizio del file.
    pub start_secs: f64,
    pub samples: Vec<f32>,
}

impl Chunk {
    pub fn duration_secs(&self) -> f64 {
        self.samples.len() as f64 / f64::from(SAMPLE_RATE)
    }

    /// Un pezzo senza voce (silenzio digitale o quasi) non si manda: Whisper,
    /// sul silenzio, tende a inventare frasi.
    pub fn is_silent(&self) -> bool {
        if self.samples.is_empty() {
            return true;
        }
        let energy: f64 = self.samples.iter().map(|&s| f64::from(s * s)).sum();
        (energy / self.samples.len() as f64).sqrt() < 1e-4
    }

    /// Il pezzo come file WAV (PCM a 16 bit), il solo formato che legge `whisper-server`.
    pub fn to_wav(&self) -> Vec<u8> {
        let data_len = (self.samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
        out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for &s in &self.samples {
            let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
}

/// Legge un file audio e consegna i pezzi a `on_chunk` man mano che sono
/// pronti; se `on_chunk` restituisce `false`, o `stop` diventa vero (si
/// guarda a ogni pacchetto), la lettura si ferma. `on_start` riceve la durata
/// del file, se il formato la dichiara. Va eseguita fuori dal ciclo
/// asincrono: legge e decodifica tutto il file.
pub fn read_chunks(
    path: &Path,
    chunk_secs: u32,
    stop: impl Fn() -> bool,
    on_start: impl FnOnce(Option<f64>),
    mut on_chunk: impl FnMut(Chunk) -> bool,
) -> Result<()> {
    let file = std::fs::File::open(path)?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| unreadable(path, &e))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error::msg(format!("{}: nessuna traccia audio.", file_name(path))))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| Error::msg(format!("{}: nessuna traccia audio.", file_name(path))))?
        .clone();
    let duration = match (track.time_base, track.duration) {
        (Some(base), Some(duration)) => base.calc_duration(duration).map(|time| time.as_secs_f64()),
        _ => None,
    }
    .or_else(|| {
        let frames = track.num_frames?;
        let rate = params.sample_rate?;
        Some(frames as f64 / f64::from(rate))
    });
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| unreadable(path, &e))?;
    on_start(duration);

    let mut chunker = Chunker::new(chunk_secs);
    let mut resampler: Option<(u32, Resampler)> = None;
    let mut interleaved: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    let mut resampled: Vec<f32> = Vec::new();

    loop {
        if stop() {
            return Ok(());
        }
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            // Il flusso cambia a metà (succede con alcune radio registrate):
            // si tiene ciò che si è letto finora.
            Err(AudioError::ResetRequired) => break,
            Err(AudioError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(unreadable(path, &e)),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // Un pacchetto rovinato si salta, come fanno i lettori audio.
            Err(AudioError::DecodeError(_)) | Err(AudioError::IoError(_)) => continue,
            Err(e) => return Err(unreadable(path, &e)),
        };
        let rate = decoded.spec().rate();
        let channels = decoded.spec().channels().count().max(1);
        if decoded.frames() == 0 || rate == 0 {
            continue;
        }
        interleaved.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut interleaved);
        mono.clear();
        if channels == 1 {
            mono.extend_from_slice(&interleaved);
        } else {
            let scale = 1.0 / channels as f32;
            mono.extend(
                interleaved
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() * scale),
            );
        }
        // La frequenza di solito non cambia; se cambia, si riparte con un
        // ricampionatore nuovo, svuotando prima quello vecchio.
        if resampler.as_ref().is_none_or(|(r, _)| *r != rate) {
            if let Some((_, old)) = resampler.as_mut() {
                resampled.clear();
                old.finish(&mut resampled);
                if !chunker.push(&resampled, &mut on_chunk) {
                    return Ok(());
                }
            }
            resampler = Some((rate, Resampler::new(rate, SAMPLE_RATE)));
        }
        let (_, active) = resampler.as_mut().expect("appena creato");
        resampled.clear();
        active.push(&mono, &mut resampled);
        if !chunker.push(&resampled, &mut on_chunk) {
            return Ok(());
        }
    }
    if let Some((_, active)) = resampler.as_mut() {
        resampled.clear();
        active.finish(&mut resampled);
        if !chunker.push(&resampled, &mut on_chunk) {
            return Ok(());
        }
    }
    chunker.finish(&mut on_chunk);
    Ok(())
}

/// Decodifica un file audio in mono a `target_rate` Hz, troncato a `max_secs`
/// secondi (usato per i campioni vocali della clonazione).
pub fn decode_mono(path: &Path, target_rate: u32, max_secs: u32) -> Result<Vec<f32>> {
    let file = std::fs::File::open(path)?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| unreadable(path, &e))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error::msg(format!("{}: nessuna traccia audio.", file_name(path))))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| Error::msg(format!("{}: nessuna traccia audio.", file_name(path))))?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| unreadable(path, &e))?;

    let max_samples = (max_secs as usize).saturating_mul(target_rate as usize);
    let mut out: Vec<f32> = Vec::new();
    let mut resampler: Option<(u32, Resampler)> = None;
    let mut interleaved: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();

    while out.len() < max_samples {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(AudioError::ResetRequired) => break,
            Err(AudioError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(unreadable(path, &e)),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(AudioError::DecodeError(_)) | Err(AudioError::IoError(_)) => continue,
            Err(e) => return Err(unreadable(path, &e)),
        };
        let rate = decoded.spec().rate();
        let channels = decoded.spec().channels().count().max(1);
        if decoded.frames() == 0 || rate == 0 {
            continue;
        }
        interleaved.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut interleaved);
        mono.clear();
        if channels == 1 {
            mono.extend_from_slice(&interleaved);
        } else {
            let scale = 1.0 / channels as f32;
            mono.extend(
                interleaved
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() * scale),
            );
        }
        if resampler.as_ref().is_none_or(|(r, _)| *r != rate) {
            if let Some((_, old)) = resampler.as_mut() {
                old.finish(&mut out);
            }
            resampler = Some((rate, Resampler::new(rate, target_rate)));
        }
        resampler
            .as_mut()
            .expect("appena creato")
            .1
            .push(&mono, &mut out);
    }
    if let Some((_, active)) = resampler.as_mut() {
        active.finish(&mut out);
    }
    out.truncate(max_samples);
    Ok(out)
}

/// Codifica campioni mono `f32` in un file WAV PCM a 16 bit alla frequenza `sample_rate`.
pub fn encode_wav_mono(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// `true` se il segnale è silenzio digitale o quasi.
pub fn is_silent_samples(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return true;
    }
    let energy: f64 = samples.iter().map(|&s| f64::from(s * s)).sum();
    (energy / samples.len() as f64).sqrt() < 1e-4
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// L'errore di un file che non si sa leggere, con il formato se si conosce.
fn unreadable(path: &Path, error: &AudioError) -> Error {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("?")
        .to_ascii_lowercase();
    Error::msg(format!(
        "{}: formato audio non leggibile (.{ext}: {error}). Formati letti: MP3, M4A/AAC, FLAC, OGG Vorbis, WAV.",
        file_name(path)
    ))
}

// ── Pezzi tagliati nel silenzio ─────────────────────────────────────────

/// Quanto prima o dopo la lunghezza voluta si cerca il silenzio, in secondi.
const CUT_WINDOW_SECS: u32 = 30;
/// I blocchi su cui si misura l'energia: 0,1 s.
const FRAME: usize = (SAMPLE_RATE / 10) as usize;
/// Il silenzio cercato dura almeno mezzo secondo (5 blocchi).
const QUIET_FRAMES: usize = 5;

/// Accumula l'audio a 16 kHz e lo consegna a pezzi.
struct Chunker {
    target: usize,
    window: usize,
    pending: Vec<f32>,
    /// Campioni già consegnati, per l'inizio del pezzo successivo.
    emitted: u64,
}

impl Chunker {
    fn new(chunk_secs: u32) -> Self {
        let chunk_secs = chunk_secs.max(1);
        let window = CUT_WINDOW_SECS.min(chunk_secs / 4);
        Self {
            target: (chunk_secs.saturating_mul(SAMPLE_RATE)) as usize,
            window: (window.saturating_mul(SAMPLE_RATE)) as usize,
            pending: Vec::new(),
            emitted: 0,
        }
    }

    fn push(&mut self, samples: &[f32], on_chunk: &mut impl FnMut(Chunk) -> bool) -> bool {
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= self.target + self.window {
            let cut = quiet_cut(
                &self.pending,
                self.target - self.window,
                self.target + self.window,
            );
            let rest = self.pending.split_off(cut);
            let samples = std::mem::replace(&mut self.pending, rest);
            if !self.emit(samples, on_chunk) {
                return false;
            }
        }
        true
    }

    fn finish(&mut self, on_chunk: &mut impl FnMut(Chunk) -> bool) {
        // Meno di un quinto di secondo non contiene parole.
        if self.pending.len() > FRAME * 2 {
            let samples = std::mem::take(&mut self.pending);
            self.emit(samples, on_chunk);
        }
    }

    fn emit(&mut self, samples: Vec<f32>, on_chunk: &mut impl FnMut(Chunk) -> bool) -> bool {
        let start_secs = self.emitted as f64 / f64::from(SAMPLE_RATE);
        self.emitted += samples.len() as u64;
        on_chunk(Chunk {
            start_secs,
            samples,
        })
    }
}

/// Il punto di taglio tra `from` e `to`: il centro del mezzo secondo più
/// silenzioso.
fn quiet_cut(samples: &[f32], from: usize, to: usize) -> usize {
    let to = to.min(samples.len());
    let energies: Vec<f32> = samples[from..to]
        .chunks(FRAME)
        .map(|frame| frame.iter().map(|s| s * s).sum())
        .collect();
    if energies.len() < QUIET_FRAMES {
        return to;
    }
    let mut sum: f32 = energies[..QUIET_FRAMES].iter().sum();
    let (mut best, mut best_at) = (sum, 0);
    for i in QUIET_FRAMES..energies.len() {
        sum += energies[i] - energies[i - QUIET_FRAMES];
        if sum < best {
            best = sum;
            best_at = i + 1 - QUIET_FRAMES;
        }
    }
    from + (best_at + QUIET_FRAMES / 2) * FRAME
}

// ── Ricampionamento ─────────────────────────────────────────────────────

/// Quanti passaggi per lo zero del filtro, per lato.
const ZERO_CROSSINGS: f64 = 16.0;
/// Fasi precalcolate del filtro tra un campione e l'altro.
const PHASES: usize = 256;

/// Ricampionatore a finestra sinc (Hann), in streaming: un filtro passa-basso
/// sotto la nuova metà della frequenza evita i fruscii (aliasing) che una
/// semplice interpolazione lascerebbe passare scendendo da 44,1 kHz a 16 kHz.
/// Il filtro è calcolato una volta sola in una tabella: niente seni e coseni
/// per ogni campione.
pub(crate) struct Resampler {
    /// Campioni d'ingresso per campione d'uscita.
    step: f64,
    /// Metà larghezza del filtro, in campioni d'ingresso.
    half: usize,
    /// Il filtro, campionato a `PHASES` punti per campione d'ingresso.
    table: Vec<f32>,
    /// Ingresso non ancora consumato; `buffer[0]` è il campione numero `base`.
    buffer: Vec<f32>,
    base: u64,
    /// Ingresso ricevuto in tutto.
    received: u64,
    /// Il prossimo campione d'uscita.
    next: u64,
    passthrough: bool,
}

impl Resampler {
    pub(crate) fn new(from: u32, to: u32) -> Self {
        let from = from.max(1);
        let to = to.max(1);
        let step = f64::from(from) / f64::from(to);
        // Frequenza di taglio, in cicli per campione d'ingresso: un po' sotto
        // la metà della frequenza più bassa tra le due.
        let cutoff = 0.5 * 0.94 / step.max(1.0);
        let half = (ZERO_CROSSINGS / (2.0 * cutoff)).ceil() as usize;
        let len = 2 * half * PHASES + 1;
        let table = (0..len)
            .map(|i| {
                let x = i as f64 / PHASES as f64 - half as f64;
                let window = 0.5 * (1.0 + (std::f64::consts::PI * x / half as f64).cos());
                let arg = 2.0 * cutoff * x;
                let sinc = if arg.abs() < 1e-12 {
                    1.0
                } else {
                    (std::f64::consts::PI * arg).sin() / (std::f64::consts::PI * arg)
                };
                (2.0 * cutoff * sinc * window) as f32
            })
            .collect();
        Self {
            step,
            half,
            table,
            buffer: Vec::new(),
            base: 0,
            received: 0,
            next: 0,
            passthrough: from == to,
        }
    }

    pub(crate) fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        self.buffer.extend_from_slice(input);
        self.received += input.len() as u64;
        self.produce(self.received, out);
    }

    /// Consegna gli ultimi campioni, come se dopo il file ci fosse silenzio:
    /// in tutto, tanti quanti ne servono a coprire la durata dell'ingresso.
    pub(crate) fn finish(&mut self, out: &mut Vec<f32>) {
        if self.passthrough {
            return;
        }
        let end = self.received;
        let total = (end as f64 / self.step).floor() as u64;
        let before = out.len();
        self.buffer.extend(std::iter::repeat_n(0.0, self.half + 1));
        self.produce(end + self.half as u64 + 1, out);
        let excess = (self.next.saturating_sub(total) as usize).min(out.len() - before);
        out.truncate(out.len() - excess);
        self.buffer.clear();
    }

    /// Produce i campioni d'uscita per cui c'è abbastanza ingresso (fino a `available`).
    fn produce(&mut self, available: u64, out: &mut Vec<f32>) {
        let half = self.half as f64;
        loop {
            let center = self.next as f64 * self.step;
            if center + half >= available as f64 {
                break;
            }
            let first = (center - half).ceil().max(0.0) as u64;
            let last = (center + half).floor() as u64;
            // `first` non è mai prima di `base`: l'ingresso si butta solo
            // quando nessun campione d'uscita lo usa più (vedi sotto).
            let start = (first - self.base) as usize;
            let end = ((last - self.base) as usize + 1).min(self.buffer.len());
            // Tra un coefficiente e il successivo l'indice avanza di `PHASES` esatti.
            let first_index = ((first as f64 - center + half) * PHASES as f64).round() as usize;
            let acc: f32 = self.buffer[start..end]
                .iter()
                .zip(self.table[first_index..].iter().step_by(PHASES))
                .map(|(sample, weight)| sample * weight)
                .sum();
            out.push(acc);
            self.next += 1;
        }
        // Si butta l'ingresso che nessun campione futuro userà più.
        let keep_from = ((self.next as f64 * self.step) - half).ceil().max(0.0) as u64;
        if keep_from > self.base {
            let drop = ((keep_from - self.base) as usize).min(self.buffer.len());
            self.buffer.drain(..drop);
            self.base += drop as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, freq: f64, secs: f64) -> Vec<f32> {
        let n = (f64::from(rate) * secs) as usize;
        (0..n)
            .map(|i| {
                (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(rate)).sin() as f32 * 0.5
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples.iter().map(|&s| f64::from(s * s)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn ricampiona_mantenendo_la_voce_e_tagliando_gli_acuti() {
        for rate in [44_100, 48_000, 22_050, 8_000] {
            // Un tono a 1 kHz passa intatto, anche a pezzi di lunghezza qualunque.
            let input = sine(rate, 1000.0, 2.0);
            let mut resampler = Resampler::new(rate, SAMPLE_RATE);
            let mut out = Vec::new();
            for piece in input.chunks(1237) {
                resampler.push(piece, &mut out);
            }
            resampler.finish(&mut out);
            let expected = (input.len() as f64 * 16_000.0 / f64::from(rate)).floor() as usize;
            assert!(
                out.len().abs_diff(expected) <= 1,
                "{rate}: {} invece di {expected}",
                out.len()
            );
            let middle = &out[2000..out.len() - 2000];
            assert!(
                (rms(middle) - 0.5 / 2f64.sqrt()).abs() < 0.01,
                "{rate}: {}",
                rms(middle)
            );
        }
        // Un tono a 12 kHz, sopra gli 8 kHz che restano, sparisce invece di
        // tornare come un fischio a 4 kHz.
        let mut resampler = Resampler::new(48_000, SAMPLE_RATE);
        let mut out = Vec::new();
        resampler.push(&sine(48_000, 12_000.0, 1.0), &mut out);
        assert!(rms(&out[1000..out.len() - 1000]) < 0.01, "{}", rms(&out));
    }

    #[test]
    fn i_pezzi_si_tagliano_nel_silenzio() {
        // 25 s di tono con un silenzio tra 11 e 12 s: con pezzi da 10 s (e
        // finestra di 2 s) il taglio cade nel silenzio, non a 10 s esatti.
        let mut samples = sine(SAMPLE_RATE, 440.0, 25.0);
        for s in &mut samples[(11 * SAMPLE_RATE) as usize..(12 * SAMPLE_RATE) as usize] {
            *s = 0.0;
        }
        let mut chunker = Chunker::new(10);
        let mut chunks = Vec::new();
        for piece in samples.chunks(10_000) {
            chunker.push(piece, &mut |c| {
                chunks.push(c);
                true
            });
        }
        chunker.finish(&mut |c| {
            chunks.push(c);
            true
        });
        let first = chunks[0].duration_secs();
        assert!((11.0..=12.0).contains(&first), "primo pezzo di {first} s");
        let total: f64 = chunks.iter().map(Chunk::duration_secs).sum();
        assert!((total - 25.0).abs() < 1e-6);
        assert!((chunks[1].start_secs - first).abs() < 1e-9);
        assert!(!chunks[0].is_silent());
    }

    #[test]
    fn legge_un_wav_e_lo_riscrive_a_16_khz() {
        let dir = std::env::temp_dir().join(format!("audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Un WAV stereo a 44,1 kHz scritto a mano.
        let tone = sine(44_100, 440.0, 3.0);
        let data_len = (tone.len() * 4) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        wav.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for &s in &tone {
            let v = (s * 32767.0) as i16;
            wav.extend_from_slice(&v.to_le_bytes());
            wav.extend_from_slice(&v.to_le_bytes());
        }
        let path = dir.join("tono.WAV");
        std::fs::write(&path, &wav).unwrap();
        assert!(is_audio(&path));

        let mut duration = None;
        let mut chunks = Vec::new();
        read_chunks(
            &path,
            600,
            || false,
            |d| duration = d,
            |c| {
                chunks.push(c);
                true
            },
        )
        .unwrap();
        assert!((duration.unwrap() - 3.0).abs() < 0.01);
        assert_eq!(chunks.len(), 1);
        assert!((chunks[0].duration_secs() - 3.0).abs() < 0.01);
        let back = chunks[0].to_wav();
        assert_eq!(&back[..4], b"RIFF");
        assert_eq!(back.len(), 44 + chunks[0].samples.len() * 2);

        // Un file che non è audio dà un errore che lo dice.
        let fake = dir.join("finto.mp3");
        std::fs::write(&fake, b"non sono un mp3").unwrap();
        let error = read_chunks(&fake, 600, || false, |_| {}, |_| true)
            .unwrap_err()
            .to_string();
        assert!(error.contains("formato audio non leggibile"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
