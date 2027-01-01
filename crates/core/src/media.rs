//! Immagini e video (ADR 0040): impostazioni, stato, coda dei lavori e
//! galleria. I metodi di [`Core`](crate::Core) sono in `ops/media.rs`, il
//! motore in `diffusion.rs`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;

use crate::DownloadState;
use crate::diffusion::{Device, InstalledSd, MemoryNeed, SdServer, SdVariant};
use crate::error::{Error, Result};
use crate::store::Store;
use crate::transcription::{Cancel, JobPhase};

/// Le scelte dell'utente, salvate nell'archivio (e quindi nei backup).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaSettings {
    /// La variante di stable-diffusion.cpp scelta; `None` finché non se ne
    /// installa una.
    pub variant: Option<SdVariant>,
    /// Il dispositivo su cui lavorare (`CUDA0`…); `None` = lo sceglie il motore.
    pub device: Option<String>,
    /// Il modello del catalogo per "Crea"; `None` = il primo scaricato.
    pub model: Option<String>,
    /// Dove salvare i risultati; `None` = `media/` nella cartella dati.
    pub output_dir: Option<String>,
    /// Descrizione e impostazioni nei metadati dei PNG.
    pub png_metadata: bool,
    /// Secondi per passo e per megapixel, misurati sul PC per ogni modello
    /// dopo il primo lavoro: le stime dei tempi vengono da qui.
    pub timings: HashMap<String, f64>,
    /// Il modello per modificare a parole; `None` = il primo scaricato.
    pub edit_model: Option<String>,
    /// Il modello per rifare una zona e allargare la tela.
    pub inpaint_model: Option<String>,
    /// Il modello per ingrandire.
    pub upscale_model: Option<String>,
    /// Il modello locale per creare video (Wan 2.2); `None` = il primo scaricato.
    pub video_model: Option<String>,
    /// Il modello locale per modificare video (Wan 2.1 VACE); `None` = il primo scaricato.
    pub video_edit_model: Option<String>,
    /// I modelli aggiunti dall'utente (li scrive solo il nucleo).
    pub user_models: Vec<UserModel>,
    /// I LoRA aggiunti dall'utente (li scrive solo il nucleo).
    pub loras: Vec<UserLora>,
    /// L'ultimo provider cloud scelto dall'utente (resta una scelta esplicita
    /// dell'utente: la pagina si apre sempre in locale).
    pub cloud_provider_id: Option<String>,
    /// L'ultimo modello cloud scelto dall'utente.
    pub cloud_model: Option<String>,
    /// L'ultimo provider cloud scelto per i video.
    pub cloud_video_provider_id: Option<String>,
    /// L'ultimo modello cloud scelto per i video.
    pub cloud_video_model: Option<String>,
    /// Provider cloud scelto nelle Impostazioni per gli strumenti in chat,
    /// agenti e companion (`create_image` / `edit_image`); `None` = locale (GE-3).
    pub tool_provider_id: Option<String>,
    /// Modello cloud per gli strumenti, quando `tool_provider_id` è impostato.
    pub tool_cloud_model: Option<String>,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self {
            variant: None,
            device: None,
            model: None,
            output_dir: None,
            png_metadata: true,
            timings: HashMap::new(),
            edit_model: None,
            inpaint_model: None,
            upscale_model: None,
            video_model: None,
            video_edit_model: None,
            user_models: Vec::new(),
            loras: Vec::new(),
            cloud_provider_id: None,
            cloud_model: None,
            cloud_video_provider_id: None,
            cloud_video_model: None,
            tool_provider_id: None,
            tool_cloud_model: None,
        }
    }
}

/// Un modello locale di immagini pronto per l'API locale (`GET /api/media/models`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApiMediaModel {
    pub id: String,
    pub name: String,
    pub uses: Vec<crate::diffusion::ModelUse>,
    pub base_side: u32,
}

/// Che tipo di modello ha aggiunto l'utente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UserModelKind {
    /// Un file unico di Stable Diffusion 1.x (`.safetensors`, `.ckpt`, `.gguf`).
    Sd1,
    /// Un file unico di SDXL o di un suo derivato.
    Sdxl,
    /// Il solo modello di diffusione di una famiglia del catalogo (un
    /// derivato di Z-Image, FLUX…): encoder e VAE vengono dal modello del
    /// catalogo scelto come base.
    Variant,
}

/// Un file secondario (es. VAE, text encoder, high-noise) caricato dall'utente
/// per sostituire uno slot del modello base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserModelSlot {
    pub file: String,
    pub size: u64,
}

/// Un modello aggiunto dall'utente scegliendo un suo file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserModel {
    /// `user-<numero>`.
    pub id: String,
    pub name: String,
    pub kind: UserModelKind,
    /// Il nome del file nella sua cartella di `models/diffusion`.
    pub file: String,
    pub size: u64,
    /// Per `Variant`: il modello del catalogo da cui prende gli altri file.
    #[serde(default)]
    pub base: Option<String>,
    /// File secondari personalizzati (slot → file e dimensione) al posto di
    /// quelli del modello base (es. `vae`, `t5xxl`, `high_noise_diffusion_model`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub extra_files: std::collections::BTreeMap<String, UserModelSlot>,
}

/// Un LoRA aggiunto dall'utente, in `models/diffusion/loras`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserLora {
    /// `lora-<numero>`.
    pub id: String,
    pub name: String,
    pub file: String,
    pub size: u64,
}

/// Che cosa fa un lavoro (ADR 0040).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditMode {
    /// Immagini → Crea.
    #[default]
    Create,
    /// Modifica a parole, con un modello di modifica.
    Instruct,
    /// Rifà la zona dipinta.
    Inpaint,
    /// Allarga la tela.
    Outpaint,
    /// Ingrandisce ×2 o ×4.
    Upscale,
    /// Video → Crea (locale con Wan 2.2, oppure cloud con OpenAI / Google Veo).
    CreateVideo,
    /// Video → Modifica → Ingrandisci fotogramma per fotogramma con Real-ESRGAN.
    UpscaleVideo,
    /// Video → Modifica → Cambia stile o contenuto a parole (Wan VACE in locale o cloud).
    EditVideo,
    /// Video → Modifica → Continua partendo dall'ultimo fotogramma (locale o cloud).
    ExtendVideo,
}

impl EditMode {
    pub fn is_video(self) -> bool {
        matches!(
            self,
            Self::CreateVideo | Self::UpscaleVideo | Self::EditVideo | Self::ExtendVideo
        )
    }

    pub fn is_video_edit(self) -> bool {
        matches!(
            self,
            Self::UpscaleVideo | Self::EditVideo | Self::ExtendVideo
        )
    }
}

/// Di quanti pixel allargare la tela, per lato.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Expand {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Expand {
    pub fn is_empty(&self) -> bool {
        self.left == 0 && self.top == 0 && self.right == 0 && self.bottom == 0
    }
}

/// Un LoRA da usare in un lavoro, con il suo peso.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoraChoice {
    pub id: String,
    pub weight: f32,
}

/// Una variante che l'app sa installare.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SdVariantInfo {
    pub variant: SdVariant,
    pub download_bytes: u64,
}

/// Dove entra un modello, con la memoria di questo PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// Tutto sulla GPU: il modo più veloce.
    Gpu,
    /// Con i pesi in RAM, portati sulla GPU un pezzo alla volta: più lento.
    Offload,
    /// Non entra né così né con l'offload: si può provare lo stesso.
    TooBig,
    /// Si lavora sul processore (variante CPU o dispositivo CPU scelto).
    Cpu,
    /// La memoria della GPU non si legge (schede non NVIDIA): si prova.
    Unmeasured,
}

/// Un file di un modello del catalogo.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentInfo {
    /// Nome dello slot (`diffusion_model`, `vae`, `t5xxl`, …).
    pub slot: String,
    pub file: String,
    pub repo: String,
    pub size_bytes: u64,
    pub ready: bool,
    /// Lo usano anche altri modelli scaricati: non si cancella con questo.
    pub shared: bool,
}

/// Un modello del catalogo, scaricato o no.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaModelInfo {
    pub id: String,
    pub name: String,
    pub quant: String,
    pub display_name: String,
    pub files: Vec<ComponentInfo>,
    /// Tutti i file ci sono.
    pub ready: bool,
    pub download_bytes: u64,
    /// Ciò che resta da scaricare (i file in comune già scaricati non contano).
    pub missing_bytes: u64,
    pub license: String,
    pub license_url: String,
    pub commercial: bool,
    pub steps: u32,
    pub cfg: f32,
    pub negative: bool,
    pub base_side: u32,
    pub max_megapixels: f32,
    pub size_multiple: u32,
    pub fast: bool,
    /// La memoria per un'immagine quadrata al lato di base.
    pub memory: MemoryNeed,
    /// La VRAM che userà a quella misura: con il VAE intero se c'entra, se no a
    /// riquadri.
    pub vram_bytes: u64,
    pub fit: Fit,
    /// Secondi per passo e per megapixel misurati su questo PC.
    pub secs_per_step_mp: Option<f64>,
    /// A che cosa serve.
    pub uses: Vec<crate::diffusion::ModelUse>,
    /// Aggiunto dall'utente (non si scarica: si toglie e basta).
    pub user: bool,
    /// Riceve l'immagine da modificare come riferimento.
    pub reference: bool,
    /// Il valore suo di "quanto cambiare la zona", se ne ha uno.
    pub mask_strength: Option<f32>,
    /// Parametri video (solo per i modelli di creazione video).
    pub video: Option<crate::diffusion::VideoDefaults>,
}

/// La memoria del PC, per le stime.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMemory {
    pub ram_total_bytes: u64,
    pub gpu_name: Option<String>,
    pub vram_total_bytes: Option<u64>,
}

/// Quale famiglia di API cloud usa un provider per le immagini (ADR 0040).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudMediaService {
    OpenAi,
    Google,
}

impl CloudMediaService {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Google => "Google Gemini",
        }
    }
}

/// Un modello di immagini offerto da un servizio cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMediaModel {
    pub id: String,
    pub name: String,
}

/// Un provider già configurato che sa creare o modificare immagini nel cloud.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMediaProvider {
    pub id: String,
    pub name: String,
    pub service: CloudMediaService,
    pub has_key: bool,
    pub models: Vec<CloudMediaModel>,
    /// `true` se l'elenco dei modelli di immagini è stato scaricato dal servizio.
    pub fetched: bool,
    /// I modelli video disponibili (Sora / Veo).
    pub video_models: Vec<CloudMediaModel>,
    /// `true` se l'elenco dei modelli video è stato scaricato dal servizio.
    pub video_fetched: bool,
}

/// Tutto ciò che mostra la pagina Immagini e video.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaStatus {
    pub build: &'static str,
    pub recommended_variant: SdVariant,
    pub variants: Vec<SdVariantInfo>,
    pub engines: Vec<InstalledSd>,
    /// La versione che userà il prossimo lavoro.
    pub active: Option<String>,
    pub settings: MediaSettings,
    pub models: Vec<MediaModelInfo>,
    /// I provider cloud configurati che supportano le immagini (OpenAI, Google).
    pub cloud_providers: Vec<CloudMediaProvider>,
    /// Il modello proposto per questo PC.
    pub recommended_model: Option<String>,
    /// Quello proposto per ogni uso (`editImage`, `inpaint`, `upscale`).
    pub recommended_by_use: HashMap<String, String>,
    pub memory: MediaMemory,
    /// La cartella in cui vanno i risultati.
    pub output_dir: String,
    pub has_nvidia: bool,
}

/// Come trovare la memoria se il modello non entra nella VRAM libera.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MemoryMode {
    /// Si controlla; se non entra, la pagina chiede che cosa fare.
    #[default]
    Auto,
    /// Si scaricano i modelli di chat finché il lavoro dura (poi tornano).
    FreeGpu,
    /// I pesi stanno in RAM e vanno sulla GPU un pezzo alla volta.
    Offload,
}

/// Che cosa creare.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageRequest {
    /// Un modello del catalogo; vuoto = quello scelto nelle impostazioni.
    pub model: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    /// Quante immagini.
    pub count: u32,
    /// `None` = casuale.
    pub seed: Option<i64>,
    /// `None` = quelli consigliati dal modello.
    pub steps: Option<u32>,
    pub cfg: Option<f32>,
    /// Il file dell'immagine di partenza, se c'è.
    pub init_image: Option<String>,
    /// Quanto può cambiare l'immagine di partenza (0 = niente, 1 = tutto).
    pub strength: Option<f32>,
    pub memory: MemoryMode,
    /// Che cosa fare: creare, o uno dei modi di "Modifica".
    pub mode: EditMode,
    /// L'immagine da modificare (PNG o JPEG), per i modi di "Modifica".
    pub source_image: Option<String>,
    /// La maschera dipinta nella pagina (PNG in base64): il nucleo la salva
    /// in un file e la toglie dalla richiesta, che resta leggera.
    #[serde(skip_serializing)]
    pub mask_png: Option<String>,
    /// Il file della maschera, in `media-masks/` (lo scrive il nucleo).
    pub mask_file: Option<String>,
    /// Di quanto allargare la tela.
    pub expand: Expand,
    /// Di quanto ingrandire: 2 o 4.
    pub scale: u32,
    pub loras: Vec<LoraChoice>,
    /// `None` = modello locale; `Some(id)` = provider cloud configurato.
    pub provider_id: Option<String>,
    /// Qualità per i servizi cloud (`auto`, `low`, `medium`, `high`, o `1K`/`2K`/`4K`).
    pub cloud_quality: Option<String>,
    /// Formato/proporzione per i servizi cloud (`auto`, `1024x1024`, `16:9`…).
    pub cloud_format: Option<String>,
    /// Ultimo fotogramma facoltativo per i video (interpolazione tra due immagini).
    pub end_image: Option<String>,
    /// Durata richiesta per i video, in secondi.
    pub duration_secs: Option<u32>,
    /// Fotogrammi al secondo per i video locali.
    pub fps: Option<u32>,
    /// Fotogrammi totali per i video locali (forma `4n + 1` per Wan).
    pub video_frames: Option<u32>,
    /// Video sorgente (file MP4/MOV/AVI o cartella di PNG) per Video → Modifica.
    pub source_video: Option<String>,
    /// Identificatore lato servizio di un video cloud (es. `vid_...` di OpenAI Sora),
    /// utile per il remix diretto.
    pub cloud_video_id: Option<String>,
}

impl ImageRequest {
    pub fn is_cloud(&self) -> bool {
        self.provider_id.as_deref().is_some_and(|id| !id.is_empty())
    }
}

/// Perché il lavoro aspetta una scelta sulla memoria.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryChoice {
    pub need_bytes: u64,
    pub free_bytes: u64,
    /// Ci sono modelli di chat da scaricare per liberare la GPU.
    pub can_free_gpu: bool,
    /// Con l'offload: quanta VRAM e RAM servono.
    pub offload_gpu_bytes: u64,
    pub offload_ram_bytes: u64,
    pub ram_available_bytes: u64,
}

/// Un lavoro come lo vede l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaJobInfo {
    pub id: u64,
    pub phase: JobPhase,
    pub request: ImageRequest,
    pub model_name: String,
    /// `"local"`, oppure il nome del provider cloud.
    pub origin: String,
    /// La fase del motore (`loading`, `conditioning`, `sampling`, `vae_decode`…).
    pub stage: String,
    /// L'immagine a cui sta lavorando (da 1) e il passo.
    pub image: u32,
    pub step: u32,
    pub steps: u32,
    pub elapsed_secs: f64,
    /// Quanto dovrebbe durare, dalle misure dei lavori precedenti.
    pub estimate_secs: Option<f64>,
    pub error: Option<String>,
    /// Il modello non entra nella VRAM libera: la pagina chiede che fare.
    pub memory_choice: Option<MemoryChoice>,
    /// Le immagini fatte, come voci della galleria.
    pub results: Vec<i64>,
    /// Cresce a ogni anteprima nuova.
    pub preview_rev: u64,
    /// Ha lavorato con i pesi in RAM.
    pub offload: bool,
    /// Ha scaricato i modelli di chat per liberare la GPU.
    pub freed_gpu: bool,
    /// Avviso non bloccante al termine (es. video salvato come sequenza di PNG).
    pub notice: Option<String>,
    /// Avanzamento in percentuale (0–100) riportato da un servizio cloud video.
    pub progress_percent: Option<u32>,
}

/// Un lavoro, con l'anteprima (che non va nell'elenco: pesa).
pub(crate) struct MediaJob {
    pub info: MediaJobInfo,
    pub cancel: Arc<Cancel>,
    pub preview: Option<Vec<u8>>,
    pub started: Option<Instant>,
}

/// L'installazione di stable-diffusion.cpp in corso o appena finita.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SdInstall {
    pub variant: SdVariant,
    /// La build che si installa.
    pub build: String,
    pub progress: Option<crate::local::install::Progress>,
    pub running: bool,
    pub error: Option<String>,
}

/// Una release più recente di stable-diffusion.cpp.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SdUpdate {
    pub variant: SdVariant,
    /// La build installata più recente di quella variante.
    pub current: Option<String>,
    pub latest: String,
    pub published_at: Option<String>,
    pub available: bool,
    pub download_bytes: u64,
}

/// Il server acceso.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaServerInfo {
    pub model_name: Option<String>,
    pub offload: bool,
}

/// Ciò che si sta facendo adesso, letto spesso dall'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaActivity {
    pub jobs: Vec<MediaJobInfo>,
    pub downloads: Vec<DownloadState>,
    pub installing: bool,
    pub install: Option<SdInstall>,
    pub server: Option<MediaServerInfo>,
}

/// Una voce della galleria.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: i64,
    /// `image` oppure `video`.
    pub kind: String,
    pub path: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub model_id: String,
    pub model_name: String,
    /// `local`, o il servizio cloud.
    pub origin: String,
    pub seed: Option<i64>,
    pub width: u32,
    pub height: u32,
    /// La richiesta, con il seme di questa immagine: serve a "Rifai".
    pub request: Value,
    pub created_at: String,
    /// Il file c'è ancora.
    pub exists: bool,
}

/// Una voce nuova della galleria.
pub(crate) struct NewMediaItem<'a> {
    pub kind: &'a str,
    pub path: &'a str,
    pub prompt: &'a str,
    pub negative_prompt: &'a str,
    pub model_id: &'a str,
    pub model_name: &'a str,
    pub origin: &'a str,
    pub seed: Option<i64>,
    pub width: u32,
    pub height: u32,
    pub request: &'a Value,
}

/// Una release letta da GitHub: quando, tag, data e archivi.
pub(crate) type CachedRelease = (
    Instant,
    String,
    Option<String>,
    Vec<crate::local::update::ReleaseFile>,
);

/// Lo stato delle immagini e dei video dentro il nucleo.
pub(crate) struct MediaState {
    pub server: tokio::sync::Mutex<Option<SdServer>>,
    /// Il modello con cui il server ha lavorato l'ultima volta.
    pub server_model: std::sync::Mutex<Option<String>>,
    /// Un lavoro alla volta: due lavori di diffusione sulla stessa GPU si
    /// rallentano a vicenda.
    pub queue: tokio::sync::Mutex<()>,
    pub last_use: std::sync::Mutex<Instant>,
    pub installing: tokio::sync::Mutex<()>,
    pub install: std::sync::Mutex<Option<SdInstall>>,
    pub jobs: std::sync::Mutex<Vec<MediaJob>>,
    pub next_id: AtomicU64,
    pub downloads: std::sync::Mutex<Vec<DownloadState>>,
    pub download_cancel: std::sync::Mutex<HashMap<String, Arc<Notify>>>,
    /// I dispositivi visti dall'ultima versione usata, per cartella.
    pub devices: std::sync::Mutex<HashMap<String, Vec<Device>>>,
    /// L'ultima release letta da GitHub e quando.
    pub release: std::sync::Mutex<Option<CachedRelease>>,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            server: tokio::sync::Mutex::new(None),
            server_model: std::sync::Mutex::new(None),
            queue: tokio::sync::Mutex::new(()),
            last_use: std::sync::Mutex::new(Instant::now()),
            installing: tokio::sync::Mutex::new(()),
            install: std::sync::Mutex::new(None),
            jobs: std::sync::Mutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            downloads: std::sync::Mutex::new(Vec::new()),
            download_cancel: std::sync::Mutex::new(HashMap::new()),
            devices: std::sync::Mutex::new(HashMap::new()),
            release: std::sync::Mutex::new(None),
        }
    }
}

/// Il testo "parameters" dei PNG, come lo scrivono gli altri programmi
/// (AUTOMATIC1111, ComfyUI lo legge): descrizione, cosa evitare e impostazioni.
/// Niente percorsi del PC.
#[allow(clippy::too_many_arguments)]
pub fn png_parameters(
    prompt: &str,
    negative: &str,
    steps: u32,
    cfg: f32,
    seed: i64,
    width: u32,
    height: u32,
    model: &str,
) -> String {
    let mut text = prompt.trim().to_string();
    if !negative.trim().is_empty() {
        text.push_str("\nNegative prompt: ");
        text.push_str(negative.trim());
    }
    text.push_str(&format!(
        "\nSteps: {steps}, CFG scale: {cfg}, Seed: {seed}, Size: {width}x{height}, Model: {model}, Version: PersonAIly Hub {}",
        crate::version()
    ));
    text
}

/// Il testo "parameters" nei PNG creati con un servizio cloud (niente passi,
/// seme o percorsi del PC).
pub fn png_cloud_parameters(
    prompt: &str,
    width: u32,
    height: u32,
    model: &str,
    origin: &str,
) -> String {
    format!(
        "{}\nSize: {width}x{height}, Model: {model}, Origin: {origin}, Version: PersonAIly Hub {}",
        prompt.trim(),
        crate::version()
    )
}

const MEDIA_COLUMNS: &str = "id, kind, path, prompt, negative_prompt, model_id, model_name, \
     origin, seed, width, height, request, created_at";

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaItem> {
    let path: String = row.get(2)?;
    let request: String = row.get(11)?;
    Ok(MediaItem {
        id: row.get(0)?,
        kind: row.get(1)?,
        exists: std::path::Path::new(&path).exists(),
        path,
        prompt: row.get(3)?,
        negative_prompt: row.get(4)?,
        model_id: row.get(5)?,
        model_name: row.get(6)?,
        origin: row.get(7)?,
        seed: row.get(8)?,
        width: row.get(9)?,
        height: row.get(10)?,
        request: serde_json::from_str(&request).unwrap_or(Value::Null),
        created_at: row.get(12)?,
    })
}

impl Store {
    pub(crate) fn add_media_item(&self, item: &NewMediaItem<'_>) -> Result<i64> {
        self.conn().execute(
            "INSERT INTO media (kind, path, prompt, negative_prompt, model_id, model_name, \
             origin, seed, width, height, request) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                item.kind,
                item.path,
                item.prompt,
                item.negative_prompt,
                item.model_id,
                item.model_name,
                item.origin,
                item.seed,
                item.width,
                item.height,
                item.request.to_string(),
            ],
        )?;
        Ok(self.conn().last_insert_rowid())
    }

    /// La galleria, dalla più recente.
    pub fn media_items(&self, limit: usize) -> Result<Vec<MediaItem>> {
        let mut statement = self.conn().prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media ORDER BY id DESC LIMIT ?1"
        ))?;
        let items = statement
            .query_map([limit as i64], row_to_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    pub fn media_item(&self, id: i64) -> Result<MediaItem> {
        self.conn()
            .query_row(
                &format!("SELECT {MEDIA_COLUMNS} FROM media WHERE id = ?1"),
                [id],
                row_to_item,
            )
            .optional()?
            .ok_or_else(|| Error::msg("Questa voce della galleria non c'è più."))
    }

    /// Qualche voce della galleria usa ancora questo file (una maschera)?
    pub(crate) fn media_request_mentions(&self, file_name: &str) -> Result<bool> {
        // `instr` e non `LIKE`: il nome può contenere `_` e `%`.
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM media WHERE instr(request, ?1) > 0",
            [file_name],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub(crate) fn delete_media_item(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM media WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parametri_nei_png_senza_percorsi() {
        let text = png_parameters("un pino", "", 9, 1.0, 42, 1024, 768, "Z-Image Turbo Q4_K");
        assert!(text.starts_with("un pino\nSteps: 9, CFG scale: 1, Seed: 42, Size: 1024x768"));
        assert!(!text.contains("Negative prompt"));
        let text = png_parameters("a", " sfocato ", 20, 4.5, 1, 8, 8, "m");
        assert!(text.contains("\nNegative prompt: sfocato\n"));
        assert!(text.contains("CFG scale: 4.5"));
    }

    #[test]
    fn impostazioni_di_base() {
        let settings: MediaSettings = serde_json::from_str("{}").unwrap();
        assert!(settings.png_metadata);
        assert!(settings.model.is_none() && settings.variant.is_none());
        let request: ImageRequest = serde_json::from_str(r#"{"prompt":"x"}"#).unwrap();
        assert_eq!(request.memory, MemoryMode::Auto);
        assert_eq!(request.count, 0);
    }

    #[test]
    fn galleria_nell_archivio() {
        let dir = std::env::temp_dir().join(format!("media-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("data.sqlite")).unwrap();
        let request = serde_json::json!({"prompt": "un pino", "seed": 7});
        let id = store
            .add_media_item(&NewMediaItem {
                kind: "image",
                path: "C:\\nessuno\\a.png",
                prompt: "un pino",
                negative_prompt: "",
                model_id: "z-image-turbo-q4_k",
                model_name: "Z-Image Turbo Q4_K",
                origin: "local",
                seed: Some(7),
                width: 1024,
                height: 1024,
                request: &request,
            })
            .unwrap();
        let items = store.media_items(10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, id);
        assert_eq!(items[0].request["seed"], 7);
        assert!(!items[0].exists);
        store.delete_media_item(id).unwrap();
        assert!(store.media_item(id).is_err());
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
