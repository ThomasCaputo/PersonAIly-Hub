//! Voce in chat (ADR 0032): premi e parla, risposte lette ad alta voce.
//! Microfono, altoparlante e sintesi stanno nel nucleo, non nella finestra:
//! il companion (ADR 0033) li riuserà così come sono. I metodi di
//! [`Core`](crate::Core) sono in `ops/voice.rs`.

pub mod devices;
pub mod encode;
pub mod files;
pub mod sherpa;
pub mod speech_text;
pub mod windows_tts;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::local::install::EngineFile;
use devices::{AudioDevice, Player, Recorder};
use windows_tts::SystemVoice;

/// La voce Piper e il sintetizzatore di Windows si chiudono dopo questo
/// tempo senza leggere, e liberano la memoria.
const SYNTH_IDLE: Duration = Duration::from_secs(5 * 60);
/// Dopo l'ultima frase l'altoparlante resta aperto ancora un momento: il
/// sistema ha in pancia qualche millisecondo di audio da suonare.
const PLAYER_TAIL: Duration = Duration::from_millis(400);

/// Quale motore dice il testo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum VoiceEngine {
    /// Le voci installate nel sistema (Windows): nessun download.
    Windows,
    /// sherpa-onnx con una voce Piper scaricata dal catalogo.
    Piper,
    /// Modello vocale locale caricato dall'utente (Piper/VITS, Kokoro, Matcha).
    Custom,
    /// Voce campionata (da file audio o microfono) con Pocket TTS.
    Sample,
}

/// Una voce scelta: il motore e il suo identificatore (l'Id di Windows o
/// quello del catalogo Piper).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceRef {
    pub engine: VoiceEngine,
    pub id: String,
}

/// Le scelte dell'utente, salvate nell'archivio (e quindi nei backup).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    /// La voce per l'italiano; `None` = la prima voce di Windows in italiano.
    pub voice_it: Option<VoiceRef>,
    pub voice_en: Option<VoiceRef>,
    /// Velocità della lettura: 1 = normale.
    pub rate: f32,
    /// Il microfono e l'altoparlante; `None` = quelli predefiniti del sistema.
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    /// Invia subito il messaggio detto, senza rivederlo.
    pub auto_send: bool,
    /// Leggi da sola la risposta a un messaggio detto a voce.
    pub auto_read: bool,
    /// Il tasto da tenere premuto per parlare (come lo scrive il browser,
    /// con i modificatori: `F9`, `Ctrl+Space`); vuoto = nessuno.
    pub shortcut: String,
    /// Con che cosa si trascrive la dettatura (ADR 0035).
    pub dictation: DictationEngine,
}

/// Il motore della dettatura (ADR 0035).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationEngine {
    /// Parakeet in memoria con sherpa-onnx, sul processore, se è scaricato e
    /// la lingua è tra le sue; altrimenti come `Transcription`.
    #[default]
    Fast,
    /// Il modello degli audio allegati in chat, dalla coda delle trascrizioni
    /// (ADR 0032).
    Transcription,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            voice_it: None,
            voice_en: None,
            rate: 1.0,
            input_device: None,
            output_device: None,
            auto_send: false,
            auto_read: true,
            shortcut: "F9".into(),
            dictation: DictationEngine::Fast,
        }
    }
}

/// Una voce Piper dell'elenco: archivio della release `tts-models` di
/// sherpa-onnx, con dimensione e impronta pubblicate (controllate il 29-11-2026).
#[derive(Debug, Clone, Copy)]
pub struct PiperVoice {
    pub id: &'static str,
    pub name: &'static str,
    /// `it` o `en`.
    pub language: &'static str,
    pub female: bool,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    /// La licenza permette l'uso commerciale.
    pub commercial: bool,
    /// I valori consigliati dal modello (`noise_scale`, `noise_w`).
    pub noise: (f32, f32),
}

/// Le voci proposte, per lingua, la consigliata per prima.
pub const PIPER_VOICES: &[PiperVoice] = &[
    PiperVoice {
        id: "it_IT-paola-medium",
        name: "Paola",
        language: "it",
        female: true,
        file: "vits-piper-it_IT-paola-medium.tar.bz2",
        size: 67_221_173,
        sha256: "7541f75778afa164e44e34baaef63befad7698595df26a95ca944b63ef1a16b4",
        license: "CC0 1.0",
        license_url: "https://huggingface.co/rhasspy/piper-voices/blob/main/it/it_IT/paola/medium/MODEL_CARD",
        commercial: true,
        noise: (0.5, 0.333),
    },
    PiperVoice {
        id: "it_IT-miro-high",
        name: "Miro",
        language: "it",
        female: false,
        file: "vits-piper-it_IT-miro-high.tar.bz2",
        size: 67_162_890,
        sha256: "4612a986f49680b571b8fe0b03f0b292b34c843178fd6e07826bf52de10157c4",
        license: "CC BY-NC-SA 4.0",
        license_url: "https://huggingface.co/csukuangfj/vits-piper-it_IT-miro-high",
        commercial: false,
        noise: (0.667, 0.8),
    },
    PiperVoice {
        id: "it_IT-riccardo-x_low",
        name: "Riccardo",
        language: "it",
        female: false,
        file: "vits-piper-it_IT-riccardo-x_low.tar.bz2",
        size: 26_496_614,
        sha256: "8ad0791558ae2b3e96054fc5756ae3ae2f6457fb1765bc01f43bbab85e0a7021",
        license: "M-AILABS Speech Dataset",
        license_url: "https://www.caito.de/2019/01/03/the-m-ailabs-speech-dataset/",
        commercial: true,
        noise: (0.667, 0.8),
    },
    PiperVoice {
        id: "en_US-amy-medium",
        name: "Amy",
        language: "en",
        female: true,
        file: "vits-piper-en_US-amy-medium.tar.bz2",
        size: 67_223_746,
        sha256: "9a5d1fc497f85e8022b785bff5f8105203b1e33099ee6265203efc70b0cb0264",
        license: "CC BY-SA 4.0",
        license_url: "https://github.com/MycroftAI/mimic3-voices",
        commercial: true,
        noise: (0.5, 0.333),
    },
    PiperVoice {
        id: "en_US-ryan-medium",
        name: "Ryan",
        language: "en",
        female: false,
        file: "vits-piper-en_US-ryan-medium.tar.bz2",
        size: 67_213_100,
        sha256: "c546af78b6395b4e7c4ce1ed899438b64426a362f5d4ec5fecd090ded9ad7505",
        license: "CC BY-NC-SA 4.0",
        license_url: "https://www.kaggle.com/datasets/roholazandie/ryanspeech",
        commercial: false,
        noise: (0.667, 0.8),
    },
    PiperVoice {
        id: "en_US-lessac-medium",
        name: "Lessac",
        language: "en",
        female: true,
        file: "vits-piper-en_US-lessac-medium.tar.bz2",
        size: 67_230_653,
        sha256: "9e3febfacf0abf4270172d2958bcec246032b7e88efc2720840cc80c93de334e",
        license: "Blizzard Challenge 2013",
        license_url: "https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html",
        commercial: false,
        noise: (0.667, 0.8),
    },
];

pub const PIPER_RELEASE_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models";

/// Il modello della dettatura (ADR 0035): Parakeet TDT 0.6B v3 in int8 per
/// sherpa-onnx, dalla release `asr-models` (dimensione e impronta lette
/// dall'API di GitHub il 30-11-2026).
pub const DICTATION_MODEL: EngineFile = EngineFile {
    name: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2",
    size: 487_211_443,
    sha256: "1495e91b59d7fc53ddca91f3431758ec99f8fa253fdb0e1e851be0f72b14b0f9",
};
/// L'identificatore del modello tra i download della voce.
pub const DICTATION_MODEL_ID: &str = "parakeet-tdt-0.6b-v3-int8";
pub const DICTATION_RELEASE_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models";
pub const DICTATION_LICENSE: &str = "CC BY 4.0";
pub const DICTATION_LICENSE_URL: &str = "https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3";
/// La dettatura si scarica dalla memoria dopo questo tempo senza usarla.
pub const DICTATION_IDLE: Duration = Duration::from_secs(5 * 60);

/// Il modello della clonazione vocale (Pocket TTS int8 per sherpa-onnx):
/// clona una voce da un breve campione audio in 6 lingue (italiano e inglese compresi).
pub const POCKET_MODEL_ID: &str = "pocket-tts-int8";
pub const POCKET_MODEL: EngineFile = EngineFile {
    name: "sherpa-onnx-pocket-tts-int8-2026-01-26.tar.bz2",
    size: 98_337_865,
    sha256: "f4da7c7bd465f7b91e89191487fe90504396a51d6f0bcf94d0787633e2657293",
};
pub const POCKET_LICENSE: &str = "CC BY 4.0";
pub const POCKET_LICENSE_URL: &str = "https://huggingface.co/kyutai/pocket-tts";
/// Frequenza (Hz) e durata massima (s) dei campioni vocali registrati o importati.
pub const SAMPLE_RATE_CLONE: u32 = 24_000;
pub const SAMPLE_MAX_SECS: u32 = 20;

/// Cartella dei modelli della dettatura.
pub fn dictation_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join("voice-asr")
}

pub fn dictation_files(data_dir: &Path, custom_dir: Option<&str>) -> Option<sherpa::AsrFiles> {
    if let Some(custom) = custom_dir
        && let Some(files) = sherpa::AsrFiles::find(Path::new(custom))
    {
        return Some(files);
    }
    sherpa::AsrFiles::find(&dictation_dir(data_dir).join(DICTATION_MODEL_ID))
}

/// Il modello della dettatura, come lo mostra l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationModelInfo {
    pub id: &'static str,
    pub size_bytes: u64,
    pub license: &'static str,
    pub license_url: &'static str,
    pub installed: bool,
    /// È caricato in memoria adesso.
    pub loaded: bool,
    /// Percorso di un modello locale caricato dall'utente, se scelto.
    pub custom_path: Option<String>,
}

/// Stato del modello per clonare/campionare le voci (Pocket TTS).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloningModelInfo {
    pub id: &'static str,
    pub size_bytes: u64,
    pub license: &'static str,
    pub license_url: &'static str,
    pub installed: bool,
    /// Percorso di un modello Pocket TTS locale scelto dall'utente, se presente.
    pub custom_path: Option<String>,
}

fn default_noise() -> (f32, f32) {
    (0.667, 0.8)
}

fn default_true() -> bool {
    true
}

/// Un modello vocale locale aggiunto dall'utente (Piper/VITS, Kokoro, Matcha).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserVoiceModel {
    pub id: String,
    pub name: String,
    /// `it`, `en`, o `multi`.
    pub language: String,
    /// `piper`, `kokoro`, `matcha`.
    pub kind: String,
    #[serde(default)]
    pub speaker_id: i32,
    #[serde(default = "default_noise")]
    pub noise: (f32, f32),
    /// Cartella del modello (relativa a `models/voices/custom/` se `owned`, altrimenti assoluta).
    pub path: String,
    #[serde(default = "default_true")]
    pub owned: bool,
    pub size_bytes: u64,
}

/// Una voce campionata dall'utente (da file audio o microfono).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSampleInfo {
    pub id: String,
    pub name: String,
    /// `it`, `en`, o `multi`.
    pub language: String,
    pub duration_secs: f32,
    pub size_bytes: u64,
}

pub fn piper_voice(id: &str) -> Option<&'static PiperVoice> {
    PIPER_VOICES.iter().find(|v| v.id == id)
}

/// La libreria di sherpa-onnx per Windows x64 (con runtime C collegato
/// dentro, MT) e per Linux x64.
#[cfg(windows)]
pub const SHERPA_FILES: &[EngineFile] = &[EngineFile {
    name: "sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-lib.tar.bz2",
    size: 8_032_957,
    sha256: "b8eedf41bd6d3779218887b48367bb7a3ece5aaa7667f01f69ee823a12b0a9e7",
}];
#[cfg(target_os = "linux")]
pub const SHERPA_FILES: &[EngineFile] = &[EngineFile {
    name: "sherpa-onnx-v1.13.8-linux-x64-shared-lib.tar.bz2",
    size: 9_816_899,
    sha256: "3892d184be41027e18165e67f549cd4e4cdd8dcd73ac5579e97afd55e14e30b6",
}];
#[cfg(not(any(windows, target_os = "linux")))]
pub const SHERPA_FILES: &[EngineFile] = &[];

pub fn sherpa_release_url() -> String {
    format!(
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/v{}",
        sherpa::SHERPA_ONNX_VERSION
    )
}

/// Cartella delle installazioni di sherpa-onnx.
pub fn sherpa_bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin").join("sherpa-onnx")
}

/// Dove sta la libreria della versione in uso.
pub fn sherpa_lib_dir(data_dir: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    let folder = format!(
        "sherpa-onnx-v{}-linux-x64-shared-lib",
        sherpa::SHERPA_ONNX_VERSION
    );
    #[cfg(not(target_os = "linux"))]
    let folder = format!(
        "sherpa-onnx-v{}-win-x64-shared-MT-Release-lib",
        sherpa::SHERPA_ONNX_VERSION
    );
    sherpa_bin_dir(data_dir)
        .join(sherpa::SHERPA_ONNX_VERSION)
        .join(folder)
        .join("lib")
}

pub fn sherpa_installed(data_dir: &Path) -> bool {
    !SHERPA_FILES.is_empty() && sherpa_lib_dir(data_dir).join(sherpa::LIBRARY).is_file()
}

/// Cartella delle voci Piper scaricate.
pub fn voices_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join("voices")
}

/// Cartella dei modelli vocali importati dall'utente.
pub fn custom_voices_dir(data_dir: &Path) -> PathBuf {
    voices_dir(data_dir).join("custom")
}

/// Cartella dei campioni audio delle voci campionate.
pub fn voice_samples_dir(data_dir: &Path) -> PathBuf {
    voices_dir(data_dir).join("samples")
}

/// `true` se `id` è un singolo nome di cartella/file sicuro (senza `/`, `\`, `..`, `:`).
pub(crate) fn is_safe_id(id: &str) -> bool {
    let mut comps = Path::new(id).components();
    !id.is_empty()
        && id.len() <= 200
        && !id.contains(['/', '\\', ':', '\0'])
        && matches!(comps.next(), Some(std::path::Component::Normal(_)))
        && comps.next().is_none()
}

/// Percorso del file WAV di una voce campionata.
pub fn voice_sample_wav(data_dir: &Path, id: &str) -> PathBuf {
    let safe = if is_safe_id(id) { id } else { "_invalid_" };
    voice_samples_dir(data_dir).join(safe).join("reference.wav")
}

pub fn pocket_dir(data_dir: &Path) -> PathBuf {
    voices_dir(data_dir).join(POCKET_MODEL_ID)
}

pub fn pocket_files(data_dir: &Path, custom_dir: Option<&str>) -> Option<sherpa::PocketFiles> {
    if let Some(custom) = custom_dir
        && let Some(files) = sherpa::PocketFiles::find(Path::new(custom))
    {
        return Some(files);
    }
    sherpa::PocketFiles::find(&pocket_dir(data_dir))
}

pub fn piper_files(data_dir: &Path, id: &str) -> Option<sherpa::PiperFiles> {
    if !is_safe_id(id) {
        return None;
    }
    sherpa::PiperFiles::find(&voices_dir(data_dir).join(id))
}

/// Trova una cartella `espeak-ng-data` da una qualunque voce Piper installata
/// (serve ai modelli Piper/Kokoro/Matcha caricati dall'utente senza `espeak-ng-data`).
pub fn any_espeak_data(data_dir: &Path) -> Option<PathBuf> {
    let direct = voices_dir(data_dir).join("espeak-ng-data");
    if direct.is_dir() {
        return Some(direct);
    }
    PIPER_VOICES
        .iter()
        .find_map(|v| piper_files(data_dir, v.id))
        .map(|f| f.data_dir)
}

/// Risolve la cartella su disco di un modello vocale caricato dall'utente.
pub fn custom_voice_dir(data_dir: &Path, model: &UserVoiceModel) -> PathBuf {
    if model.owned {
        let safe = if is_safe_id(&model.path) {
            model.path.as_str()
        } else {
            "_invalid_"
        };
        custom_voices_dir(data_dir).join(safe)
    } else {
        PathBuf::from(&model.path)
    }
}

/// Ciò che succede alla voce, per l'interfaccia.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VoiceEvent {
    /// Il volume del microfono (0–1), mentre registra.
    Level { level: f32 },
    /// La registrazione è arrivata a 5 minuti: il resto non si sente.
    RecordingLimit,
    /// Si sta leggendo la risposta `key`; `None` = la lettura è finita.
    Speaking { key: Option<String> },
    /// La lettura si è fermata per un errore.
    SpeakError { message: String },
    /// Il volume dell'audio che sta suonando (0–1), mentre legge: il
    /// companion ci muove la bocca (ADR 0033).
    Output { level: f32 },
}

/// Una voce Piper dell'elenco, come la mostra l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PiperVoiceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub female: bool,
    pub size_bytes: u64,
    pub license: &'static str,
    pub license_url: &'static str,
    pub commercial: bool,
    pub installed: bool,
}

/// Un download della voce (il motore o una voce), in corso o finito.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceDownload {
    /// `sherpa-onnx` o l'identificatore di una voce.
    pub id: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub running: bool,
    pub error: Option<String>,
}

/// Tutto ciò che mostra Impostazioni → Voce.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub settings: VoiceSettings,
    pub system_voices: Vec<SystemVoice>,
    pub piper_voices: Vec<PiperVoiceInfo>,
    pub custom_voices: Vec<UserVoiceModel>,
    pub voice_samples: Vec<VoiceSampleInfo>,
    pub cloning_model: CloningModelInfo,
    pub sherpa_version: &'static str,
    /// sherpa-onnx si può scaricare su questo sistema.
    pub sherpa_available: bool,
    pub sherpa_installed: bool,
    pub sherpa_bytes: u64,
    pub inputs: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub downloads: Vec<VoiceDownload>,
    pub dictation_model: DictationModelInfo,
    /// Il microfono è acceso per la dettatura.
    pub recording: bool,
    /// Il microfono è acceso per campionare una voce.
    pub sampling: bool,
    /// La risposta che si sta leggendo.
    pub speaking: Option<String>,
}

/// La voce con cui dire una frase, già risolta.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SynthVoice {
    Windows(String),
    Sherpa {
        lib_dir: PathBuf,
        files: Box<sherpa::TtsModelFiles>,
        noise: (f32, f32),
        speaker_id: i32,
        /// Audio di riferimento per Pocket TTS zero-shot voice cloning.
        reference_wav: Option<PathBuf>,
    },
}

/// Un lavoro per il thread che parla.
pub(crate) enum SynthJob {
    Say {
        generation: u64,
        text: String,
        voice: SynthVoice,
        rate: f32,
        output: Option<String>,
    },
    /// Dopo l'ultima frase: quando l'audio finisce, la lettura è conclusa.
    End { generation: u64 },
    /// Chiude la voce caricata (prima di cancellarne i file).
    Unload(Sender<()>),
}

/// La lettura in corso.
pub(crate) struct Session {
    pub key: String,
    /// La lettura a cui appartiene: quando finisce, la sessione si toglie.
    pub generation: u64,
    /// Fin dove il testo è già stato mandato a dire (in byte).
    pub consumed: usize,
    pub language: Option<speech_text::SpeechLanguage>,
    pub voice: Option<SynthVoice>,
    pub finished: bool,
}

/// Lo stato della voce dentro il nucleo.
pub(crate) struct VoiceState {
    pub recorder: Mutex<Option<Recorder>>,
    pub sample_recorder: Mutex<Option<Recorder>>,
    /// Si sta preparando Whisper mentre si parla: la trascrizione lo aspetta.
    pub warming: AtomicBool,
    pub events: tokio::sync::broadcast::Sender<VoiceEvent>,
    pub worker: Mutex<Option<Sender<SynthJob>>>,
    /// Cresce a ogni lettura nuova o fermata: le frasi vecchie si saltano.
    pub generation: Arc<AtomicU64>,
    /// L'audio da suonare, condiviso con l'altoparlante: fermare lo svuota subito.
    pub queue: Arc<Mutex<VecDeque<f32>>>,
    /// Condivisa con il thread che parla, che la toglie a lettura finita.
    pub session: Arc<Mutex<Option<Session>>>,
    pub downloads: Mutex<Vec<VoiceDownload>>,
    pub installing: tokio::sync::Mutex<()>,
    /// Il modello della dettatura caricato, e quando lo si è usato l'ultima
    /// volta (ADR 0035). Chi trascrive lo tiene bloccato.
    pub recognizer: Arc<Mutex<Option<(sherpa::Recognizer, Instant)>>>,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            recorder: Mutex::new(None),
            sample_recorder: Mutex::new(None),
            warming: AtomicBool::new(false),
            events: tokio::sync::broadcast::channel(64).0,
            worker: Mutex::new(None),
            generation: Arc::new(AtomicU64::new(0)),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            session: Arc::new(Mutex::new(None)),
            downloads: Mutex::new(Vec::new()),
            installing: tokio::sync::Mutex::new(()),
            recognizer: Arc::new(Mutex::new(None)),
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl VoiceState {
    /// Il thread che parla, avviato la prima volta che serve.
    pub fn worker(&self) -> crate::error::Result<Sender<SynthJob>> {
        let mut worker = lock(&self.worker);
        if let Some(sender) = worker.as_ref() {
            return Ok(sender.clone());
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let generation = self.generation.clone();
        let queue = self.queue.clone();
        let events = self.events.clone();
        let session = self.session.clone();
        std::thread::Builder::new()
            .name("voce".into())
            .spawn(move || synth_loop(receiver, generation, queue, events, session))
            .map_err(|e| crate::error::Error::msg(e.to_string()))?;
        *worker = Some(sender.clone());
        Ok(sender)
    }

    /// Ferma la lettura: le frasi in coda si saltano e l'audio si zittisce.
    pub fn stop(&self) -> bool {
        self.generation.fetch_add(1, Ordering::SeqCst);
        lock(&self.queue).clear();
        lock(&self.session).take().is_some()
    }
}

/// Il thread che parla: dice le frasi una alla volta e le mette in coda
/// all'altoparlante, che suona mentre si prepara la frase dopo.
fn synth_loop(
    jobs: Receiver<SynthJob>,
    generation: Arc<AtomicU64>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    events: tokio::sync::broadcast::Sender<VoiceEvent>,
    session: Arc<Mutex<Option<Session>>>,
) {
    windows_tts::init_thread();
    // Toglie la lettura `g`, se è ancora quella in corso.
    let forget = |g: u64| {
        let mut session = lock(&session);
        if session.as_ref().is_some_and(|s| s.generation == g) {
            *session = None;
        }
    };
    let mut windows: Option<windows_tts::Synth> = None;
    let mut library: Option<Arc<sherpa::Library>> = None;
    let mut piper: Option<sherpa::Voice> = None;
    let mut player: Option<(Player, Option<String>)> = None;
    // La lettura che aspetta la fine dell'audio, e da quando la coda è vuota.
    let mut ending: Option<(u64, Option<Instant>)> = None;
    // La lettura dell'ultima frase messa in coda.
    let mut last: Option<u64> = None;
    let current = |g: u64| generation.load(Ordering::SeqCst) == g;
    loop {
        let timeout = if player.is_some() {
            Duration::from_millis(50)
        } else {
            SYNTH_IDLE
        };
        match jobs.recv_timeout(timeout) {
            Ok(SynthJob::Say {
                generation: g,
                text,
                voice,
                rate,
                output,
            }) => {
                if !current(g) {
                    continue;
                }
                let said = say(&mut windows, &mut library, &mut piper, &voice, &text, rate);
                let result = said.and_then(|(samples, sample_rate)| {
                    if player.as_ref().is_none_or(|(_, o)| *o != output) {
                        player = None;
                        player = Some((Player::open(output.as_deref(), queue.clone())?, output));
                    }
                    let (open, _) = player.as_ref().expect("appena aperto");
                    open.play_if(&samples, sample_rate, || current(g));
                    last = Some(g);
                    Ok(())
                });
                if let Err(e) = result
                    && current(g)
                {
                    crate::log::error(format!("lettura ad alta voce: {e}"));
                    forget(g);
                    generation.fetch_add(1, Ordering::SeqCst);
                    lock(&queue).clear();
                    let _ = events.send(VoiceEvent::SpeakError {
                        message: e.to_string(),
                    });
                    let _ = events.send(VoiceEvent::Speaking { key: None });
                }
            }
            Ok(SynthJob::End { generation: g }) => {
                if current(g) {
                    ending = Some((g, None));
                }
            }
            Ok(SynthJob::Unload(done)) => {
                piper = None;
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => {
                if player.is_none() {
                    // Niente da leggere da un po': si libera la memoria.
                    piper = None;
                    windows = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Una lettura finita senza audio (niente da dire) non aspetta l'altoparlante.
        if player.is_none()
            && let Some((g, _)) = ending.take()
            && current(g)
        {
            forget(g);
            let _ = events.send(VoiceEvent::Speaking { key: None });
        }
        // Il volume dei prossimi 50 ms, per la bocca del companion.
        if let Some((open, _)) = player.as_ref() {
            let level = output_level(&queue, open.rate() as usize / 20);
            let _ = events.send(VoiceEvent::Output { level });
        }
        // L'altoparlante si chiude quando la coda è vuota da un momento e la
        // lettura è finita, o subito se la lettura è stata fermata.
        if player.is_some() {
            if ending.is_some_and(|(g, _)| !current(g)) {
                ending = None;
            }
            let empty = lock(&queue).is_empty();
            match ending {
                Some((g, since)) if empty => {
                    let since = since.unwrap_or_else(Instant::now);
                    ending = Some((g, Some(since)));
                    if since.elapsed() >= PLAYER_TAIL {
                        player = None;
                        ending = None;
                        forget(g);
                        let _ = events.send(VoiceEvent::Speaking { key: None });
                    }
                }
                Some((g, _)) => ending = Some((g, None)),
                None if empty && last.is_none_or(|g| !current(g)) => player = None,
                None => {}
            }
        }
    }
}

/// Il volume (radice della media dei quadrati) dei primi `count` campioni in coda.
fn output_level(queue: &Mutex<VecDeque<f32>>, count: usize) -> f32 {
    let queue = lock(queue);
    let taken = queue.len().min(count.max(1));
    if taken == 0 {
        return 0.0;
    }
    let sum: f32 = queue.iter().take(taken).map(|s| s * s).sum();
    (sum / taken as f32).sqrt().min(1.0)
}

pub(crate) fn say(
    windows: &mut Option<windows_tts::Synth>,
    library: &mut Option<Arc<sherpa::Library>>,
    piper: &mut Option<sherpa::Voice>,
    voice: &SynthVoice,
    text: &str,
    rate: f32,
) -> crate::error::Result<(Vec<f32>, u32)> {
    match voice {
        SynthVoice::Windows(id) => {
            if windows.is_none() {
                *windows = Some(windows_tts::Synth::new()?);
            }
            windows
                .as_mut()
                .expect("appena creato")
                .speak(id, text, rate)
        }
        SynthVoice::Sherpa {
            lib_dir,
            files,
            noise,
            speaker_id,
            reference_wav,
        } => {
            if library.is_none() {
                *library = Some(Arc::new(sherpa::Library::load(lib_dir)?));
            }
            if piper.as_ref().is_none_or(|p| p.files != **files) {
                *piper = None;
                let threads = std::thread::available_parallelism()
                    .map(|n| (n.get() / 2).clamp(1, 4))
                    .unwrap_or(2) as i32;
                *piper = Some(sherpa::Voice::load_model(
                    library.clone().expect("appena caricata"),
                    (**files).clone(),
                    threads,
                    *noise,
                )?);
            }
            let reference = if let Some(wav_path) = reference_wav {
                let bytes = std::fs::read(wav_path).map_err(|_| {
                    crate::error::Error::msg(
                        "Il campione audio della voce non è più presente sul disco.",
                    )
                })?;
                Some(windows_tts::parse_wav(&bytes)?)
            } else {
                None
            };
            let ref_slice = reference
                .as_ref()
                .map(|(samples, sr)| (samples.as_slice(), *sr));
            piper
                .as_ref()
                .expect("appena caricata")
                .speak_with(text, rate, *speaker_id, ref_slice)
        }
    }
}
