//! sherpa-onnx con le voci Piper (ADR 0032). La libreria condivisa (l'API in
//! C, `sherpa-onnx-c-api.dll`) si carica quando serve la prima voce Piper e
//! la voce resta caricata tra una frase e l'altra: con l'eseguibile, ogni
//! frase ricaricherebbe il modello.
//!
//! Le strutture qui sotto ricalcano `sherpa-onnx/c-api/c-api.h` della
//! versione [`SHERPA_ONNX_VERSION`]: cambiando versione vanno ricontrollate.

use std::ffi::{CString, c_char, c_float, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{Error, Result};

/// La versione di sherpa-onnx che l'app scarica.
pub const SHERPA_ONNX_VERSION: &str = "2.0.3";

#[cfg(windows)]
const LIBRARY: &str = "sherpa-onnx-c-api.dll";
#[cfg(not(windows))]
const LIBRARY: &str = "libsherpa-onnx-c-api.so";

#[repr(C)]
struct VitsConfig {
    model: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: c_float,
    noise_scale_w: c_float,
    length_scale: c_float,
    dict_dir: *const c_char,
}

#[repr(C)]
struct MatchaConfig {
    acoustic_model: *const c_char,
    vocoder: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: c_float,
    length_scale: c_float,
    dict_dir: *const c_char,
}

#[repr(C)]
struct KokoroConfig {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: c_float,
    dict_dir: *const c_char,
    lexicon: *const c_char,
    lang: *const c_char,
}

#[repr(C)]
struct KittenConfig {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: c_float,
    lexicon: *const c_char,
}

#[repr(C)]
struct ZipvoiceConfig {
    tokens: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    vocoder: *const c_char,
    data_dir: *const c_char,
    lexicon: *const c_char,
    feat_scale: c_float,
    t_shift: c_float,
    target_rms: c_float,
    guidance_scale: c_float,
}

#[repr(C)]
struct PocketConfig {
    lm_flow: *const c_char,
    lm_main: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    text_conditioner: *const c_char,
    vocab_json: *const c_char,
    token_scores_json: *const c_char,
    voice_embedding_cache_capacity: i32,
}

#[repr(C)]
struct SupertonicConfig {
    duration_predictor: *const c_char,
    text_encoder: *const c_char,
    vector_estimator: *const c_char,
    vocoder: *const c_char,
    tts_json: *const c_char,
    unicode_indexer: *const c_char,
    voice_style: *const c_char,
}

#[repr(C)]
struct ModelConfig {
    vits: VitsConfig,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    matcha: MatchaConfig,
    kokoro: KokoroConfig,
    kitten: KittenConfig,
    zipvoice: ZipvoiceConfig,
    pocket: PocketConfig,
    supertonic: SupertonicConfig,
}

#[repr(C)]
struct TtsConfig {
    model: ModelConfig,
    rule_fsts: *const c_char,
    max_num_sentences: i32,
    rule_fars: *const c_char,
    silence_scale: c_float,
}

#[repr(C)]
struct GeneratedAudio {
    samples: *const c_float,
    n: i32,
    sample_rate: i32,
}

type CreateFn = unsafe extern "C" fn(*const TtsConfig) -> *const c_void;
type DestroyFn = unsafe extern "C" fn(*const c_void);
type GenerateFn =
    unsafe extern "C" fn(*const c_void, *const c_char, i32, c_float) -> *const GeneratedAudio;
type DestroyAudioFn = unsafe extern "C" fn(*const GeneratedAudio);

/// La libreria caricata.
pub struct Library {
    create: CreateFn,
    destroy: DestroyFn,
    generate: GenerateFn,
    destroy_audio: DestroyAudioFn,
    // Resta caricata finché servono i puntatori qui sopra.
    _lib: libloading::Library,
}

impl Library {
    /// Carica la libreria dalla cartella dell'installazione.
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(LIBRARY);
        if !path.is_file() {
            return Err(Error::msg(
                "sherpa-onnx non è installato: installalo da Impostazioni → Voce.",
            ));
        }
        let failed = |e: libloading::Error| Error::msg(format!("sherpa-onnx non si carica: {e}"));
        // SAFETY: è la libreria scaricata dalla release ufficiale e
        // controllata con l'impronta; le sue funzioni hanno le firme di c-api.h.
        unsafe {
            #[cfg(windows)]
            let lib: libloading::Library = libloading::os::windows::Library::load_with_flags(
                &path,
                // Le DLL accanto (onnxruntime.dll) si cercano nella stessa cartella.
                libloading::os::windows::LOAD_WITH_ALTERED_SEARCH_PATH,
            )
            .map_err(failed)?
            .into();
            #[cfg(not(windows))]
            let lib = libloading::Library::new(&path).map_err(failed)?;
            Ok(Self {
                create: *lib
                    .get::<CreateFn>(b"SherpaOnnxCreateOfflineTts\0")
                    .map_err(failed)?,
                destroy: *lib
                    .get::<DestroyFn>(b"SherpaOnnxDestroyOfflineTts\0")
                    .map_err(failed)?,
                generate: *lib
                    .get::<GenerateFn>(b"SherpaOnnxOfflineTtsGenerate\0")
                    .map_err(failed)?,
                destroy_audio: *lib
                    .get::<DestroyAudioFn>(b"SherpaOnnxDestroyOfflineTtsGeneratedAudio\0")
                    .map_err(failed)?,
                _lib: lib,
            })
        }
    }
}

/// I file di una voce Piper: il modello, i simboli e i dati di espeak-ng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiperFiles {
    pub model: PathBuf,
    pub tokens: PathBuf,
    pub data_dir: PathBuf,
}

impl PiperFiles {
    /// Cerca i file nella cartella di una voce scaricata (l'archivio ha una
    /// cartella in più, con il nome della voce).
    pub fn find(dir: &Path) -> Option<Self> {
        let inner = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap_or_else(|| dir.to_path_buf());
        let model = std::fs::read_dir(&inner)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "onnx"))?;
        let tokens = inner.join("tokens.txt");
        let data_dir = inner.join("espeak-ng-data");
        (tokens.is_file() && data_dir.is_dir()).then_some(Self {
            model,
            tokens,
            data_dir,
        })
    }
}

/// Una voce caricata.
pub struct Voice {
    lib: Arc<Library>,
    tts: *const c_void,
    pub files: PiperFiles,
}

fn c_path(path: &Path) -> Result<CString> {
    CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| Error::msg("percorso della voce non valido"))
}

impl Voice {
    pub fn load(
        lib: Arc<Library>,
        files: PiperFiles,
        threads: i32,
        noise: (f32, f32),
    ) -> Result<Self> {
        let model = c_path(&files.model)?;
        let tokens = c_path(&files.tokens)?;
        let data_dir = c_path(&files.data_dir)?;
        let provider = CString::new("cpu").expect("senza zeri");
        // SAFETY: una struttura C fatta di puntatori, numeri e altre strutture
        // dello stesso tipo: tutta a zero vuol dire "non impostato".
        let mut config: TtsConfig = unsafe { std::mem::zeroed() };
        config.model.vits.model = model.as_ptr();
        config.model.vits.tokens = tokens.as_ptr();
        config.model.vits.data_dir = data_dir.as_ptr();
        // I valori consigliati dal modello.
        config.model.vits.noise_scale = noise.0;
        config.model.vits.noise_scale_w = noise.1;
        config.model.vits.length_scale = 1.0;
        config.model.num_threads = threads;
        config.model.provider = provider.as_ptr();
        config.max_num_sentences = 1;
        config.silence_scale = 0.2;
        // SAFETY: le stringhe vivono fino alla fine della chiamata, che le copia.
        let tts = unsafe { (lib.create)(&config) };
        if tts.is_null() {
            return Err(Error::msg(
                "La voce Piper non si carica: prova a scaricarla di nuovo.",
            ));
        }
        Ok(Self { lib, tts, files })
    }

    /// Dice `text`: campioni mono e frequenza. `speed` 1 = normale.
    pub fn speak(&self, text: &str, speed: f32) -> Result<(Vec<f32>, u32)> {
        let text = CString::new(text.replace('\0', " ")).expect("zeri tolti");
        // SAFETY: `tts` è valido finché esiste `self`; l'audio restituito si
        // copia e si libera subito con la funzione della libreria.
        unsafe {
            let audio = (self.lib.generate)(self.tts, text.as_ptr(), 0, speed.clamp(0.5, 3.0));
            if audio.is_null() {
                return Err(Error::msg("La voce Piper non ha prodotto audio."));
            }
            let generated = &*audio;
            let samples = if generated.samples.is_null() || generated.n <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(generated.samples, generated.n as usize).to_vec()
            };
            let rate = u32::try_from(generated.sample_rate).unwrap_or(22_050);
            (self.lib.destroy_audio)(audio);
            Ok((samples, rate))
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: `tts` viene da `create` e si libera una volta sola.
        unsafe { (self.lib.destroy)(self.tts) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_della_voce_trovati() {
        let dir = std::env::temp_dir().join(format!("voce-piper-{}", std::process::id()));
        let inner = dir.join("vits-piper-it_IT-paola-medium");
        std::fs::create_dir_all(inner.join("espeak-ng-data")).unwrap();
        assert_eq!(PiperFiles::find(&dir), None);
        std::fs::write(inner.join("it_IT-paola-medium.onnx"), b"x").unwrap();
        std::fs::write(inner.join("tokens.txt"), b"x").unwrap();
        let files = PiperFiles::find(&dir).unwrap();
        assert!(files.model.ends_with("it_IT-paola-medium.onnx"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn libreria_assente() {
        let error = Library::load(Path::new("non-esiste")).err().unwrap();
        assert!(
            error
                .to_string()
                .starts_with("sherpa-onnx non è installato")
        );
    }
}
