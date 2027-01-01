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
pub(crate) const LIBRARY: &str = "sherpa-onnx-c-api.dll";
#[cfg(not(windows))]
pub(crate) const LIBRARY: &str = "libsherpa-onnx-c-api.so";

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

#[repr(C)]
struct GenerationConfig {
    silence_scale: c_float,
    speed: c_float,
    sid: i32,
    reference_audio: *const c_float,
    reference_audio_len: i32,
    reference_sample_rate: i32,
    reference_text: *const c_char,
    num_steps: i32,
    extra: *const c_char,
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
type GenerateWithConfigFn = unsafe extern "C" fn(
    *const c_void,
    *const c_char,
    *const GenerationConfig,
    *const c_void,
    *mut c_void,
) -> *const GeneratedAudio;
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
    generate_with_config: Option<GenerateWithConfigFn>,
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
    #[cfg(unix)]
    _deps: Vec<libloading::Library>,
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
            #[cfg(unix)]
            let deps = {
                // Su Linux `libsherpa-onnx-c-api.so` dipende da `libonnxruntime.so`
                // nella stessa cartella: precaricarla con RTLD_GLOBAL evita di
                // dipendere da `LD_LIBRARY_PATH` o dall'RPATH dell'archivio.
                let mut loaded = Vec::new();
                let mut ort_path = Some(dir.join("libonnxruntime.so")).filter(|p| p.is_file());
                if ort_path.is_none()
                    && let Ok(entries) = std::fs::read_dir(&dir)
                {
                    ort_path = entries
                        .flatten()
                        .map(|e| e.path())
                        .find(|p| {
                            p.is_file()
                                && p.file_name()
                                    .and_then(|n| n.to_str())
                                    .is_some_and(|n| n.starts_with("libonnxruntime.so."))
                        });
                }
                if let Some(ort) = ort_path
                    && let Ok(dep) = libloading::os::unix::Library::open(
                        Some(&ort),
                        libloading::os::unix::RTLD_NOW | libloading::os::unix::RTLD_GLOBAL,
                    )
                {
                    loaded.push(dep.into());
                }
                loaded
            };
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
                generate_with_config: lib
                    .get::<GenerateWithConfigFn>(b"SherpaOnnxOfflineTtsGenerateWithConfig\0")
                    .ok()
                    .map(|f| *f),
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
                #[cfg(unix)]
                _deps: deps,
            })
        }
    }
}

/// Se `dir` ha una sola sottocartella (come negli archivi estratti) entra lì.
fn unwrap_single_dir(dir: &Path) -> PathBuf {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        return entries[0].clone();
    }
    // Negli archivi scaricati spesso c'è solo la sottocartella del modello,
    // oppure anche espeak-ng-data accanto ai file: entra nella sottocartella
    // se nella radice non ci sono `.onnx` né `tokens.txt`.
    let has_root_files = entries.iter().any(|p| {
        p.is_file()
            && (p.extension().is_some_and(|e| e == "onnx")
                || p.file_name()
                    .is_some_and(|n| n == "tokens.txt" || n == "vocab.json"))
    });
    if !has_root_files && let Some(sub) = entries.iter().find(|p| p.is_dir()) {
        return sub.clone();
    }
    dir.to_path_buf()
}

fn find_onnx_prefix(dir: &Path, prefix: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".onnx"))
        })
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
        Self::find_with_espeak(dir, None)
    }

    pub fn find_with_espeak(dir: &Path, fallback_espeak: Option<&Path>) -> Option<Self> {
        let inner = unwrap_single_dir(dir);
        let model = std::fs::read_dir(&inner)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "onnx"))?;
        let tokens = inner.join("tokens.txt");
        if !tokens.is_file() {
            return None;
        }
        let local_espeak = inner.join("espeak-ng-data");
        let data_dir = if local_espeak.is_dir() {
            local_espeak
        } else {
            fallback_espeak.filter(|p| p.is_dir())?.to_path_buf()
        };
        Some(Self {
            model,
            tokens,
            data_dir,
        })
    }
}

/// I file di Pocket TTS (clonazione vocale zero-shot con audio di riferimento).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PocketFiles {
    pub lm_flow: PathBuf,
    pub lm_main: PathBuf,
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub text_conditioner: PathBuf,
    pub vocab_json: PathBuf,
    pub token_scores_json: PathBuf,
}

impl PocketFiles {
    pub fn find(dir: &Path) -> Option<Self> {
        let inner = unwrap_single_dir(dir);
        let vocab_json = inner.join("vocab.json");
        let token_scores_json = inner.join("token_scores.json");
        if !vocab_json.is_file() || !token_scores_json.is_file() {
            return None;
        }
        Some(Self {
            lm_flow: find_onnx_prefix(&inner, "lm_flow")?,
            lm_main: find_onnx_prefix(&inner, "lm_main")?,
            encoder: find_onnx_prefix(&inner, "encoder")?,
            decoder: find_onnx_prefix(&inner, "decoder")?,
            text_conditioner: find_onnx_prefix(&inner, "text_conditioner")?,
            vocab_json,
            token_scores_json,
        })
    }
}

/// I file di un modello Kokoro (multi-voce) per sherpa-onnx.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KokoroFiles {
    pub model: PathBuf,
    pub voices: PathBuf,
    pub tokens: PathBuf,
    pub data_dir: PathBuf,
    pub lexicon: Option<PathBuf>,
    pub lang: Option<String>,
}

impl KokoroFiles {
    pub fn find_with_espeak(dir: &Path, fallback_espeak: Option<&Path>) -> Option<Self> {
        let inner = unwrap_single_dir(dir);
        let voices = inner.join("voices.bin");
        let tokens = inner.join("tokens.txt");
        if !voices.is_file() || !tokens.is_file() {
            return None;
        }
        let model = find_onnx_prefix(&inner, "model")?;
        let local_espeak = inner.join("espeak-ng-data");
        let data_dir = if local_espeak.is_dir() {
            local_espeak
        } else {
            fallback_espeak.filter(|p| p.is_dir())?.to_path_buf()
        };
        let lexicon = std::fs::read_dir(&inner)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("lexicon") && n.ends_with(".txt"))
            });
        Some(Self {
            model,
            voices,
            tokens,
            data_dir,
            lexicon,
            lang: None,
        })
    }
}

/// I file di un modello Matcha (modello acustico + vocoder) per sherpa-onnx.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchaFiles {
    pub acoustic_model: PathBuf,
    pub vocoder: PathBuf,
    pub tokens: PathBuf,
    pub data_dir: Option<PathBuf>,
    pub lexicon: Option<PathBuf>,
}

impl MatchaFiles {
    pub fn find_with_espeak(dir: &Path, fallback_espeak: Option<&Path>) -> Option<Self> {
        let inner = unwrap_single_dir(dir);
        let tokens = inner.join("tokens.txt");
        if !tokens.is_file() {
            return None;
        }
        let files: Vec<PathBuf> = std::fs::read_dir(&inner)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .collect();
        let vocoder = files
            .iter()
            .find(|p| {
                p.is_file()
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        let low = n.to_ascii_lowercase();
                        low.ends_with(".onnx")
                            && (low.contains("vocos")
                                || low.contains("hifigan")
                                || low.contains("vocoder"))
                    })
            })?
            .clone();
        let acoustic_model = files
            .iter()
            .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "onnx") && **p != vocoder)?
            .clone();
        let local_espeak = inner.join("espeak-ng-data");
        let data_dir = if local_espeak.is_dir() {
            Some(local_espeak)
        } else {
            fallback_espeak
                .filter(|p| p.is_dir())
                .map(Path::to_path_buf)
        };
        let lexicon = files
            .iter()
            .find(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("lexicon") && n.ends_with(".txt"))
            })
            .cloned();
        Some(Self {
            acoustic_model,
            vocoder,
            tokens,
            data_dir,
            lexicon,
        })
    }
}

/// Qualsiasi modello TTS riconosciuto da sherpa-onnx.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TtsModelFiles {
    Vits(PiperFiles),
    Pocket(PocketFiles),
    Kokoro(KokoroFiles),
    Matcha(MatchaFiles),
}

impl TtsModelFiles {
    /// Riconosce automaticamente l'architettura TTS nella cartella.
    pub fn find(dir: &Path, fallback_espeak: Option<&Path>) -> Option<Self> {
        if let Some(p) = PocketFiles::find(dir) {
            return Some(Self::Pocket(p));
        }
        if let Some(k) = KokoroFiles::find_with_espeak(dir, fallback_espeak) {
            return Some(Self::Kokoro(k));
        }
        if let Some(m) = MatchaFiles::find_with_espeak(dir, fallback_espeak) {
            return Some(Self::Matcha(m));
        }
        PiperFiles::find_with_espeak(dir, fallback_espeak).map(Self::Vits)
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Vits(_) => "piper",
            Self::Pocket(_) => "pocket",
            Self::Kokoro(_) => "kokoro",
            Self::Matcha(_) => "matcha",
        }
    }
}

/// Informazioni estratte durante l'importazione di un modello Piper `.onnx` + `.onnx.json`.
#[derive(Debug, Clone)]
pub struct PiperImportInfo {
    pub language: Option<String>,
    pub num_speakers: i32,
    pub noise: (f32, f32),
}

/// Importa un file Piper `.onnx` con il suo `.onnx.json` in `dest_dir`,
/// generando `tokens.txt` e aggiungendo i metadati ONNX richiesti da
/// sherpa-onnx se mancano. Non modifica i file originali.
pub fn import_piper_onnx(
    onnx_src: &Path,
    json_src: &Path,
    dest_dir: &Path,
) -> Result<PiperImportInfo> {
    let raw = std::fs::read_to_string(json_src)
        .map_err(|_| Error::msg("File di configurazione .onnx.json non leggibile."))?;
    let cfg: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| Error::msg("Il file .onnx.json non è un JSON valido."))?;
    let phoneme_map = cfg
        .get("phoneme_id_map")
        .and_then(|v| v.as_object())
        .ok_or_else(|| Error::msg("Nel file .onnx.json manca phoneme_id_map."))?;

    let mut tokens: Vec<(i64, &str)> = Vec::with_capacity(phoneme_map.len());
    for (phoneme, ids) in phoneme_map {
        if let Some(id) = ids
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.as_i64())
        {
            tokens.push((id, phoneme.as_str()));
        }
    }
    if tokens.is_empty() {
        return Err(Error::msg(
            "Nel file .onnx.json non ci sono simboli (phoneme_id_map).",
        ));
    }
    tokens.sort_by_key(|(id, _)| *id);

    let sample_rate = cfg
        .pointer("/audio/sample_rate")
        .and_then(|v| v.as_i64())
        .unwrap_or(22_050);
    let num_speakers = cfg
        .get("num_speakers")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .max(1) as i32;
    let voice = cfg
        .pointer("/espeak/voice")
        .and_then(|v| v.as_str())
        .unwrap_or("en-us");
    let language_name = cfg
        .pointer("/language/name_english")
        .and_then(|v| v.as_str())
        .unwrap_or("English");
    let lang_code = cfg
        .pointer("/language/family")
        .and_then(|v| v.as_str())
        .or_else(|| cfg.pointer("/language/code").and_then(|v| v.as_str()))
        .map(|s| s.split(['_', '-']).next().unwrap_or(s).to_ascii_lowercase());
    let noise_scale = cfg
        .pointer("/inference/noise_scale")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.667) as f32;
    let noise_w = cfg
        .pointer("/inference/noise_w")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.8) as f32;

    std::fs::create_dir_all(dest_dir)?;
    let mut tokens_txt = String::new();
    for (id, phoneme) in &tokens {
        if phoneme.contains(['\n', '\r']) || phoneme.is_empty() {
            continue;
        }
        tokens_txt.push_str(phoneme);
        tokens_txt.push(' ');
        tokens_txt.push_str(&id.to_string());
        tokens_txt.push('\n');
    }
    std::fs::write(dest_dir.join("tokens.txt"), tokens_txt)?;

    let file_name = onnx_src
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| n.ends_with(".onnx"))
        .unwrap_or("model.onnx");
    let dest_onnx = dest_dir.join(file_name);
    std::fs::copy(onnx_src, &dest_onnx)?;

    if !crate::companion::has_sherpa_metadata(&dest_onnx) {
        let meta = [
            ("model_type", "vits".to_string()),
            ("comment", "piper".to_string()),
            ("language", language_name.to_string()),
            ("voice", voice.to_string()),
            ("has_espeak", "1".to_string()),
            ("n_speakers", num_speakers.to_string()),
            ("sample_rate", sample_rate.to_string()),
        ];
        append_onnx_metadata(&dest_onnx, &meta)?;
    }

    Ok(PiperImportInfo {
        language: lang_code,
        num_speakers,
        noise: (noise_scale, noise_w),
    })
}

/// Appende coppie `(key, value)` al campo ripetuto `metadata_props` (campo 14,
/// tipo 2) di un file ONNX (Protobuf `ModelProto`).
fn append_onnx_metadata(onnx_path: &Path, entries: &[(&str, String)]) -> Result<()> {
    use std::io::Write;
    let mut buf = Vec::new();
    for (key, value) in entries {
        let mut entry = Vec::new();
        encode_pb_string(&mut entry, 1, key.as_bytes());
        encode_pb_string(&mut entry, 2, value.as_bytes());
        // Campo 14 (metadata_props), wire type 2 (length-delimited): (14 << 3) | 2 = 0x72.
        buf.push(0x72);
        encode_pb_varint(&mut buf, entry.len() as u64);
        buf.extend_from_slice(&entry);
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(onnx_path)?;
    file.write_all(&buf)?;
    Ok(())
}

fn encode_pb_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn encode_pb_string(out: &mut Vec<u8>, field: u8, bytes: &[u8]) {
    out.push((field << 3) | 2);
    encode_pb_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

/// Una voce caricata.
pub struct Voice {
    lib: Arc<Library>,
    tts: *const c_void,
    pub files: TtsModelFiles,
}

fn c_path(path: &Path) -> Result<CString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| Error::msg("percorso della voce non valido"))
    }
    #[cfg(not(unix))]
    {
        CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| Error::msg("percorso della voce non valido"))
    }
}

impl Voice {
    pub fn load(
        lib: Arc<Library>,
        files: PiperFiles,
        threads: i32,
        noise: (f32, f32),
    ) -> Result<Self> {
        Self::load_model(lib, TtsModelFiles::Vits(files), threads, noise)
    }

    pub fn load_model(
        lib: Arc<Library>,
        files: TtsModelFiles,
        threads: i32,
        noise: (f32, f32),
    ) -> Result<Self> {
        let provider = CString::new("cpu").expect("senza zeri");
        // SAFETY: una struttura C fatta di puntatori, numeri e altre strutture
        // dello stesso tipo: tutta a zero vuol dire "non impostato".
        let mut config: TtsConfig = unsafe { std::mem::zeroed() };
        // Tiene in vita tutte le `CString` fino al termine di `create`.
        let mut keep: Vec<CString> = Vec::new();
        let mut hold = |s: CString| -> *const c_char {
            let ptr = s.as_ptr();
            keep.push(s);
            ptr
        };
        match &files {
            TtsModelFiles::Vits(f) => {
                config.model.vits.model = hold(c_path(&f.model)?);
                config.model.vits.tokens = hold(c_path(&f.tokens)?);
                config.model.vits.data_dir = hold(c_path(&f.data_dir)?);
                config.model.vits.noise_scale = noise.0;
                config.model.vits.noise_scale_w = noise.1;
                config.model.vits.length_scale = 1.0;
            }
            TtsModelFiles::Pocket(f) => {
                config.model.pocket.lm_flow = hold(c_path(&f.lm_flow)?);
                config.model.pocket.lm_main = hold(c_path(&f.lm_main)?);
                config.model.pocket.encoder = hold(c_path(&f.encoder)?);
                config.model.pocket.decoder = hold(c_path(&f.decoder)?);
                config.model.pocket.text_conditioner = hold(c_path(&f.text_conditioner)?);
                config.model.pocket.vocab_json = hold(c_path(&f.vocab_json)?);
                config.model.pocket.token_scores_json = hold(c_path(&f.token_scores_json)?);
                config.model.pocket.voice_embedding_cache_capacity = 50;
            }
            TtsModelFiles::Kokoro(f) => {
                config.model.kokoro.model = hold(c_path(&f.model)?);
                config.model.kokoro.voices = hold(c_path(&f.voices)?);
                config.model.kokoro.tokens = hold(c_path(&f.tokens)?);
                config.model.kokoro.data_dir = hold(c_path(&f.data_dir)?);
                config.model.kokoro.length_scale = 1.0;
                if let Some(lex) = &f.lexicon {
                    config.model.kokoro.lexicon = hold(c_path(lex)?);
                }
                if let Some(lang) = &f.lang
                    && let Ok(c) = CString::new(lang.as_str())
                {
                    config.model.kokoro.lang = hold(c);
                }
            }
            TtsModelFiles::Matcha(f) => {
                config.model.matcha.acoustic_model = hold(c_path(&f.acoustic_model)?);
                config.model.matcha.vocoder = hold(c_path(&f.vocoder)?);
                config.model.matcha.tokens = hold(c_path(&f.tokens)?);
                if let Some(dd) = &f.data_dir {
                    config.model.matcha.data_dir = hold(c_path(dd)?);
                }
                if let Some(lex) = &f.lexicon {
                    config.model.matcha.lexicon = hold(c_path(lex)?);
                }
                config.model.matcha.noise_scale = noise.0;
                config.model.matcha.length_scale = 1.0;
            }
        }
        config.model.num_threads = threads;
        config.model.provider = provider.as_ptr();
        config.max_num_sentences = 1;
        config.silence_scale = 0.2;
        // SAFETY: le stringhe vivono fino alla fine della chiamata, che le copia.
        let tts = unsafe { (lib.create)(&config) };
        drop(keep);
        if tts.is_null() {
            return Err(Error::msg(match &files {
                TtsModelFiles::Pocket(_) => {
                    "Il modello per le voci campionate (Pocket TTS) non si carica: prova a scaricarlo di nuovo."
                }
                _ => "La voce Piper non si carica: prova a scaricarla di nuovo.",
            }));
        }
        Ok(Self { lib, tts, files })
    }

    /// Dice `text`: campioni mono e frequenza. `speed` 1 = normale.
    pub fn speak(&self, text: &str, speed: f32) -> Result<(Vec<f32>, u32)> {
        self.speak_with(text, speed, 0, None)
    }

    /// Come [`Voice::speak`], ma supporta `sid` (multi-voce) e audio di
    /// riferimento per la clonazione vocale zero-shot (Pocket TTS).
    pub fn speak_with(
        &self,
        text: &str,
        speed: f32,
        sid: i32,
        reference: Option<(&[f32], u32)>,
    ) -> Result<(Vec<f32>, u32)> {
        let text = CString::new(text.replace('\0', " ")).expect("zeri tolti");
        let speed = speed.clamp(0.5, 3.0);
        // SAFETY: `tts` è valido finché esiste `self`; l'audio restituito si
        // copia e si libera subito con la funzione della libreria.
        unsafe {
            let audio = if let Some(gen_cfg) = self.lib.generate_with_config {
                let mut cfg: GenerationConfig = std::mem::zeroed();
                cfg.silence_scale = 0.2;
                cfg.speed = speed;
                cfg.sid = sid;
                let extra =
                    CString::new("{\"max_reference_audio_len\": 15.0}").expect("senza zeri");
                if let Some((samples, sample_rate)) = reference {
                    cfg.reference_audio = samples.as_ptr();
                    cfg.reference_audio_len = i32::try_from(samples.len()).unwrap_or(i32::MAX);
                    cfg.reference_sample_rate = sample_rate as i32;
                    cfg.extra = extra.as_ptr();
                }
                gen_cfg(
                    self.tts,
                    text.as_ptr(),
                    &cfg,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
            } else if reference.is_some() {
                return Err(Error::msg(
                    "Questa versione di sherpa-onnx non supporta le voci campionate.",
                ));
            } else {
                (self.lib.generate)(self.tts, text.as_ptr(), sid, speed)
            };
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
        let inner = unwrap_single_dir(dir);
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
        assert_eq!(size_of::<GenerationConfig>(), 56);
        assert_eq!(offset_of!(GenerationConfig, reference_audio), 16);
        assert_eq!(offset_of!(GenerationConfig, reference_sample_rate), 28);
        assert_eq!(offset_of!(GenerationConfig, reference_text), 32);
        assert_eq!(offset_of!(GenerationConfig, extra), 48);
    }

    #[test]
    fn importa_piper_onnx_e_trova_pocket() {
        let dir = std::env::temp_dir().join(format!("voce-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src_onnx = dir.join("mia.onnx");
        let src_json = dir.join("mia.onnx.json");
        std::fs::write(&src_onnx, b"\x08\x07").unwrap();
        std::fs::write(
            &src_json,
            r#"{
              "audio": { "sample_rate": 22050 },
              "espeak": { "voice": "it" },
              "language": { "code": "it_IT", "family": "it", "name_english": "Italian" },
              "num_speakers": 1,
              "inference": { "noise_scale": 0.5, "noise_w": 0.4 },
              "phoneme_id_map": { "_": [0], "a": [14] }
            }"#,
        )
        .unwrap();
        let dest = dir.join("out");
        let info = import_piper_onnx(&src_onnx, &src_json, &dest).unwrap();
        assert_eq!(info.language.as_deref(), Some("it"));
        assert_eq!(info.num_speakers, 1);
        assert!(crate::companion::has_sherpa_metadata(
            &dest.join("mia.onnx")
        ));
        assert_eq!(
            std::fs::read_to_string(dest.join("tokens.txt")).unwrap(),
            "_ 0\na 14\n"
        );

        let pocket = dir.join("pocket");
        std::fs::create_dir_all(&pocket).unwrap();
        for name in [
            "lm_flow.int8.onnx",
            "lm_main.int8.onnx",
            "encoder.onnx",
            "decoder.int8.onnx",
            "text_conditioner.onnx",
            "vocab.json",
            "token_scores.json",
        ] {
            std::fs::write(pocket.join(name), b"x").unwrap();
        }
        assert!(matches!(
            TtsModelFiles::find(&pocket, None),
            Some(TtsModelFiles::Pocket(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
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
