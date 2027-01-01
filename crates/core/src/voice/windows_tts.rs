//! Le voci di Windows, dalle API WinRT di sintesi vocale (ADR 0032). Sono le
//! voci "OneCore" del sistema (Elsa e Cosimo per l'italiano, verificato il
//! 29-11-2026): nessun download. Le voci "naturali" dell'Assistente vocale
//! non si vedono da queste API.

use serde::Serialize;

use crate::error::{Error, Result};

/// Una voce installata in Windows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemVoice {
    pub id: String,
    pub name: String,
    /// Codice BCP 47 (`it-IT`).
    pub language: String,
    pub female: bool,
}

#[cfg(windows)]
mod imp {
    use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender};
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    use super::*;

    fn winrt(e: windows::core::Error) -> Error {
        Error::msg(format!("voce di Windows: {}", e.message()))
    }

    /// Prepara il thread a usare WinRT (una volta per thread; ripeterla non fa danni).
    pub fn init_thread() {
        // SAFETY: si chiama una volta all'inizio del thread che usa WinRT.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    pub fn voices() -> Result<Vec<SystemVoice>> {
        let all = SpeechSynthesizer::AllVoices().map_err(winrt)?;
        let mut out = Vec::new();
        for voice in all {
            out.push(SystemVoice {
                id: voice.Id().map_err(winrt)?.to_string(),
                name: voice.DisplayName().map_err(winrt)?.to_string(),
                language: voice.Language().map_err(winrt)?.to_string(),
                female: voice.Gender().map_err(winrt)? == VoiceGender::Female,
            });
        }
        Ok(out)
    }

    /// Il sintetizzatore, tenuto acceso tra una frase e l'altra.
    pub struct Synth {
        synth: SpeechSynthesizer,
        voice: Option<String>,
    }

    impl Synth {
        pub fn new() -> Result<Self> {
            Ok(Self {
                synth: SpeechSynthesizer::new().map_err(winrt)?,
                voice: None,
            })
        }

        /// Dice `text` con la voce `voice_id` (`None` = quella del sistema):
        /// campioni mono e frequenza.
        pub fn speak(&mut self, voice_id: &str, text: &str, rate: f32) -> Result<(Vec<f32>, u32)> {
            if self.voice.as_deref() != Some(voice_id) {
                let voice = SpeechSynthesizer::AllVoices()
                    .map_err(winrt)?
                    .into_iter()
                    .find(|v| v.Id().is_ok_and(|id| id == voice_id))
                    .ok_or_else(|| {
                        Error::msg(
                            "Questa voce di Windows non c'è più: scegline un'altra in Impostazioni → Voce.",
                        )
                    })?;
                self.synth.SetVoice(&voice).map_err(winrt)?;
                self.voice = Some(voice_id.to_string());
            }
            self.synth
                .Options()
                .and_then(|o| o.SetSpeakingRate(f64::from(rate.clamp(0.5, 3.0))))
                .map_err(winrt)?;
            let stream = self
                .synth
                .SynthesizeTextToStreamAsync(&HSTRING::from(text))
                .map_err(winrt)?
                .join()
                .map_err(winrt)?;
            let size = u32::try_from(stream.Size().map_err(winrt)?)
                .map_err(|_| Error::msg("voce di Windows: audio troppo lungo"))?;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(winrt)?)
                .map_err(winrt)?;
            reader
                .LoadAsync(size)
                .map_err(winrt)?
                .join()
                .map_err(winrt)?;
            let mut bytes = vec![0u8; size as usize];
            reader.ReadBytes(&mut bytes).map_err(winrt)?;
            super::parse_wav(&bytes)
        }
    }
}

#[cfg(windows)]
pub use imp::{Synth, init_thread, voices};

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn init_thread() {}

    pub fn voices() -> Result<Vec<SystemVoice>> {
        Ok(Vec::new())
    }

    pub struct Synth;

    impl Synth {
        pub fn new() -> Result<Self> {
            Err(Error::msg(
                "Le voci del sistema non sono ancora disponibili qui.",
            ))
        }

        pub fn speak(&mut self, _: &str, _: &str, _: f32) -> Result<(Vec<f32>, u32)> {
            Err(Error::msg(
                "Le voci del sistema non sono ancora disponibili qui.",
            ))
        }
    }
}

#[cfg(not(windows))]
pub use imp::{Synth, init_thread, voices};

/// Un WAV PCM (16 bit, o float a 32 bit) in campioni mono e frequenza.
pub fn parse_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32)> {
    let bad = || Error::msg("voce di Windows: audio non valido");
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad());
    }
    let u16_at = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
    };
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    let mut at = 12;
    let mut format = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32_at(at + 4).ok_or_else(bad)? as usize;
        let body = at + 8;
        if id == b"fmt " {
            if len < 16 || body.checked_add(len).is_none_or(|end| end > bytes.len()) {
                return Err(bad());
            }
            let tag = u16_at(body).ok_or_else(bad)?;
            let channels = u16_at(body + 2).ok_or_else(bad)?.max(1);
            let rate = u32_at(body + 4).ok_or_else(bad)?;
            if rate == 0 || rate > 384_000 {
                return Err(bad());
            }
            let bits = u16_at(body + 14).ok_or_else(bad)?;
            format = Some((tag, channels, rate, bits));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = format.ok_or_else(bad)?;
            let end = body.saturating_add(len).min(bytes.len());
            let data = &bytes[body..end];
            let channels = usize::from(channels);
            let samples: Vec<f32> = match (tag, bits) {
                (1, 16) => data
                    .chunks_exact(2 * channels)
                    .map(|frame| {
                        frame
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
                            .sum::<f32>()
                            / channels as f32
                    })
                    .collect(),
                (3, 32) => data
                    .chunks_exact(4 * channels)
                    .map(|frame| {
                        frame
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|s| f32::from_le_bytes(*s))
                            .sum::<f32>()
                            / channels as f32
                    })
                    .collect(),
                _ => return Err(Error::msg("voce di Windows: formato audio non previsto")),
            };
            return Ok((samples, rate));
        }
        // I blocchi hanno lunghezza pari.
        let Some(next) = body.checked_add(len).and_then(|n| n.checked_add(len & 1)) else {
            break;
        };
        at = next;
    }
    Err(bad())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_letto() {
        let chunk = crate::audio::Chunk {
            start_secs: 0.0,
            samples: vec![0.5, -0.5, 0.0],
        };
        let (samples, rate) = parse_wav(&chunk.to_wav()).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(samples.len(), 3);
        assert!((samples[0] - 0.5).abs() < 1e-3 && (samples[1] + 0.5).abs() < 1e-3);
        assert!(parse_wav(b"RIFF....WAVEjunk").is_err());
    }
}
