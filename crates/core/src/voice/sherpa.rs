//! sherpa-onnx con le voci Piper (ADR 0032). La libreria condivisa (l'API in
//! C, `sherpa-onnx-c-api.dll`) si carica quando serve la prima voce Piper e
//! la voce resta caricata tra una frase e l'altra: con l'eseguibile, ogni
//! frase ricaricherebbe il modello.
//!
//! La stessa libreria riconosce anche il parlato: la dettatura della corsia
//! della voce (ADR 0035) tiene Parakeet caricato con il riconoscitore offline.
//!
//! Le strutture qui sotto ricalcano `sherpa-onnx/c-api/c-api.h` della
//! versione [`SHERPA_ONNX_VERSION`]: cambiando versione vanno ricontrollate.

use std::ffi::{CString, c_char, c_float, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{Error, Result};

/// La versione di sherpa-onnx che l'app scarica.
/// Resta sulla 1.x: dalla 2.0 la libreria ignora `espeak-ng-data` e le voci
/// Piper non producono più audio senza un fonemizzatore esterno.
pub const SHERPA_ONNX_VERSION: &str = "1.13.8";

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

// ── Riconoscimento del parlato (riconoscitore offline) ──────────────────

#[repr(C)]
struct FeatureConfig {
    sample_rate: i32,
    feature_dim: i32,
}

#[repr(C)]
struct TwoPaths {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
struct OnePath {
    model: *const c_char,
}

#[repr(C)]
struct TransducerConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
struct AsrWhisperConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    task: *const c_char,
    tail_paddings: i32,
    enable_token_timestamps: i32,
    enable_segment_timestamps: i32,
}

#[repr(C)]
struct SenseVoiceConfig {
    model: *const c_char,
    language: *const c_char,
    use_itn: i32,
}

#[repr(C)]
struct MoonshineConfig {
    preprocessor: *const c_char,
    encoder: *const c_char,
    uncached_decoder: *const c_char,
    cached_decoder: *const c_char,
    merged_decoder: *const c_char,
}

#[repr(C)]
struct CanaryConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    src_lang: *const c_char,
    tgt_lang: *const c_char,
    use_pnc: i32,
}

#[repr(C)]
struct FunAsrNanoConfig {
    encoder_adaptor: *const c_char,
    llm: *const c_char,
    embedding: *const c_char,
    tokenizer: *const c_char,
    system_prompt: *const c_char,
    user_prompt: *const c_char,
    max_new_tokens: i32,
    temperature: c_float,
    top_p: c_float,
    seed: i32,
    language: *const c_char,
    itn: i32,
    hotwords: *const c_char,
}

#[repr(C)]
struct Qwen3AsrConfig {
    conv_frontend: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    tokenizer: *const c_char,
    max_total_len: i32,
    max_new_tokens: i32,
    temperature: c_float,
    top_p: c_float,
    seed: i32,
    hotwords: *const c_char,
}

#[repr(C)]
struct CohereTranscribeConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    use_punct: i32,
    use_itn: i32,
}

#[repr(C)]
struct OfflineModelConfig {
    transducer: TransducerConfig,
    paraformer: OnePath,
    nemo_ctc: OnePath,
    whisper: AsrWhisperConfig,
    tdnn: OnePath,
    tokens: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    telespeech_ctc: *const c_char,
    sense_voice: SenseVoiceConfig,
    moonshine: MoonshineConfig,
    fire_red_asr: TwoPaths,
    dolphin: OnePath,
    zipformer_ctc: OnePath,
    canary: CanaryConfig,
    wenet_ctc: OnePath,
    omnilingual: OnePath,
    medasr: OnePath,
    funasr_nano: FunAsrNanoConfig,
    fire_red_asr_ctc: OnePath,
    qwen3_asr: Qwen3AsrConfig,
    cohere_transcribe: CohereTranscribeConfig,
}

#[repr(C)]
struct OfflineLmConfig {
    model: *const c_char,
    scale: c_float,
}

#[repr(C)]
struct HomophoneReplacerConfig {
    dict_dir: *const c_char,
    lexicon: *const c_char,
    rule_fsts: *const c_char,
}

#[repr(C)]
struct RecognizerConfig {
    feat_config: FeatureConfig,
    model_config: OfflineModelConfig,
    lm_config: OfflineLmConfig,
    decoding_method: *const c_char,
    max_active_paths: i32,
    hotwords_file: *const c_char,
    hotwords_score: c_float,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: c_float,
    hr: HomophoneReplacerConfig,
}

/// Solo il primo campo del risultato: il resto non si legge, e la struttura
/// la crea e la libera la libreria.
#[repr(C)]
struct RecognizerResult {
    text: *const c_char,
}

type CreateFn = unsafe extern "C" fn(*const TtsConfig) -> *const c_void;
type DestroyFn = unsafe extern "C" fn(*const c_void);
type GenerateFn =
    unsafe extern "C" fn(*const c_void, *const c_char, i32, c_float) -> *const GeneratedAudio;
type DestroyAudioFn = unsafe extern "C" fn(*const GeneratedAudio);
type CreateRecognizerFn = unsafe extern "C" fn(*const RecognizerConfig) -> *const c_void;
type DestroyRecognizerFn = unsafe extern "C" fn(*const c_void);
type CreateStreamFn = unsafe extern "C" fn(*const c_void) -> *const c_void;
type DestroyStreamFn = unsafe extern "C" fn(*const c_void);
type AcceptWaveformFn = unsafe extern "C" fn(*const c_void, i32, *const c_float, i32);
type DecodeFn = unsafe extern "C" fn(*const c_void, *const c_void);
type GetResultFn = unsafe extern "C" fn(*const c_void) -> *const RecognizerResult;
type DestroyResultFn = unsafe extern "C" fn(*const RecognizerResult);

/// La libreria caricata.
pub struct Library {
    create: CreateFn,
    destroy: DestroyFn,
    generate: GenerateFn,
    destroy_audio: DestroyAudioFn,
    create_recognizer: CreateRecognizerFn,
    destroy_recognizer: DestroyRecognizerFn,
    create_stream: CreateStreamFn,
    destroy_stream: DestroyStreamFn,
    accept_waveform: AcceptWaveformFn,
    decode: DecodeFn,
    get_result: GetResultFn,
    destroy_result: DestroyResultFn,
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
                create_recognizer: *lib
                    .get::<CreateRecognizerFn>(b"SherpaOnnxCreateOfflineRecognizer\0")
                    .map_err(failed)?,
                destroy_recognizer: *lib
                    .get::<DestroyRecognizerFn>(b"SherpaOnnxDestroyOfflineRecognizer\0")
                    .map_err(failed)?,
                create_stream: *lib
                    .get::<CreateStreamFn>(b"SherpaOnnxCreateOfflineStream\0")
                    .map_err(failed)?,
                destroy_stream: *lib
                    .get::<DestroyStreamFn>(b"SherpaOnnxDestroyOfflineStream\0")
                    .map_err(failed)?,
                accept_waveform: *lib
                    .get::<AcceptWaveformFn>(b"SherpaOnnxAcceptWaveformOffline\0")
                    .map_err(failed)?,
                decode: *lib
                    .get::<DecodeFn>(b"SherpaOnnxDecodeOfflineStream\0")
                    .map_err(failed)?,
                get_result: *lib
                    .get::<GetResultFn>(b"SherpaOnnxGetOfflineStreamResult\0")
                    .map_err(failed)?,
                destroy_result: *lib
                    .get::<DestroyResultFn>(b"SherpaOnnxDestroyOfflineRecognizerResult\0")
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

/// I file del modello della dettatura (Parakeet TDT con sherpa-onnx):
/// encoder, decoder, joiner e i simboli.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsrFiles {
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub joiner: PathBuf,
    pub tokens: PathBuf,
}

impl AsrFiles {
    /// Cerca i file nella cartella del modello scaricato (l'archivio ha una
    /// cartella in più, con il nome del modello).
    pub fn find(dir: &Path) -> Option<Self> {
        let inner = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap_or_else(|| dir.to_path_buf());
        let files: Vec<PathBuf> = std::fs::read_dir(&inner)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .collect();
        let onnx = |prefix: &str| {
            files
                .iter()
                .find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".onnx"))
                })
                .cloned()
        };
        let tokens = inner.join("tokens.txt");
        Some(Self {
            encoder: onnx("encoder")?,
            decoder: onnx("decoder")?,
            joiner: onnx("joiner")?,
            tokens: tokens.is_file().then_some(tokens)?,
        })
    }
}

/// Un riconoscitore caricato: il modello resta in memoria tra una frase e
/// l'altra.
pub struct Recognizer {
    lib: Arc<Library>,
    ptr: *const c_void,
    pub files: AsrFiles,
}

// SAFETY: l'oggetto della libreria non è legato a un thread; lo si usa da un
// thread alla volta (sta dietro un `Mutex`).
unsafe impl Send for Recognizer {}

impl Recognizer {
    pub fn load(lib: Arc<Library>, files: AsrFiles, threads: i32) -> Result<Self> {
        let encoder = c_path(&files.encoder)?;
        let decoder = c_path(&files.decoder)?;
        let joiner = c_path(&files.joiner)?;
        let tokens = c_path(&files.tokens)?;
        let provider = CString::new("cpu").expect("senza zeri");
        let method = CString::new("greedy_search").expect("senza zeri");
        // SAFETY: strutture C di puntatori e numeri: tutta a zero vuol dire
        // "non impostato" (frequenza e dimensioni le legge dal modello), come
        // nell'esempio `nemo-parakeet-c-api.c` della stessa versione.
        let mut config: RecognizerConfig = unsafe { std::mem::zeroed() };
        config.model_config.transducer.encoder = encoder.as_ptr();
        config.model_config.transducer.decoder = decoder.as_ptr();
        config.model_config.transducer.joiner = joiner.as_ptr();
        config.model_config.tokens = tokens.as_ptr();
        config.model_config.num_threads = threads;
        config.model_config.provider = provider.as_ptr();
        config.decoding_method = method.as_ptr();
        // SAFETY: le stringhe vivono fino alla fine della chiamata, che le copia.
        let ptr = unsafe { (lib.create_recognizer)(&config) };
        if ptr.is_null() {
            return Err(Error::msg(
                "Il modello della dettatura non si carica: prova a scaricarlo di nuovo.",
            ));
        }
        Ok(Self { lib, ptr, files })
    }

    /// Il testo di un audio mono a 16 kHz.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        let n =
            i32::try_from(samples.len()).map_err(|_| Error::msg("registrazione troppo lunga"))?;
        // SAFETY: `ptr` è valido finché esiste `self`; il flusso e il risultato
        // si liberano qui con le funzioni della libreria, una volta sola.
        unsafe {
            let stream = (self.lib.create_stream)(self.ptr);
            if stream.is_null() {
                return Err(Error::msg("La dettatura non è riuscita a partire."));
            }
            (self.lib.accept_waveform)(
                stream,
                crate::audio::SAMPLE_RATE as i32,
                samples.as_ptr(),
                n,
            );
            (self.lib.decode)(self.ptr, stream);
            let result = (self.lib.get_result)(stream);
            let text = if result.is_null() || (*result).text.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr((*result).text)
                    .to_string_lossy()
                    .into_owned()
            };
            if !result.is_null() {
                (self.lib.destroy_result)(result);
            }
            (self.lib.destroy_stream)(stream);
            Ok(text.trim().to_string())
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        // SAFETY: `ptr` viene da `create_recognizer` e si libera una volta sola.
        unsafe { (self.lib.destroy_recognizer)(self.ptr) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dimensioni e posizioni misurate compilando `c-api.h` della v1.13.8 con
    /// MSVC x64 il 30-11-2026: se le strutture in Rust non le ricalcano, la
    /// libreria leggerebbe i campi nel posto sbagliato.
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn strutture_uguali_a_c_api_h() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<RecognizerConfig>(), 608);
        assert_eq!(size_of::<OfflineModelConfig>(), 504);
        assert_eq!(offset_of!(RecognizerConfig, model_config), 8);
        assert_eq!(offset_of!(OfflineModelConfig, tokens), 96);
        assert_eq!(offset_of!(OfflineModelConfig, num_threads), 104);
        assert_eq!(offset_of!(OfflineModelConfig, provider), 112);
        assert_eq!(offset_of!(RecognizerConfig, decoding_method), 528);
        assert_eq!(offset_of!(RecognizerConfig, hr), 584);
        assert_eq!(size_of::<TtsConfig>(), 448);
        assert_eq!(size_of::<KittenConfig>(), 40);
        assert_eq!(offset_of!(TtsConfig, max_num_sentences), 424);
        assert_eq!(offset_of!(TtsConfig, silence_scale), 440);
    }

    #[test]
    fn file_del_modello_della_dettatura_trovati() {
        let dir = std::env::temp_dir().join(format!("voce-asr-{}", std::process::id()));
        let inner = dir.join("sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8");
        std::fs::create_dir_all(inner.join("test_wavs")).unwrap();
        for name in ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx"] {
            std::fs::write(inner.join(name), b"x").unwrap();
        }
        assert_eq!(AsrFiles::find(&dir), None, "senza tokens.txt");
        std::fs::write(inner.join("tokens.txt"), b"x").unwrap();
        let files = AsrFiles::find(&dir).unwrap();
        assert!(files.encoder.ends_with("encoder.int8.onnx"));
        assert!(files.joiner.ends_with("joiner.int8.onnx"));
        let _ = std::fs::remove_dir_all(&dir);
    }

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
