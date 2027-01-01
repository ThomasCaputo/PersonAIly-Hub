//! Trascrizione dei file audio: impostazioni, stato e coda dei lavori
//! (ADR 0031). I metodi di [`Core`](crate::Core) sono in `ops/transcription.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::DownloadState;
use crate::whisper::{InstalledWhisper, Segment, WhisperServer, WhisperVariant};

/// Quanto dura un pezzo di audio mandato al server, in secondi.
pub const CHUNK_SECS: u32 = 10 * 60;
/// `whisper-server` si chiude dopo questo tempo senza lavoro.
pub const IDLE: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Dove lavora Whisper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    /// Sulla GPU NVIDIA se c'è la variante CUDA e il modello entra in VRAM.
    #[default]
    Auto,
    /// Sempre sul processore: più lento, ma lascia libera la VRAM.
    Cpu,
}

/// Le scelte dell'utente, salvate nell'archivio (e quindi nei backup).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TranscriptionSettings {
    /// Il modello per i file della pagina Trascrizione. È anche quello delle
    /// impostazioni di prima dell'ADR 0034, che c'era uno solo modello.
    pub model: Option<String>,
    /// Il modello per gli audio allegati in chat; `None` = come per i file.
    pub chat_model: Option<String>,
    /// Il modello quando "Traduci in inglese" è acceso; `None` = il migliore
    /// tra quelli scaricati che sanno tradurre.
    pub translate_model: Option<String>,
    /// Codice della lingua (`it`, `en`…); `None` = riconosci da sola.
    pub language: Option<String>,
    /// Traduci in inglese invece di trascrivere.
    pub translate: bool,
    pub device: Device,
    /// Filtro VAD: le parti senza voce non vanno a Whisper (ADR 0034).
    pub vad: bool,
    /// La variante di whisper.cpp scelta; `None` finché non se ne installa una.
    pub variant: Option<WhisperVariant>,
    /// Modelli aggiunti scegliendo un file fuori dalla cartella dell'app.
    pub extra_models: Vec<String>,
    /// Motore scelto a mano per alcuni modelli aggiunti (percorso → Whisper/Parakeet).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub extra_engines: std::collections::BTreeMap<String, crate::whisper::ModelEngine>,
}

impl Default for TranscriptionSettings {
    fn default() -> Self {
        Self {
            model: None,
            chat_model: None,
            translate_model: None,
            language: None,
            translate: false,
            device: Device::Auto,
            vad: true,
            variant: None,
            extra_models: Vec::new(),
            extra_engines: std::collections::BTreeMap::new(),
        }
    }
}

/// Una variante che l'app sa installare.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperVariantInfo {
    pub variant: WhisperVariant,
    pub download_bytes: u64,
}

/// Un modello di Whisper, scaricato o da scaricare.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperModelInfo {
    pub name: String,
    /// Identificatore nel catalogo, se è uno dei modelli proposti.
    pub catalog_id: Option<String>,
    /// Il file, se c'è sul disco.
    pub path: Option<String>,
    pub size_bytes: u64,
    pub engine: crate::whisper::ModelEngine,
    /// Sa tradurre in inglese.
    pub translates: bool,
    /// Sta nella cartella dell'app: "Elimina" cancella il file.
    pub owned: bool,
    /// Memoria che occupa mentre lavora (stima).
    pub memory_bytes: u64,
}

/// Il server acceso, se c'è.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub model_name: String,
    pub gpu: bool,
}

/// Tutto ciò che mostra la pagina Trascrizione.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionStatus {
    pub build: &'static str,
    pub recommended: WhisperVariant,
    pub variants: Vec<WhisperVariantInfo>,
    pub engines: Vec<InstalledWhisper>,
    /// La versione che si userà alla prossima trascrizione.
    pub active: Option<String>,
    pub settings: TranscriptionSettings,
    pub models: Vec<WhisperModelInfo>,
    /// C'è una GPU NVIDIA.
    pub has_nvidia: bool,
    /// Il modello del filtro VAD è scaricato.
    pub vad_ready: bool,
    /// Il modello del catalogo proposto per questo PC.
    pub recommended_model: &'static str,
}

/// Come va un lavoro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobPhase {
    /// Aspetta che finisca il lavoro prima.
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// Un lavoro come lo vede l'interfaccia: il testo si chiede a parte.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: u64,
    pub path: String,
    pub file_name: String,
    pub phase: JobPhase,
    /// Secondi di audio già trascritti.
    pub done_secs: f64,
    /// Durata del file, se il formato la dichiara.
    pub total_secs: Option<f64>,
    /// Pezzi finiti e pezzi previsti (stima dalla durata).
    pub chunk: u32,
    pub chunks: Option<u32>,
    /// Sulla GPU (`false` = sul processore).
    pub gpu: Option<bool>,
    pub language: Option<String>,
    /// Il modello con cui lavora (il nome da mostrare).
    pub model_name: Option<String>,
    pub chars: usize,
    pub error: Option<String>,
    /// Il modello non entrava nella VRAM: si può riprovare sul processore.
    pub retry_on_cpu: bool,
    /// Il lavoro è partito da un allegato in chat.
    pub attachment: bool,
}

/// Un lavoro, con il suo risultato.
pub(crate) struct Job {
    pub info: JobInfo,
    pub force_cpu: bool,
    pub segments: Vec<Segment>,
    pub cancel: Arc<Cancel>,
    pub started: Option<Instant>,
}

/// Il segnale per fermare un lavoro: tra un pezzo e l'altro si guarda il
/// flag, durante un pezzo si aspetta la notifica.
#[derive(Default)]
pub(crate) struct Cancel {
    flag: AtomicBool,
    notify: Notify,
}

impl Cancel {
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        let notified = self.notify.notified();
        tokio::pin!(notified);
        // Registra il waiter *prima* di leggere il flag: così nessun `cancel()`
        // concorrente può andare perso, e più waiter si svegliano tutti insieme.
        notified.as_mut().enable();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

/// L'installazione di whisper.cpp, in corso o appena finita. Sta nel nucleo,
/// non nella pagina: lasciando la pagina e tornandoci si vedono ancora
/// l'avanzamento e l'esito (il download CUDA dura anche dieci minuti).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperInstall {
    pub variant: WhisperVariant,
    /// L'ultimo avanzamento; `None` finché il download non parte.
    pub progress: Option<crate::local::install::Progress>,
    pub running: bool,
    /// Perché non è riuscita, a installazione finita.
    pub error: Option<String>,
}

/// Ciò che si sta facendo adesso, letto spesso dall'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionActivity {
    pub jobs: Vec<JobInfo>,
    pub downloads: Vec<DownloadState>,
    pub server: Option<ServerInfo>,
    /// Un'installazione di whisper.cpp è in corso.
    pub installing: bool,
    /// L'ultima installazione, finché non la si toglie.
    pub install: Option<WhisperInstall>,
}

/// Lo stato della trascrizione dentro il nucleo.
pub(crate) struct TranscriptionState {
    pub server: tokio::sync::Mutex<Option<WhisperServer>>,
    /// Una sola trascrizione alla volta: il server è uno, e ogni lavoro
    /// tiene in memoria un pezzo di audio.
    pub queue: tokio::sync::Mutex<()>,
    pub last_use: std::sync::Mutex<Instant>,
    pub installing: tokio::sync::Mutex<()>,
    pub install: std::sync::Mutex<Option<WhisperInstall>>,
    /// Condiviso con il thread che legge l'audio.
    pub jobs: Arc<std::sync::Mutex<Vec<Job>>>,
    pub next_id: AtomicU64,
    pub downloads: std::sync::Mutex<Vec<DownloadState>>,
    pub download_cancel: std::sync::Mutex<std::collections::HashMap<String, Arc<Notify>>>,
    /// C'è una GPU NVIDIA: si misura una volta (avvia `nvidia-smi`).
    pub has_nvidia: std::sync::OnceLock<bool>,
}

impl Default for TranscriptionState {
    fn default() -> Self {
        Self {
            server: tokio::sync::Mutex::new(None),
            queue: tokio::sync::Mutex::new(()),
            last_use: std::sync::Mutex::new(Instant::now()),
            installing: tokio::sync::Mutex::new(()),
            install: std::sync::Mutex::new(None),
            jobs: Arc::new(std::sync::Mutex::new(Vec::new())),
            next_id: AtomicU64::new(1),
            downloads: std::sync::Mutex::new(Vec::new()),
            download_cancel: std::sync::Mutex::new(std::collections::HashMap::new()),
            has_nvidia: std::sync::OnceLock::new(),
        }
    }
}

/// Un codice di lingua accettabile: da 2 a 3 lettere minuscole (`it`, `haw`).
pub fn valid_language(code: &str) -> bool {
    (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase())
}
