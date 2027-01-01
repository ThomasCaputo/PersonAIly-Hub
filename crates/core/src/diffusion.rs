//! stable-diffusion.cpp, il motore delle immagini e dei video (ADR 0040).
//!
//! Si installa come llama.cpp e whisper.cpp: una build fissata qui, archivi
//! con dimensione e impronta scritte nel codice, una cartella per variante in
//! `bin/stable-diffusion.cpp`. Le build più recenti si installano accanto con
//! l'impronta data da GitHub, come per llama.cpp (ADR 0038).
//!
//! `sd-server` parte solo quando serve, su una porta libera di 127.0.0.1, con
//! una chiave casuale letta da un file (così non compare tra gli argomenti
//! del processo), e si chiude dopo qualche minuto senza lavoro. I lavori
//! passano dalla sua API nativa asincrona (`/sdcpp/v1`): avanzamento passo per
//! passo, anteprima e interruzione.
//!
//! I modelli sono fatti di più file (modello di diffusione, encoder del testo,
//! VAE): stanno in `models/diffusion/<categoria>/`, le cartelle che
//! `sd-server` sa leggere, e i file in comune si scaricano una volta sola.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::{Child, Command};

use crate::error::{Error, Result};
use crate::local::install::EngineFile;

/// La build di stable-diffusion.cpp che l'app installa (release del 03-12-2026).
pub const SD_CPP_BUILD: &str = "master-1185-deb32ba";
const RELEASE_URL: &str = "https://github.com/leejet/stable-diffusion.cpp/releases/download";
pub(crate) const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/leejet/stable-diffusion.cpp/releases/latest";
/// Tempo massimo perché `sd-server` risponda dopo l'avvio (non carica
/// niente: i modelli si caricano con il primo lavoro).
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// Dopo "interrompi", quanto si aspetta che il motore si fermi davvero;
/// oltre, si chiude il processo.
const CANCEL_GRACE: Duration = Duration::from_secs(30);
/// `sd-server` si chiude dopo questo tempo senza lavoro, come `whisper-server`.
pub const IDLE: Duration = Duration::from_secs(5 * 60);

#[cfg(windows)]
const SERVER_EXE: &str = "sd-server.exe";
#[cfg(not(windows))]
const SERVER_EXE: &str = "sd-server";
#[cfg(windows)]
const CLI_EXE: &str = "sd-cli.exe";
#[cfg(not(windows))]
const CLI_EXE: &str = "sd-cli";

/// Versione di stable-diffusion.cpp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SdVariant {
    /// GPU NVIDIA.
    Cuda,
    /// GPU AMD e Intel (va anche sulle NVIDIA, più lenta di CUDA).
    Vulkan,
    /// Solo processore: molto più lenta, ma funziona ovunque.
    Cpu,
}

impl SdVariant {
    pub const ALL: [SdVariant; 3] = [SdVariant::Cuda, SdVariant::Vulkan, SdVariant::Cpu];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Vulkan => "vulkan",
            Self::Cpu => "cpu",
        }
    }

    pub fn from_dir_name(name: &str) -> Option<Self> {
        let (_, id) = name.rsplit_once('-')?;
        Self::ALL.into_iter().find(|v| v.id() == id)
    }

    /// Gli archivi della variante per la piattaforma corrente (Windows x64 o
    /// Linux x64), con le impronte pubblicate da GitHub nella release.
    pub fn files(self) -> &'static [EngineFile] {
        #[cfg(target_os = "linux")]
        {
            match self {
                // stable-diffusion.cpp pubblica su Linux Vulkan (copre anche
                // le GPU NVIDIA) e solo processore, non CUDA.
                Self::Cuda => &[],
                Self::Vulkan => &[EngineFile {
                    name: "sd-master-deb32ba-bin-Linux-Ubuntu-26.04-x86_64-vulkan.zip",
                    size: 50_805_398,
                    sha256: "d58c5b208f5308114caa05dcc2b81379597e059353768d97b74498f3b753d433",
                }],
                Self::Cpu => &[EngineFile {
                    name: "sd-master-deb32ba-bin-Linux-Ubuntu-26.04-x86_64.zip",
                    size: 37_591_861,
                    sha256: "b009a684eb12439b2d1d54064fa777cad47253b45594b05e09fd2d2dc5fd9a70",
                }],
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            match self {
                Self::Cuda => &[
                    EngineFile {
                        name: "sd-master-deb32ba-bin-win-cuda12-x64.zip",
                        size: 429_598_486,
                        sha256: "8ab983f1b15c181a8a9be4386f8bdd68c47f16bcfb6dc85525ab73f35f7696e9",
                    },
                    // Le librerie CUDA 12 di NVIDIA.
                    EngineFile {
                        name: "cudart-sd-bin-win-cu12-x64.zip",
                        size: 563_452_046,
                        sha256: "fe20366827d357c00797eebb58244dddab7fd9a348d70090c3871004c320f38d",
                    },
                ],
                Self::Vulkan => &[EngineFile {
                    name: "sd-master-deb32ba-bin-win-vulkan-x64.zip",
                    size: 32_477_418,
                    sha256: "f30386057a6403f16870068306db672323a7394fbb0814e3730da6b728675e0c",
                }],
                Self::Cpu => &[EngineFile {
                    name: "sd-master-deb32ba-bin-win-cpu-x64.zip",
                    size: 20_444_925,
                    sha256: "23255f3e08455979276e7579371d4f935e526aea6b4e89488649e202e90c439b",
                }],
            }
        }
    }

    pub fn download_bytes(self) -> u64 {
        self.files().iter().map(|f| f.size).sum()
    }

    pub fn dir_name(self) -> String {
        format!("{SD_CPP_BUILD}-{}", self.id())
    }

    pub fn release_url() -> String {
        format!("{RELEASE_URL}/{SD_CPP_BUILD}")
    }

    /// Gli archivi della variante in una release qualunque (`master-NNNN-hash`),
    /// riconosciuti dal nome; `None` se ne manca qualcuno.
    pub(crate) fn release_files(
        self,
        tag: &str,
        files: &[crate::local::update::ReleaseFile],
    ) -> Option<Vec<crate::local::update::ReleaseFile>> {
        let hash = tag.rsplit('-').next()?;
        #[cfg(target_os = "linux")]
        {
            // I nomi Linux contengono la versione di Ubuntu del runner
            // (`sd-master-<hash>-bin-Linux-Ubuntu-24.04-x86_64[-vulkan].zip`).
            // Se ce ne sono più di uno si sceglie la versione più bassa
            // (glibc meno recente → funziona su più distribuzioni).
            let prefix = format!("sd-master-{hash}-bin-Linux-Ubuntu-");
            let suffix = match self {
                Self::Cuda => return None,
                Self::Vulkan => "-x86_64-vulkan.zip",
                Self::Cpu => "-x86_64.zip",
            };
            let mut matches: Vec<&crate::local::update::ReleaseFile> = files
                .iter()
                .filter(|f| {
                    f.name
                        .strip_prefix(&prefix)
                        .and_then(|rest| rest.strip_suffix(suffix))
                        .is_some_and(|ver| {
                            !ver.is_empty() && ver.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                        })
                })
                .collect();
            matches.sort_by(|a, b| a.name.cmp(&b.name));
            Some(vec![(*matches.first()?).clone()])
        }
        #[cfg(not(target_os = "linux"))]
        {
            let find = |name: String| files.iter().find(|f| f.name == name).cloned();
            let base = format!("sd-master-{hash}-bin-win-");
            Some(match self {
                Self::Cuda => vec![
                    find(format!("{base}cuda12-x64.zip"))?,
                    find("cudart-sd-bin-win-cu12-x64.zip".into())?,
                ],
                Self::Vulkan => vec![find(format!("{base}vulkan-x64.zip"))?],
                Self::Cpu => vec![find(format!("{base}cpu-x64.zip"))?],
            })
        }
    }
}

/// Il numero di una build (`master-1185-deb32ba` → 1185), anche dal nome
/// della cartella di installazione (`master-1185-deb32ba-cuda`).
pub fn build_number(name: &str) -> Option<u64> {
    let rest = name.strip_prefix("master-")?;
    let digits = rest.split('-').next()?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// La release (`master-NNNN-hash`) senza la variante.
pub fn build_of(dir_name: &str) -> &str {
    dir_name
        .rsplit_once('-')
        .filter(|(_, v)| SdVariant::ALL.iter().any(|x| x.id() == *v))
        .map_or(dir_name, |(build, _)| build)
}

/// Cartella delle versioni installate.
pub fn bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin").join("stable-diffusion.cpp")
}

/// Cartella dei modelli scaricati dall'app, con le sottocartelle per categoria.
pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join("diffusion")
}

/// Una versione di stable-diffusion.cpp installata.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSd {
    pub dir_name: String,
    pub variant: Option<SdVariant>,
    #[serde(skip)]
    pub exe: PathBuf,
}

impl InstalledSd {
    /// Il programma a riga di comando accanto al server: fa ciò che il
    /// server non offre (ingrandire con ESRGAN).
    pub fn cli(&self) -> PathBuf {
        self.exe.with_file_name(CLI_EXE)
    }
}

/// Le versioni installate, dalla build più vecchia alla più recente.
pub fn installed(data_dir: &Path) -> Vec<InstalledSd> {
    let mut found: Vec<InstalledSd> = std::fs::read_dir(bin_dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            if dir_name.ends_with(".tmp") || dir_name.starts_with('_') {
                return None;
            }
            let exe = crate::local::runtime::find_exe_in_dir(&entry.path(), SERVER_EXE)?;
            Some(InstalledSd {
                variant: SdVariant::from_dir_name(&dir_name),
                dir_name,
                exe,
            })
        })
        .collect();
    found.sort_by(|a, b| {
        build_number(&a.dir_name)
            .cmp(&build_number(&b.dir_name))
            .then_with(|| a.dir_name.cmp(&b.dir_name))
    });
    found
}

/// La versione da usare: la più recente della variante preferita, altrimenti
/// CUDA, poi Vulkan, poi la CPU, poi qualunque.
pub fn find(data_dir: &Path, preferred: Option<SdVariant>) -> Option<InstalledSd> {
    let all = installed(data_dir);
    let newest = |v: SdVariant| all.iter().rev().find(|e| e.variant == Some(v));
    preferred
        .and_then(newest)
        .or_else(|| SdVariant::ALL.into_iter().find_map(newest))
        .or_else(|| all.last())
        .cloned()
}

// ── Catalogo ────────────────────────────────────────────────────────────

/// Un file di un modello, come sta su Hugging Face e sul disco.
#[derive(Debug, PartialEq, Eq)]
pub struct Component {
    /// Il repository su Hugging Face.
    pub repo: &'static str,
    /// Il percorso nel repository.
    pub path: &'static str,
    /// La cartella di `models/diffusion` in cui va (`sd-server` la legge da lì).
    pub category: &'static str,
    /// Il nome del file sul disco: unico in tutto il catalogo.
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

impl Component {
    /// L'identificatore che `sd-server` dà al file: `<categoria>/<nome>`.
    pub fn file_id(&self) -> String {
        format!("{}/{}", self.category, self.file)
    }

    pub fn path_in(&self, models_dir: &Path) -> PathBuf {
        models_dir.join(self.category).join(self.file)
    }
}

/// A che cosa serve un modello.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ModelUse {
    /// Creare un'immagine da una descrizione (anche con una di partenza).
    CreateImage,
    /// Modificare un'immagine a parole ("rendila notturna").
    EditImage,
    /// Rifare una zona o allargare la tela (maschera). I modelli per creare
    /// lo sanno fare tutti; quelli fatti apposta riescono meglio.
    Inpaint,
    /// Ingrandire con un modello ESRGAN (`sd-cli -M upscale`).
    Upscale,
    /// Creare un video (Wan 2.2) con `sd-server /sdcpp/v1/vid_gen`.
    CreateVideo,
    /// Modificare un video a parole (Wan 2.1 VACE) con `sd-server /sdcpp/v1/vid_gen`.
    EditVideo,
}

/// Parametri video di un modello del catalogo (ADR 0040, fase 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoDefaults {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Fotogrammi consigliati (per esempio 49 ≈ 2-3 s).
    pub default_frames: u32,
    /// Massimo consigliato dal modello (oltre si può andare, con avviso).
    pub max_frames: u32,
    /// I fotogrammi validi sono `frame_step * n + 1` (Wan: 4n + 1).
    pub frame_step: u32,
    /// Accetta un'immagine di partenza (`init_image`).
    pub init_image: bool,
    /// Accetta un ultimo fotogramma (`end_image`).
    pub end_image: bool,
}

/// Un modello del catalogo: una famiglia in una quantizzazione.
#[derive(Debug)]
pub struct CatalogModel {
    pub id: &'static str,
    /// Il nome della famiglia (`Z-Image Turbo`).
    pub name: &'static str,
    /// La quantizzazione (`Q4_K`, `BF16`…).
    pub quant: &'static str,
    /// La ricetta di `sd-server` che sa usarlo.
    pub recipe: &'static str,
    pub uses: &'static [ModelUse],
    /// I file, per "slot" della ricetta.
    pub slots: &'static [(&'static str, &'static Component)],
    pub license: &'static str,
    pub license_url: &'static str,
    /// La licenza permette di usare le immagini per lavoro.
    pub commercial: bool,
    /// Valori consigliati dagli autori.
    pub steps: u32,
    pub cfg: f32,
    /// Il modello usa "cosa evitare" (con guida 1 lo ignora).
    pub negative: bool,
    /// Lato di base delle immagini per cui è stato addestrato.
    pub base_side: u32,
    /// I megapixel oltre i quali la qualità cala (detto dagli autori).
    pub max_megapixels: f32,
    /// Larghezza e altezza devono esserne multipli.
    pub size_multiple: u32,
    /// Veloce: pochi passi, adatto a essere proposto di base.
    pub fast: bool,
    /// Più alto = migliore qualità nella sua famiglia, per la proposta.
    pub quality: u8,
    /// Riceve l'immagine da modificare come riferimento (`ref_images`):
    /// il calcolo è circa il doppio, perché lavora su due immagini.
    pub reference: bool,
    /// Quanto cambiare la zona dipinta, se il modello ha un valore suo
    /// (FLUX.1 Fill vuole 1: rifà tutta la zona).
    pub mask_strength: Option<f32>,
    /// Parametri video (solo per i modelli di creazione video).
    pub video: Option<VideoDefaults>,
}

impl CatalogModel {
    pub fn components(&self) -> impl Iterator<Item = &'static Component> + '_ {
        self.slots.iter().map(|(_, c)| *c)
    }

    pub fn download_bytes(&self) -> u64 {
        self.components().map(|c| c.size).sum()
    }

    /// Il nome da mostrare, con la quantizzazione.
    pub fn display_name(&self) -> String {
        format!("{} {}", self.name, self.quant)
    }

    /// Il modello come lo usa un lavoro.
    pub fn spec(&self) -> ModelSpec {
        ModelSpec {
            id: self.id.to_string(),
            name: self.name.to_string(),
            display_name: self.display_name(),
            recipe: self.recipe.to_string(),
            uses: self.uses.to_vec(),
            slots: self
                .slots
                .iter()
                .map(|(slot, c)| SlotFile {
                    slot: (*slot).to_string(),
                    file_id: c.file_id(),
                    size: c.size,
                })
                .collect(),
            steps: self.steps,
            cfg: self.cfg,
            negative: self.negative,
            base_side: self.base_side,
            max_megapixels: self.max_megapixels,
            size_multiple: self.size_multiple,
            reference: self.reference,
            mask_strength: self.mask_strength,
            video: self.video,
        }
    }
}

/// Un file di un modello per `sd-server`: lo "slot" della ricetta, il suo
/// identificatore (`<categoria>/<nome>`) e quanto pesa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotFile {
    pub slot: String,
    pub file_id: String,
    pub size: u64,
}

/// Un modello pronto per un lavoro: del catalogo o aggiunto dall'utente.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSpec {
    pub id: String,
    /// Il nome della famiglia (`Z-Image Turbo`).
    pub name: String,
    pub display_name: String,
    pub recipe: String,
    pub uses: Vec<ModelUse>,
    pub slots: Vec<SlotFile>,
    pub steps: u32,
    pub cfg: f32,
    pub negative: bool,
    pub base_side: u32,
    pub max_megapixels: f32,
    pub size_multiple: u32,
    pub reference: bool,
    pub mask_strength: Option<f32>,
    pub video: Option<VideoDefaults>,
}

impl ModelSpec {
    pub fn download_bytes(&self) -> u64 {
        self.slots.iter().map(|s| s.size).sum()
    }

    /// Il file più grande: con l'offload è quello che conta sulla GPU.
    pub fn largest_component(&self) -> u64 {
        self.slots.iter().map(|s| s.size).max().unwrap_or(0)
    }

    pub fn can(&self, wanted: ModelUse) -> bool {
        self.uses.contains(&wanted)
    }

    /// Sa rifare una zona: quelli fatti apposta e tutti quelli per creare
    /// (con la maschera sulle immagini latenti).
    pub fn can_inpaint(&self) -> bool {
        self.can(ModelUse::Inpaint) || self.can(ModelUse::CreateImage)
    }

    /// Sa continuare un video partendo dall'ultimo fotogramma.
    pub fn can_extend_video(&self) -> bool {
        (self.can(ModelUse::CreateVideo) || self.can(ModelUse::EditVideo))
            && self.video.is_some_and(|v| v.init_image)
    }
}

const fn hf(
    repo: &'static str,
    path: &'static str,
    category: &'static str,
    file: &'static str,
    size: u64,
    sha256: &'static str,
) -> Component {
    Component {
        repo,
        path,
        category,
        file,
        size,
        sha256,
    }
}

// Dimensioni e impronte dall'API di Hugging Face (03-12-2026).
const DIFF: &str = "diffusion_models";
const TEXT: &str = "text_encoders";
const VAE: &str = "vae";
const CKPT: &str = "checkpoints";
/// I modelli per ingrandire: `sd-server` non li legge da qui, li usa `sd-cli`.
const UPSCALE: &str = "upscale_models";
/// La cartella dei LoRA che `sd-server` legge da sola.
pub const LORAS: &str = "loras";

/// Il VAE di FLUX.1 (lo usano anche Z-Image), dalla copia senza accesso
/// controllato di Comfy-Org: quella di Black Forest Labs chiede un account.
static FLUX_VAE: Component = hf(
    "Comfy-Org/Z-Image-Turbo",
    "split_files/vae/ae.safetensors",
    VAE,
    "ae.safetensors",
    335_304_388,
    "afc8e28272cd15db3919bacdb6918ce9c1ed22e96cb12c4d5ed0fba823529e38",
);

static Z_TURBO_Q4: Component = hf(
    "leejet/Z-Image-Turbo-GGUF",
    "z_image_turbo-Q4_K.gguf",
    DIFF,
    "z_image_turbo-Q4_K.gguf",
    3_864_250_304,
    "14b375ab4f226bc5378f68f37e899ef3c2242b8541e61e2bc1aff40976086fbd",
);
static Z_TURBO_Q8: Component = hf(
    "leejet/Z-Image-Turbo-GGUF",
    "z_image_turbo-Q8_0.gguf",
    DIFF,
    "z_image_turbo-Q8_0.gguf",
    6_577_440_704,
    "df1c5baa86d1398c979495a6072dbcee79444fdb884a2445582ba0769c44e9a1",
);
static Z_TURBO_BF16: Component = hf(
    "Comfy-Org/Z-Image-Turbo",
    "split_files/diffusion_models/z_image_turbo_bf16.safetensors",
    DIFF,
    "z_image_turbo_bf16.safetensors",
    12_309_866_400,
    "2407613050b809ffdff18a4ac99af83ea6b95443ecebdf80e064a79c825574a6",
);
static QWEN3_4B_Q4: Component = hf(
    "unsloth/Qwen3-4B-Instruct-2507-GGUF",
    "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    TEXT,
    "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    2_497_281_120,
    "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
);
static QWEN3_4B_Q8: Component = hf(
    "unsloth/Qwen3-4B-Instruct-2507-GGUF",
    "Qwen3-4B-Instruct-2507-Q8_0.gguf",
    TEXT,
    "Qwen3-4B-Instruct-2507-Q8_0.gguf",
    4_280_405_600,
    "391c1e410fd9f4cf2de2b510273b56a84c19ce18f4fa3bfb3774031dac4ef068",
);
static QWEN3_4B_BF16: Component = hf(
    "Comfy-Org/Z-Image-Turbo",
    "split_files/text_encoders/qwen_3_4b.safetensors",
    TEXT,
    "qwen_3_4b.safetensors",
    8_044_982_048,
    "6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a",
);

static FLUX_SCHNELL_Q4: Component = hf(
    "leejet/FLUX.1-schnell-gguf",
    "flux1-schnell-q4_k.gguf",
    DIFF,
    "flux1-schnell-q4_k.gguf",
    6_884_606_880,
    "619697cc4c2bf587416aa1afa98d474a44c80eb4e3a3f64ea8f99ab0ed9adb7a",
);
static FLUX_SCHNELL_Q8: Component = hf(
    "leejet/FLUX.1-schnell-gguf",
    "flux1-schnell-q8_0.gguf",
    DIFF,
    "flux1-schnell-q8_0.gguf",
    12_801_721_248,
    "098c424cfa97526d9227da984563ad1509298f7573458ed210cd5ba0220ab635",
);
static CLIP_L: Component = hf(
    "comfyanonymous/flux_text_encoders",
    "clip_l.safetensors",
    TEXT,
    "clip_l.safetensors",
    246_144_152,
    "660c6f5b1abae9dc498ac2d21e1347d2abdb0cf6c0c0c8576cd796491d9a6cdd",
);
static T5XXL_Q4: Component = hf(
    "city96/t5-v1_1-xxl-encoder-gguf",
    "t5-v1_1-xxl-encoder-Q4_K_M.gguf",
    TEXT,
    "t5-v1_1-xxl-encoder-Q4_K_M.gguf",
    2_896_123_072,
    "6be2b0b7e2de7cf2919340c88cb802a103a997ce46c53131cec91958c1db1af4",
);
static T5XXL_Q8: Component = hf(
    "city96/t5-v1_1-xxl-encoder-gguf",
    "t5-v1_1-xxl-encoder-Q8_0.gguf",
    TEXT,
    "t5-v1_1-xxl-encoder-Q8_0.gguf",
    5_061_584_064,
    "9ec60f6028534b7fe5af439fcb535d75a68592a9ca3fcdeb175ef89e3ee99825",
);

static QWEN_IMAGE_Q4: Component = hf(
    "city96/Qwen-Image-gguf",
    "qwen-image-Q4_K_M.gguf",
    DIFF,
    "qwen-image-Q4_K_M.gguf",
    13_065_746_976,
    "c6f49103603b9a4927502549fb615c910386cfc675b1466325930ba10d2a11f4",
);
static QWEN_IMAGE_Q8: Component = hf(
    "city96/Qwen-Image-gguf",
    "qwen-image-Q8_0.gguf",
    DIFF,
    "qwen-image-Q8_0.gguf",
    21_761_817_120,
    "43142b32778dc0568c27395abc6f8291ac53f1de0b98eed919712cf161f248de",
);
static QWEN_VL_Q4: Component = hf(
    "unsloth/Qwen2.5-VL-7B-Instruct-GGUF",
    "Qwen2.5-VL-7B-Instruct-Q4_K_M.gguf",
    TEXT,
    "Qwen2.5-VL-7B-Instruct-Q4_K_M.gguf",
    4_683_072_384,
    "d16776dcd9a28d42758c2958ed3a752aabf20a305252cd64ff2be72b4a78c503",
);
static QWEN_VL_Q8: Component = hf(
    "unsloth/Qwen2.5-VL-7B-Instruct-GGUF",
    "Qwen2.5-VL-7B-Instruct-Q8_0.gguf",
    TEXT,
    "Qwen2.5-VL-7B-Instruct-Q8_0.gguf",
    8_098_524_032,
    "ee770c700d7429cc6f0c74d6c7ab3c063bf521312fc36e80776d1d79bc9fa4ad",
);
static QWEN_IMAGE_VAE: Component = hf(
    "Comfy-Org/Qwen-Image_ComfyUI",
    "split_files/vae/qwen_image_vae.safetensors",
    VAE,
    "qwen_image_vae.safetensors",
    253_806_246,
    "a70580f0213e67967ee9c95f05bb400e8fb08307e017a924bf3441223e023d1f",
);

static SDXL_BASE: Component = hf(
    "stabilityai/stable-diffusion-xl-base-1.0",
    "sd_xl_base_1.0.safetensors",
    CKPT,
    "sd_xl_base_1.0.safetensors",
    6_938_078_334,
    "31e35c80fc4829d14f90153f4c74cd59c90b779f6afe05a74cd6120b893f7e5b",
);
/// Il VAE di SDXL corretto per lavorare a 16 bit (quello originale dà
/// immagini nere in mezza precisione).
static SDXL_VAE: Component = hf(
    "madebyollin/sdxl-vae-fp16-fix",
    "sdxl_vae.safetensors",
    VAE,
    "sdxl_vae-fp16-fix.safetensors",
    334_641_162,
    "235745af8d86bf4a4c1b5b4f529868b37019a10f7c0b2e79ad0abca3a22bc6e1",
);

// Fase 2: modificare e ingrandire (03-12-2026).
static QWEN_EDIT_Q4: Component = hf(
    "unsloth/Qwen-Image-Edit-2511-GGUF",
    "qwen-image-edit-2511-Q4_K_M.gguf",
    DIFF,
    "qwen-image-edit-2511-Q4_K_M.gguf",
    12_842_830_432,
    "07951f61941a81e236cbd4a9b6f250d49626b3ba518f260135bf2e01a87cf1c8",
);
static QWEN_EDIT_Q8: Component = hf(
    "unsloth/Qwen-Image-Edit-2511-GGUF",
    "qwen-image-edit-2511-Q8_0.gguf",
    DIFF,
    "qwen-image-edit-2511-Q8_0.gguf",
    22_354_590_304,
    "0bf71797bf27dac40e3d8c1dc344309cb53f2a08beed6a96120dd77164b3806f",
);
/// La parte visiva di Qwen2.5-VL: serve a Qwen-Image-Edit per guardare
/// l'immagine da modificare.
static QWEN_VL_MMPROJ: Component = hf(
    "unsloth/Qwen2.5-VL-7B-Instruct-GGUF",
    "mmproj-F16.gguf",
    TEXT,
    "Qwen2.5-VL-7B-Instruct-mmproj-F16.gguf",
    1_354_163_040,
    "987dd0733033fb5dd9b124d1ca926ae865572e432384eee7618b2eec3e735e17",
);
static KONTEXT_Q4: Component = hf(
    "QuantStack/FLUX.1-Kontext-dev-GGUF",
    "flux1-kontext-dev-Q4_K_M.gguf",
    DIFF,
    "flux1-kontext-dev-Q4_K_M.gguf",
    6_931_817_760,
    "ebd4e92c44c47f104ad64e4353692f37addf06eb99420c9b459334d871c8b750",
);
static KONTEXT_Q8: Component = hf(
    "QuantStack/FLUX.1-Kontext-dev-GGUF",
    "flux1-kontext-dev-Q8_0.gguf",
    DIFF,
    "flux1-kontext-dev-Q8_0.gguf",
    12_714_452_256,
    "ff2ff71c3755c8ab394398a412252c23382a83138b65190b16e736d457b80f73",
);
static FILL_Q4: Component = hf(
    "YarvixPA/FLUX.1-Fill-dev-GGUF",
    "flux1-fill-dev-Q4_K_S.gguf",
    DIFF,
    "flux1-fill-dev-Q4_K_S.gguf",
    6_809_920_800,
    "3782c22eda0622d50eb8683d2aa664e8534a8c1e29ce9e91df491cc400944dc8",
);
static FILL_Q8: Component = hf(
    "YarvixPA/FLUX.1-Fill-dev-GGUF",
    "flux1-fill-dev-Q8_0.gguf",
    DIFF,
    "flux1-fill-dev-Q8_0.gguf",
    12_727_035_168,
    "345ffd7acf39148e391133ae2a2fa7cc3f85e8dd0dbdb4636e760c3e7fe7952d",
);
/// Real-ESRGAN ×4 di xinntao, dalla copia su Hugging Face di lllyasviel:
/// stessa impronta del file pubblicato su GitHub (controllata il 03-12-2026).
static REALESRGAN_X4: Component = hf(
    "lllyasviel/Annotators",
    "RealESRGAN_x4plus.pth",
    UPSCALE,
    "RealESRGAN_x4plus.pth",
    67_040_989,
    "4fa0d38905f75ac06eb49a7951b426670021be3018265fd191d2125df9d682f1",
);

// Fase 4: creare video in locale con Wan 2.2 (dimensioni e SHA-256 verificati
// dai puntatori Git LFS su Hugging Face il 13-12-2026).
static UMT5_XXL_Q4: Component = hf(
    "city96/umt5-xxl-encoder-gguf",
    "umt5-xxl-encoder-Q4_K_M.gguf",
    TEXT,
    "umt5-xxl-encoder-Q4_K_M.gguf",
    3_655_145_312,
    "17cf97a5bbbc60a646d6105b832b6f657ce904a8a1ad970e4b59df0c67584a40",
);
static UMT5_XXL_Q8: Component = hf(
    "city96/umt5-xxl-encoder-gguf",
    "umt5-xxl-encoder-Q8_0.gguf",
    TEXT,
    "umt5-xxl-encoder-Q8_0.gguf",
    6_043_068_256,
    "2521d4de0bf9e1cc6549866463ceae85e4ec3239bc6063f7488810be39033bbc",
);
/// Il VAE di Wan 2.2 TI2V 5B (non intercambiabile con il VAE 2.1).
static WAN22_VAE: Component = hf(
    "Comfy-Org/Wan_2.2_ComfyUI_Repackaged",
    "split_files/vae/wan2.2_vae.safetensors",
    VAE,
    "wan2.2_vae.safetensors",
    1_409_400_960,
    "e40321bd36b9709991dae2530eb4ac303dd168276980d3e9bc4b6e2b75fed156",
);
/// Il VAE di Wan 2.1 / Wan 2.2 A14B.
static WAN21_VAE: Component = hf(
    "Comfy-Org/Wan_2.2_ComfyUI_Repackaged",
    "split_files/vae/wan_2.1_vae.safetensors",
    VAE,
    "wan_2.1_vae.safetensors",
    253_815_318,
    "2fc39d31359a4b0a64f55876d8ff7fa8d780956ae2cb13463b0223e15148976b",
);
static WAN22_TI2V_5B_Q4: Component = hf(
    "QuantStack/Wan2.2-TI2V-5B-GGUF",
    "Wan2.2-TI2V-5B-Q4_K_M.gguf",
    DIFF,
    "Wan2.2-TI2V-5B-Q4_K_M.gguf",
    3_433_116_000,
    "95b19697b7f98e65b0a543640e9ca7b4dfec32e2a6e3731e8e10708be52655e2",
);
static WAN22_TI2V_5B_Q8: Component = hf(
    "QuantStack/Wan2.2-TI2V-5B-GGUF",
    "Wan2.2-TI2V-5B-Q8_0.gguf",
    DIFF,
    "Wan2.2-TI2V-5B-Q8_0.gguf",
    5_400_179_040,
    "57bece983817ab2f957546683bb670f13be7d99022d45674840cd999a050ea8f",
);
static WAN22_T2V_14B_HIGH_Q4: Component = hf(
    "QuantStack/Wan2.2-T2V-A14B-GGUF",
    "HighNoise/Wan2.2-T2V-A14B-HighNoise-Q4_K_M.gguf",
    DIFF,
    "Wan2.2-T2V-A14B-HighNoise-Q4_K_M.gguf",
    9_650_090_496,
    "e0c490c6e316fd91ff52034e4ca66b825717e33ff11624585c0ccfcb5d410c59",
);
static WAN22_T2V_14B_LOW_Q4: Component = hf(
    "QuantStack/Wan2.2-T2V-A14B-GGUF",
    "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf",
    DIFF,
    "Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf",
    9_650_090_496,
    "091a5bae02e14aa016bc9b10a7892efda4c629346b81c5dcebbe30ea2ac8923a",
);
static WAN22_T2V_14B_HIGH_Q8: Component = hf(
    "QuantStack/Wan2.2-T2V-A14B-GGUF",
    "HighNoise/Wan2.2-T2V-A14B-HighNoise-Q8_0.gguf",
    DIFF,
    "Wan2.2-T2V-A14B-HighNoise-Q8_0.gguf",
    15_404_970_496,
    "e15fecd4ce8f7effe1c4d9ab2c51d37b071bf3dd8b7f1b73e9fc27ac28f6820a",
);
static WAN22_T2V_14B_LOW_Q8: Component = hf(
    "QuantStack/Wan2.2-T2V-A14B-GGUF",
    "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q8_0.gguf",
    DIFF,
    "Wan2.2-T2V-A14B-LowNoise-Q8_0.gguf",
    15_404_970_496,
    "71574f62260f3ba305c31085c922a2b1b6672dbfdbe07717c066688ea56966fc",
);

// Fase 5: modificare video in locale con Wan 2.1 VACE (dimensioni e SHA-256
// verificati dai puntatori Git LFS su Hugging Face il 13-12-2026). Condividono
// l'encoder `umt5-xxl` e `wan_2.1_vae.safetensors` già presenti nel catalogo.
static WAN21_VACE_1_3B_Q4: Component = hf(
    "calcuis/wan-1.3b-gguf",
    "wan2.1-vace-1.3b-q4_k_m.gguf",
    DIFF,
    "wan2.1-vace-1.3b-q4_k_m.gguf",
    1_520_837_312,
    "bee9f9289e98b1f9a0a68c791228f9286d1fccfdd1408bc3a13be727572b22ab",
);
static WAN21_VACE_1_3B_Q8: Component = hf(
    "calcuis/wan-1.3b-gguf",
    "wan2.1-vace-1.3b-q8_0.gguf",
    DIFF,
    "wan2.1-vace-1.3b-q8_0.gguf",
    2_369_289_920,
    "28eac76977716fc0ae5a63ea7082bf809ef7ce94c56a0df3c0ca5f228b328281",
);
static WAN21_VACE_14B_Q4: Component = hf(
    "QuantStack/Wan2.1_14B_VACE-GGUF",
    "Wan2.1_14B_VACE-Q4_K_M.gguf",
    DIFF,
    "Wan2.1_14B_VACE-Q4_K_M.gguf",
    11_639_453_600,
    "d03b2280e996172e55d91e8c41cc8a0c28fd89afc6ddbdb0572caa97fd8cc5a6",
);
static WAN21_VACE_14B_Q8: Component = hf(
    "QuantStack/Wan2.1_14B_VACE-GGUF",
    "Wan2.1_14B_VACE-Q8_0.gguf",
    DIFF,
    "Wan2.1_14B_VACE-Q8_0.gguf",
    18_663_274_400,
    "3c5e7ff7718e65df4940a0dbf4dcd986e0f63f6e46ee2b397a7173f3461fb0f8",
);

const APACHE: &str = "Apache 2.0";

/// Z-Image Turbo: veloce (9 passi), 6 GB per tutta la catena in Q4.
const fn z_image(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "Z-Image Turbo",
        quant,
        recipe: "z-image-turbo",
        uses: &[ModelUse::CreateImage],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/Tongyi-MAI/Z-Image-Turbo",
        commercial: true,
        steps: 9,
        cfg: 1.0,
        negative: false,
        base_side: 1024,
        max_megapixels: 4.2,
        size_multiple: 16,
        fast: true,
        quality,
        reference: false,
        mask_strength: None,
        video: None,
    }
}

const fn flux_schnell(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "FLUX.1 schnell",
        quant,
        recipe: "flux1-schnell",
        uses: &[ModelUse::CreateImage],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/black-forest-labs/FLUX.1-schnell",
        commercial: true,
        steps: 4,
        cfg: 1.0,
        negative: false,
        base_side: 1024,
        max_megapixels: 2.0,
        size_multiple: 16,
        fast: true,
        quality,
        reference: false,
        mask_strength: None,
        video: None,
    }
}

const fn qwen_image(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "Qwen-Image",
        quant,
        recipe: "qwen-image",
        uses: &[ModelUse::CreateImage],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/Qwen/Qwen-Image",
        commercial: true,
        steps: 20,
        cfg: 4.0,
        negative: true,
        base_side: 1328,
        max_megapixels: 1.8,
        size_multiple: 16,
        fast: false,
        quality,
        reference: false,
        mask_strength: None,
        video: None,
    }
}

/// Qwen-Image-Edit 2511: modifica a parole, con l'encoder di Qwen-Image più
/// la sua parte visiva (mmproj) per guardare l'immagine.
const fn qwen_edit(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "Qwen-Image-Edit 2511",
        quant,
        recipe: "qwen-image-edit-2511",
        uses: &[ModelUse::EditImage],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/Qwen/Qwen-Image-Edit-2511",
        commercial: true,
        steps: 20,
        cfg: 4.0,
        negative: true,
        base_side: 1024,
        max_megapixels: 1.1,
        size_multiple: 16,
        fast: false,
        quality,
        reference: true,
        mask_strength: None,
        video: None,
    }
}

const FLUX_DEV_LICENSE: &str = "FLUX.1 [dev] Non-Commercial License";

/// FLUX.1 Kontext dev: modifica a parole, leggero; licenza non commerciale.
const fn kontext(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "FLUX.1 Kontext dev",
        quant,
        recipe: "flux1-kontext",
        uses: &[ModelUse::EditImage],
        slots,
        license: FLUX_DEV_LICENSE,
        license_url: "https://huggingface.co/black-forest-labs/FLUX.1-Kontext-dev/blob/main/LICENSE.md",
        commercial: false,
        steps: 20,
        cfg: 1.0,
        negative: false,
        base_side: 1024,
        max_megapixels: 1.1,
        size_multiple: 16,
        fast: false,
        quality,
        reference: true,
        mask_strength: None,
        video: None,
    }
}

/// FLUX.1 Fill dev: fatto apposta per rifare una zona e allargare la tela.
const fn flux_fill(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "FLUX.1 Fill dev",
        quant,
        recipe: "flux1-fill",
        uses: &[ModelUse::Inpaint],
        slots,
        license: FLUX_DEV_LICENSE,
        license_url: "https://huggingface.co/black-forest-labs/FLUX.1-Fill-dev/blob/main/LICENSE.md",
        commercial: false,
        steps: 20,
        cfg: 1.0,
        negative: false,
        base_side: 1024,
        max_megapixels: 2.0,
        size_multiple: 16,
        fast: false,
        quality,
        reference: false,
        mask_strength: Some(1.0),
        video: None,
    }
}

/// Wan 2.2 TI2V 5B: crea video dal testo, da un'immagine o tra primo e ultimo
/// fotogramma; entra anche su schede di fascia media (12–16 GB con offload).
const fn wan_ti2v_5b(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "Wan 2.2 TI2V 5B",
        quant,
        recipe: "wan22-ti2v-5b",
        uses: &[ModelUse::CreateVideo],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/Wan-AI/Wan2.2-TI2V-5B",
        commercial: true,
        steps: 20,
        cfg: 5.0,
        negative: true,
        base_side: 640,
        max_megapixels: 0.95,
        size_multiple: 32,
        fast: true,
        quality,
        reference: false,
        mask_strength: None,
        video: Some(VideoDefaults {
            width: 832,
            height: 480,
            fps: 24,
            default_frames: 49,
            max_frames: 121,
            frame_step: 4,
            init_image: true,
            end_image: true,
        }),
    }
}

/// Wan 2.2 T2V A14B: modello MoE (alto + basso rumore) di alta qualità per PC
/// con molta memoria (24 GB o più, oppure con offload in RAM).
const fn wan_t2v_14b(
    id: &'static str,
    quant: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name: "Wan 2.2 T2V A14B",
        quant,
        recipe: "wan22-t2v",
        uses: &[ModelUse::CreateVideo],
        slots,
        license: APACHE,
        license_url: "https://huggingface.co/Wan-AI/Wan2.2-T2V-A14B",
        commercial: true,
        steps: 20,
        cfg: 3.5,
        negative: true,
        base_side: 640,
        max_megapixels: 0.95,
        size_multiple: 16,
        fast: false,
        quality,
        reference: false,
        mask_strength: None,
        video: Some(VideoDefaults {
            width: 832,
            height: 480,
            fps: 16,
            default_frames: 49,
            max_frames: 81,
            frame_step: 4,
            init_image: false,
            end_image: false,
        }),
    }
}

/// Wan 2.1 VACE: modifica stile e contenuto di un video tramite `control_frames`
/// e `vace_strength`. La versione 1.3B entra anche su GPU da 8–12 GB; la 14B è
/// per PC con 24 GB o più di VRAM (o con offload in RAM).
const fn wan_vace(
    id: &'static str,
    name: &'static str,
    quant: &'static str,
    license_url: &'static str,
    slots: &'static [(&'static str, &'static Component)],
    fast: bool,
    quality: u8,
) -> CatalogModel {
    CatalogModel {
        id,
        name,
        quant,
        recipe: "wan21-vace",
        uses: &[ModelUse::EditVideo],
        slots,
        license: APACHE,
        license_url,
        commercial: true,
        steps: 20,
        cfg: 5.0,
        negative: true,
        base_side: 640,
        max_megapixels: 0.95,
        size_multiple: 16,
        fast,
        quality,
        reference: true,
        mask_strength: None,
        video: Some(VideoDefaults {
            width: 832,
            height: 480,
            fps: 16,
            default_frames: 49,
            max_frames: 81,
            frame_step: 4,
            init_image: true,
            end_image: true,
        }),
    }
}

/// I modelli proposti (ADR 0040).
pub static CATALOG: &[CatalogModel] = &[
    z_image(
        "z-image-turbo-q4_k",
        "Q4_K",
        &[
            ("diffusion_model", &Z_TURBO_Q4),
            ("llm", &QWEN3_4B_Q4),
            ("vae", &FLUX_VAE),
        ],
        1,
    ),
    z_image(
        "z-image-turbo-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &Z_TURBO_Q8),
            ("llm", &QWEN3_4B_Q8),
            ("vae", &FLUX_VAE),
        ],
        2,
    ),
    z_image(
        "z-image-turbo-bf16",
        "BF16",
        &[
            ("diffusion_model", &Z_TURBO_BF16),
            ("llm", &QWEN3_4B_BF16),
            ("vae", &FLUX_VAE),
        ],
        3,
    ),
    flux_schnell(
        "flux1-schnell-q4_k",
        "Q4_K",
        &[
            ("diffusion_model", &FLUX_SCHNELL_Q4),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q4),
            ("vae", &FLUX_VAE),
        ],
        1,
    ),
    flux_schnell(
        "flux1-schnell-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &FLUX_SCHNELL_Q8),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q8),
            ("vae", &FLUX_VAE),
        ],
        2,
    ),
    qwen_image(
        "qwen-image-q4_k_m",
        "Q4_K_M",
        &[
            ("diffusion_model", &QWEN_IMAGE_Q4),
            ("llm", &QWEN_VL_Q4),
            ("vae", &QWEN_IMAGE_VAE),
        ],
        1,
    ),
    qwen_image(
        "qwen-image-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &QWEN_IMAGE_Q8),
            ("llm", &QWEN_VL_Q8),
            ("vae", &QWEN_IMAGE_VAE),
        ],
        2,
    ),
    CatalogModel {
        id: "sdxl-base-1.0",
        name: "SDXL",
        quant: "base 1.0",
        recipe: "sdxl-checkpoint",
        uses: &[ModelUse::CreateImage],
        slots: &[("model", &SDXL_BASE), ("vae", &SDXL_VAE)],
        license: "CreativeML Open RAIL++-M",
        license_url: "https://huggingface.co/stabilityai/stable-diffusion-xl-base-1.0/blob/main/LICENSE.md",
        // Permette l'uso commerciale, con i divieti d'uso scritti nella licenza.
        commercial: true,
        steps: 25,
        cfg: 5.0,
        negative: true,
        base_side: 1024,
        max_megapixels: 1.1,
        size_multiple: 64,
        fast: false,
        quality: 1,
        reference: false,
        mask_strength: None,
        video: None,
    },
    qwen_edit(
        "qwen-image-edit-2511-q4_k_m",
        "Q4_K_M",
        &[
            ("diffusion_model", &QWEN_EDIT_Q4),
            ("llm", &QWEN_VL_Q4),
            ("llm_vision", &QWEN_VL_MMPROJ),
            ("vae", &QWEN_IMAGE_VAE),
        ],
        1,
    ),
    qwen_edit(
        "qwen-image-edit-2511-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &QWEN_EDIT_Q8),
            ("llm", &QWEN_VL_Q8),
            ("llm_vision", &QWEN_VL_MMPROJ),
            ("vae", &QWEN_IMAGE_VAE),
        ],
        2,
    ),
    kontext(
        "flux1-kontext-dev-q4_k_m",
        "Q4_K_M",
        &[
            ("diffusion_model", &KONTEXT_Q4),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q4),
            ("vae", &FLUX_VAE),
        ],
        1,
    ),
    kontext(
        "flux1-kontext-dev-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &KONTEXT_Q8),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q8),
            ("vae", &FLUX_VAE),
        ],
        2,
    ),
    flux_fill(
        "flux1-fill-dev-q4_k_s",
        "Q4_K_S",
        &[
            ("diffusion_model", &FILL_Q4),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q4),
            ("vae", &FLUX_VAE),
        ],
        1,
    ),
    flux_fill(
        "flux1-fill-dev-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &FILL_Q8),
            ("clip_l", &CLIP_L),
            ("t5xxl", &T5XXL_Q8),
            ("vae", &FLUX_VAE),
        ],
        2,
    ),
    CatalogModel {
        id: "realesrgan-x4plus",
        name: "Real-ESRGAN",
        quant: "x4plus",
        // Non è una ricetta di `sd-server`: lavora `sd-cli -M upscale`.
        recipe: "",
        uses: &[ModelUse::Upscale],
        slots: &[("upscaler", &REALESRGAN_X4)],
        license: "BSD 3-Clause",
        license_url: "https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE",
        commercial: true,
        steps: 1,
        cfg: 1.0,
        negative: false,
        base_side: 512,
        max_megapixels: 16.0,
        size_multiple: 1,
        fast: true,
        quality: 1,
        reference: false,
        mask_strength: None,
        video: None,
    },
    wan_ti2v_5b(
        "wan22-ti2v-5b-q4_k_m",
        "Q4_K_M",
        &[
            ("diffusion_model", &WAN22_TI2V_5B_Q4),
            ("t5xxl", &UMT5_XXL_Q4),
            ("vae", &WAN22_VAE),
        ],
        1,
    ),
    wan_ti2v_5b(
        "wan22-ti2v-5b-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &WAN22_TI2V_5B_Q8),
            ("t5xxl", &UMT5_XXL_Q8),
            ("vae", &WAN22_VAE),
        ],
        2,
    ),
    wan_t2v_14b(
        "wan22-t2v-a14b-q4_k_m",
        "Q4_K_M",
        &[
            ("diffusion_model", &WAN22_T2V_14B_LOW_Q4),
            ("high_noise_diffusion_model", &WAN22_T2V_14B_HIGH_Q4),
            ("t5xxl", &UMT5_XXL_Q4),
            ("vae", &WAN21_VAE),
        ],
        3,
    ),
    wan_t2v_14b(
        "wan22-t2v-a14b-q8_0",
        "Q8_0",
        &[
            ("diffusion_model", &WAN22_T2V_14B_LOW_Q8),
            ("high_noise_diffusion_model", &WAN22_T2V_14B_HIGH_Q8),
            ("t5xxl", &UMT5_XXL_Q8),
            ("vae", &WAN21_VAE),
        ],
        4,
    ),
    wan_vace(
        "wan21-vace-1.3b-q4_k_m",
        "Wan 2.1 VACE 1.3B",
        "Q4_K_M",
        "https://huggingface.co/Wan-AI/Wan2.1-VACE-1.3B",
        &[
            ("diffusion_model", &WAN21_VACE_1_3B_Q4),
            ("t5xxl", &UMT5_XXL_Q4),
            ("vae", &WAN21_VAE),
        ],
        true,
        1,
    ),
    wan_vace(
        "wan21-vace-1.3b-q8_0",
        "Wan 2.1 VACE 1.3B",
        "Q8_0",
        "https://huggingface.co/Wan-AI/Wan2.1-VACE-1.3B",
        &[
            ("diffusion_model", &WAN21_VACE_1_3B_Q8),
            ("t5xxl", &UMT5_XXL_Q8),
            ("vae", &WAN21_VAE),
        ],
        true,
        2,
    ),
    wan_vace(
        "wan21-vace-14b-q4_k_m",
        "Wan 2.1 VACE 14B",
        "Q4_K_M",
        "https://huggingface.co/Wan-AI/Wan2.1-VACE-14B",
        &[
            ("diffusion_model", &WAN21_VACE_14B_Q4),
            ("t5xxl", &UMT5_XXL_Q4),
            ("vae", &WAN21_VAE),
        ],
        false,
        3,
    ),
    wan_vace(
        "wan21-vace-14b-q8_0",
        "Wan 2.1 VACE 14B",
        "Q8_0",
        "https://huggingface.co/Wan-AI/Wan2.1-VACE-14B",
        &[
            ("diffusion_model", &WAN21_VACE_14B_Q8),
            ("t5xxl", &UMT5_XXL_Q8),
            ("vae", &WAN21_VAE),
        ],
        false,
        4,
    ),
];

pub fn catalog_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

/// Tutti i file del catalogo, ognuno una volta sola.
pub fn all_components() -> Vec<&'static Component> {
    let mut out: Vec<&'static Component> = Vec::new();
    for component in CATALOG.iter().flat_map(|m| m.components()) {
        if !out.iter().any(|c| c.file_id() == component.file_id()) {
            out.push(component);
        }
    }
    out
}

/// Il file di un componente, se è sul disco e ha la dimensione giusta.
pub fn component_ready(models_dir: &Path, component: &Component) -> bool {
    std::fs::metadata(component.path_in(models_dir)).is_ok_and(|m| m.len() == component.size)
}

/// Tutti i file del modello ci sono.
pub fn model_ready(models_dir: &Path, model: &CatalogModel) -> bool {
    model.components().all(|c| component_ready(models_dir, c))
}

// ── Memoria ─────────────────────────────────────────────────────────────

// Misure del 03-12-2026 (build master-1185 Vulkan, Z-Image Turbo Q4_K, RTX
// 3060), picco di VRAM oltre i pesi in memoria (6221 MiB):
// - VAE intero: 601 MiB a 512², 2740 MiB a 1024² → circa 2720 MiB per
//   megapixel, quasi niente di fisso. Il picco è la decodifica del VAE: a
//   2048² senza riquadri `sd-server` si chiude per memoria finita.
// - VAE a riquadri: 1817 MiB a 1536², 3394 MiB a 2048² → circa 860 MiB per
//   megapixel (resta il campionamento).
// Crescono con la grandezza dell'immagine, non con la scheda.

/// Calcolo per megapixel con il VAE intero.
const COMPUTE_PER_MEGAPIXEL: u64 = 2_720 * 1024 * 1024;
/// Calcolo per megapixel con il VAE a riquadri.
const TILED_PER_MEGAPIXEL: u64 = 880 * 1024 * 1024;
/// La parte fissa: il contesto della GPU, più grande con CUDA che con Vulkan
/// (con Vulkan la misura dà quasi zero). I pesi contati dai file sono già un
/// po' di più di quelli in VRAM (il VAE in fp32 viene caricato in fp16).
const COMPUTE_BASE: u64 = 384 * 1024 * 1024;

/// Quanta memoria serve per creare un'immagine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNeed {
    /// VRAM con tutti i file sulla GPU e il VAE intero (il modo più veloce).
    pub gpu_bytes: u64,
    /// VRAM con tutti i file sulla GPU e il VAE a riquadri: stesso risultato,
    /// poco più lento.
    pub tiled_gpu_bytes: u64,
    /// VRAM con i pesi in RAM, portati sulla GPU un pezzo alla volta (il VAE
    /// lavora a riquadri).
    pub offload_gpu_bytes: u64,
    /// RAM che serve in quel caso.
    pub offload_ram_bytes: u64,
}

/// Per ingrandire con ESRGAN: si lavora a riquadri piccoli (128 pixel), la
/// memoria non cresce con l'immagine.
const UPSCALE_COMPUTE: u64 = 1024 * 1024 * 1024;
/// Calcolo video per megapixel e fotogramma latente (fattore temporale ~4×)
/// con VAE intero e con VAE a riquadri (stima da tarare su misure reali).
const VIDEO_COMPUTE_PER_MP_LATENT: u64 = 720 * 1024 * 1024;
const VIDEO_TILED_PER_MP_LATENT: u64 = 260 * 1024 * 1024;

/// La stima per un modello e una grandezza d'immagine (o, per i modelli video,
/// alla durata consigliata dal modello). Le immagini di un lavoro si fanno una
/// dopo l'altra: il numero non conta. I modelli che ricevono l'immagine da
/// modificare come riferimento lavorano su due immagini: il calcolo raddoppia
/// (stima, da tarare con le misure).
pub fn memory_need(model: &ModelSpec, width: u32, height: u32) -> MemoryNeed {
    if let Some(video) = model.video {
        return video_memory_need(model, width, height, video.default_frames);
    }
    let weights = model.download_bytes();
    if model.can(ModelUse::Upscale) {
        let need = weights + UPSCALE_COMPUTE;
        return MemoryNeed {
            gpu_bytes: need,
            tiled_gpu_bytes: need,
            offload_gpu_bytes: need,
            offload_ram_bytes: weights,
        };
    }
    let factor = if model.reference { 2.0 } else { 1.0 };
    let megapixels = f64::from(width) * f64::from(height) / 1_000_000.0 * factor;
    let compute = COMPUTE_BASE + (COMPUTE_PER_MEGAPIXEL as f64 * megapixels) as u64;
    let tiled = COMPUTE_BASE + (TILED_PER_MEGAPIXEL as f64 * megapixels) as u64;
    MemoryNeed {
        gpu_bytes: weights + compute,
        tiled_gpu_bytes: weights + tiled,
        offload_gpu_bytes: model.largest_component() + tiled,
        offload_ram_bytes: weights,
    }
}

/// La stima di memoria per un lavoro video di `(width, height, frames)`:
/// cresce con i megapixel e con i fotogrammi latenti (`frames / 4`), senza
/// limiti fissi legati a un PC in particolare (ADR 0040).
pub fn video_memory_need(model: &ModelSpec, width: u32, height: u32, frames: u32) -> MemoryNeed {
    let weights = model.download_bytes();
    let megapixels = f64::from(width) * f64::from(height) / 1_000_000.0;
    let latent_frames = (f64::from(frames.max(1)) / 4.0).max(1.0);
    let factor = if model.reference { 1.35 } else { 1.0 };
    let scale = megapixels * latent_frames * factor;
    let compute = COMPUTE_BASE + (VIDEO_COMPUTE_PER_MP_LATENT as f64 * scale) as u64;
    let tiled = COMPUTE_BASE + (VIDEO_TILED_PER_MP_LATENT as f64 * scale) as u64;
    MemoryNeed {
        gpu_bytes: weights + compute,
        tiled_gpu_bytes: weights + tiled,
        offload_gpu_bytes: model.largest_component() + tiled,
        offload_ram_bytes: weights,
    }
}

/// Dimensioni arrotondate al multiplo del modello, almeno un multiplo.
pub fn align(value: u32, multiple: u32) -> u32 {
    let multiple = multiple.max(1);
    ((value + multiple / 2) / multiple).max(1) * multiple
}

/// Fotogrammi arrotondati alla forma `step * n + 1` voluta dai modelli video
/// (per Wan: `4n + 1`, minimo 5 fotogrammi).
pub fn align_video_frames(frames: u32, step: u32) -> u32 {
    let step = step.max(1);
    if frames <= step + 1 {
        return step + 1;
    }
    let n = (frames - 1 + step / 2) / step;
    n.max(1) * step + 1
}

// ── Il server ───────────────────────────────────────────────────────────

/// Con che cosa è avviato il server: se cambia, si riavvia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub exe: PathBuf,
    pub models_dir: PathBuf,
    /// I pesi stanno in RAM e vanno sulla GPU un pezzo alla volta.
    pub offload: bool,
    /// Il dispositivo su cui lavorare (`CUDA0`, `Vulkan1`, `CPU`), come lo
    /// elenca `--list-devices`; `None` = lo sceglie il motore.
    pub device: Option<String>,
}

/// Cancella un file quando esce di scena, comunque finisca la funzione.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Un `sd-server` acceso.
pub struct SdServer {
    pub config: ServerConfig,
    port: u16,
    key: String,
    child: Child,
    #[cfg(windows)]
    _job: Option<win32job::Job>,
}

/// Lo stato di un lavoro come lo dà `sd-server`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemoteJob {
    pub status: String,
    #[serde(default)]
    pub progress: Option<RemoteProgress>,
    #[serde(default)]
    pub preview: Option<RemotePreview>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<RemoteError>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemoteProgress {
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub pass: u32,
    #[serde(default)]
    pub completed: Option<u32>,
    #[serde(default)]
    pub total: Option<u32>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemotePreview {
    #[serde(default)]
    pub pass: u32,
    #[serde(default)]
    pub step: u32,
    #[serde(default)]
    pub b64_json: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemoteError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
}

impl RemoteJob {
    pub fn finished(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "failed" | "cancelled")
    }

    /// Le immagini PNG del risultato, decodificate.
    pub fn images(&self) -> Result<Vec<Vec<u8>>> {
        use base64::Engine;
        let images = self
            .result
            .as_ref()
            .and_then(|r| r.get("images"))
            .and_then(|i| i.as_array())
            .ok_or_else(|| Error::msg("sd-server non ha restituito immagini."))?;
        let mut items: Vec<(u64, Vec<u8>)> = Vec::new();
        for item in images {
            let index = item.get("index").and_then(Value::as_u64).unwrap_or(0);
            let data = item
                .get("b64_json")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::msg("sd-server ha restituito un'immagine vuota."))?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| Error::msg(format!("immagine di sd-server non valida: {e}")))?;
            items.push((index, bytes));
        }
        items.sort_by_key(|(index, _)| *index);
        Ok(items.into_iter().map(|(_, bytes)| bytes).collect())
    }

    /// Il video restituito da `/sdcpp/v1/vid_gen` (AVI MJPEG), decodificato.
    pub fn video_bytes(&self) -> Result<Vec<u8>> {
        use base64::Engine;
        let result = self
            .result
            .as_ref()
            .ok_or_else(|| Error::msg("sd-server non ha restituito nessun video."))?;
        let data = result
            .get("b64_json")
            .and_then(Value::as_str)
            .or_else(|| result.pointer("/video/b64_json").and_then(Value::as_str))
            .ok_or_else(|| Error::msg("sd-server ha restituito un video vuoto."))?;
        base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|e| Error::msg(format!("video di sd-server non valido: {e}")))
    }
}

impl SdServer {
    /// Avvia il server e aspetta che risponda.
    pub async fn start(
        http: &reqwest::Client,
        config: ServerConfig,
        tmp_dir: &Path,
        log_path: &Path,
    ) -> Result<SdServer> {
        let port = crate::local::runtime::free_port()?;
        let key = crate::instance::new_token()?;
        if let Some(dir) = log_path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // La chiave passa da un file, letto all'avvio e poi cancellato: tra
        // gli argomenti la vedrebbe chiunque elenchi i processi.
        crate::instance::ensure_private_dir(tmp_dir)?;
        let key_file = tmp_dir.join(format!("sd-server-{port}.key"));
        let _ = std::fs::remove_file(&key_file);
        {
            use std::io::Write;
            let mut kf = crate::instance::create_private_file(&key_file)?;
            kf.write_all(key.as_bytes())?;
        }
        // Si cancella anche se l'avvio viene interrotto a metà (lavoro fermato).
        let _key_guard = RemoveOnDrop(key_file.clone());
        let log = File::create(log_path)?;
        let mut cmd = Command::new(&config.exe);
        cmd.args(server_args(&config, port, &key_file))
            // Le cartelle di lavoro dell'editor DGL (`dgl/`, `output/`)
            // finirebbero accanto al programma: stanno nei file temporanei.
            .current_dir(tmp_dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(crate::local::runtime::CREATE_NO_WINDOW);
        crate::local::runtime::configure_unix_engine(&mut cmd, &config.exe, None);
        let mut child = crate::local::runtime::spawn_engine(cmd)?;
        #[cfg(windows)]
        let job = {
            let mut job = None;
            crate::local::runtime::bind_to_job(&mut job, &child);
            job
        };

        let url = format!("http://127.0.0.1:{port}/sdcpp/v1/models/status");
        let started = Instant::now();
        let outcome = loop {
            if let Some(status) = child.try_wait()? {
                break Err(Error::msg(format!(
                    "sd-server si è chiuso durante l'avvio ({status}).\n{}",
                    crate::whisper::log_tail(log_path, 12)
                )));
            }
            if let Ok(response) = http.get(&url).bearer_auth(&key).send().await
                && response.status().is_success()
            {
                break Ok(());
            }
            if started.elapsed() > START_TIMEOUT {
                let _ = child.kill().await;
                break Err(Error::msg(
                    "sd-server non è partito entro il tempo massimo.",
                ));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        outcome?;
        Ok(SdServer {
            config,
            port,
            key,
            child,
            #[cfg(windows)]
            _job: job,
        })
    }

    /// `true` se il processo è ancora vivo.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// Manda un lavoro di immagini e restituisce il suo identificatore.
    pub async fn submit_image(&self, http: &reqwest::Client, body: &Value) -> Result<String> {
        self.submit_job(http, "/sdcpp/v1/img_gen", body).await
    }

    /// Manda un lavoro video (`/sdcpp/v1/vid_gen`) e restituisce l'id.
    pub async fn submit_video(&self, http: &reqwest::Client, body: &Value) -> Result<String> {
        self.submit_job(http, "/sdcpp/v1/vid_gen", body).await
    }

    async fn submit_job(
        &self,
        http: &reqwest::Client,
        endpoint: &str,
        body: &Value,
    ) -> Result<String> {
        let response = http
            .post(self.url(endpoint))
            .bearer_auth(&self.key)
            .json(body)
            .timeout(Duration::from_secs(60))
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(Error::msg(format!(
                "sd-server ha rifiutato il lavoro ({status}): {}",
                server_message(&text)
            )));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| Error::msg(format!("risposta di sd-server non valida: {e}")))?;
        value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| safe_job_id(id))
            .map(str::to_string)
            .ok_or_else(|| Error::msg("sd-server non ha dato il numero del lavoro."))
    }

    pub async fn job(&self, http: &reqwest::Client, id: &str) -> Result<RemoteJob> {
        let response = http
            .get(self.url(&format!("/sdcpp/v1/jobs/{id}")))
            .bearer_auth(&self.key)
            .timeout(Duration::from_secs(60))
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(Error::msg(format!(
                "sd-server ha risposto {status}: {}",
                server_message(&text)
            )));
        }
        serde_json::from_str(&text)
            .map_err(|e| Error::msg(format!("risposta di sd-server non valida: {e}")))
    }

    pub async fn cancel(&self, http: &reqwest::Client, id: &str) {
        let _ = http
            .post(self.url(&format!("/sdcpp/v1/jobs/{id}/cancel")))
            .bearer_auth(&self.key)
            .timeout(Duration::from_secs(10))
            .send()
            .await;
    }

    /// Dopo una richiesta di interruzione: aspetta che il lavoro finisca
    /// davvero. `false` se non si ferma entro il tempo massimo.
    pub async fn wait_cancelled(&self, http: &reqwest::Client, id: &str) -> bool {
        let started = Instant::now();
        while started.elapsed() < CANCEL_GRACE {
            match self.job(http, id).await {
                Ok(job) if job.finished() => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        false
    }
}

/// Un identificatore di lavoro di `sd-server` da mettere in un indirizzo.
fn safe_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Il messaggio d'errore di una risposta di `sd-server`, breve.
fn server_message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let text = parsed
        .as_ref()
        .and_then(|v| v.get("error"))
        .and_then(|e| {
            e.as_str()
                .map(str::to_string)
                .or_else(|| e.get("message").and_then(Value::as_str).map(str::to_string))
        })
        .unwrap_or_else(|| body.to_string());
    text.chars().take(300).collect()
}

/// Gli argomenti di `sd-server`.
fn server_args(config: &ServerConfig, port: u16, key_file: &Path) -> Vec<String> {
    let mut args = vec![
        "--listen-ip".into(),
        "127.0.0.1".into(),
        "--listen-port".into(),
        port.to_string(),
        "--api-key-file".into(),
        key_file.to_string_lossy().into_owned(),
        "--model-dir".into(),
        config.models_dir.to_string_lossy().into_owned(),
        // Niente anteprime dei file su richiesta: l'app non le usa.
        "--no-media-view".into(),
        // Lavori pochi e uno alla volta: la coda è quella dell'app.
        "--max-pending-jobs".into(),
        "4".into(),
    ];
    if config.offload {
        args.push("--offload-to-cpu".into());
    }
    if let Some(device) = &config.device {
        args.extend(["--backend".into(), device.clone()]);
    }
    args
}

/// Un dispositivo su cui `sd-server` sa lavorare.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Il nome da passare a `--backend` (`CUDA0`, `Vulkan0`, `CPU`).
    pub name: String,
    /// Il nome della scheda o del processore.
    pub description: String,
}

/// I dispositivi che il motore vede (`sd-server --list-devices`, una riga
/// `nome<TAB>descrizione` ciascuno, mescolate ai messaggi di caricamento).
pub async fn list_devices(exe: &Path) -> Result<Vec<Device>> {
    let mut cmd = Command::new(exe);
    cmd.arg("--list-devices")
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(crate::local::runtime::CREATE_NO_WINDOW);
    crate::local::runtime::configure_unix_engine(&mut cmd, exe, None);
    let child = crate::local::runtime::spawn_engine(cmd)?;
    let output = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| Error::msg("sd-server non ha elencato i dispositivi in tempo."))??;
    Ok(parse_devices(&String::from_utf8_lossy(&output.stdout)))
}

pub fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .filter_map(|line| {
            let (name, description) = line.trim_end().split_once('\t')?;
            let valid = !name.is_empty()
                && name.len() <= 32
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            valid.then(|| Device {
                name: name.to_string(),
                description: description.trim().to_string(),
            })
        })
        .collect()
}

// ── Ingrandire ──────────────────────────────────────────────────────────

/// Ingrandisce `input` ×4 con un modello ESRGAN usando `sd-cli -M upscale`
/// e scrive il PNG in `output`. L'avanzamento (riquadri fatti e totali) si
/// legge dalla barra che `sd-cli` scrive. Restituisce `false` se è stato
/// interrotto.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn upscale(
    cli: &Path,
    model: &Path,
    input: &Path,
    output: &Path,
    device: Option<&str>,
    log_path: &Path,
    cancel: &crate::transcription::Cancel,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<bool> {
    use tokio::io::AsyncReadExt;
    if let Some(dir) = log_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut log = File::create(log_path)?;
    let mut cmd = Command::new(cli);
    cmd.args(["-M", "upscale", "--upscale-model"])
        .arg(model)
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(output);
    if let Some(device) = device {
        cmd.args(["--backend", device]);
    }
    cmd.current_dir(cli.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(log.try_clone()?)
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(crate::local::runtime::CREATE_NO_WINDOW);
    crate::local::runtime::configure_unix_engine(&mut cmd, cli, None);
    let mut child = crate::local::runtime::spawn_engine(cmd)?;
    #[cfg(windows)]
    let _job = {
        let mut job = None;
        crate::local::runtime::bind_to_job(&mut job, &child);
        job
    };
    let mut stdout = child.stdout.take().expect("stdout richiesto");
    let mut buffer = [0u8; 4096];
    let mut pending = String::new();
    loop {
        let read = tokio::select! {
            read = stdout.read(&mut buffer) => read?,
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Ok(false);
            }
        };
        if read == 0 {
            break;
        }
        {
            use std::io::Write;
            let _ = log.write_all(&buffer[..read]);
        }
        pending.push_str(&String::from_utf8_lossy(&buffer[..read]));
        // La barra riscrive la riga con \r: conta l'ultimo pezzo completo.
        while let Some(at) = pending.find(['\r', '\n']) {
            if let Some((done, total)) = parse_tiles(&pending[..at]) {
                on_progress(done, total);
            }
            pending.drain(..=at);
        }
    }
    let status = child.wait().await?;
    if !status.success() || !output.is_file() {
        return Err(Error::msg(format!(
            "sd-cli non ha ingrandito l'immagine ({status}).\n{}",
            crate::whisper::log_tail(log_path, 8)
        )));
    }
    Ok(true)
}

/// "`|=====>   | 3/9 - 3.03it/s`" → (3, 9).
fn parse_tiles(line: &str) -> Option<(u32, u32)> {
    let after_bar = line.rsplit_once('|')?.1.trim();
    let (fraction, _) = after_bar.split_once(' ').unwrap_or((after_bar, ""));
    let (done, total) = fraction.split_once('/')?;
    Some((done.trim().parse().ok()?, total.trim().parse().ok()?))
}

/// Ciò che si chiede per un'immagine.
#[derive(Debug, Clone)]
pub struct ImageRequest<'a> {
    pub model: &'a ModelSpec,
    pub prompt: &'a str,
    pub negative_prompt: &'a str,
    pub width: u32,
    pub height: u32,
    pub count: u32,
    pub seed: i64,
    pub steps: u32,
    pub cfg: f32,
    /// L'immagine di partenza (PNG o JPEG) e quanto può cambiarla (0-1).
    pub init_image: Option<(&'a [u8], f32)>,
    /// Il VAE a riquadri: meno memoria, un po' più lento.
    pub vae_tiling: bool,
    /// Le immagini di riferimento (modifica a parole), PNG o JPEG.
    pub ref_images: Vec<&'a [u8]>,
    /// La maschera (PNG a un canale, stessa misura): bianco = da rifare.
    pub mask: Option<&'a [u8]>,
    /// I LoRA: identificatore nella cartella `loras` e peso.
    pub loras: &'a [(String, f32)],
}

/// Il corpo di `POST /sdcpp/v1/img_gen`. I metadati nei PNG li scrive l'app:
/// quelli di `sd-server` contengono i percorsi dei file del PC.
pub fn image_body(request: &ImageRequest<'_>) -> Value {
    use base64::Engine;
    let models: serde_json::Map<String, Value> = request
        .model
        .slots
        .iter()
        .map(|s| (s.slot.clone(), Value::String(s.file_id.clone())))
        .collect();
    let mut body = json!({
        "prompt": request.prompt,
        "negative_prompt": request.negative_prompt,
        "width": request.width,
        "height": request.height,
        "seed": request.seed,
        "batch_count": request.count,
        "embed_image_metadata": false,
        "preview": "proj",
        "preview_interval": 1,
        "output_format": "png",
        "sample_params": {
            "sample_steps": request.steps,
            "guidance": { "txt_cfg": request.cfg },
        },
        "vae_tiling_params": { "enabled": request.vae_tiling },
        "model": { "recipe": request.model.recipe, "models": models },
    });
    let b64 = |bytes: &[u8]| Value::String(base64::engine::general_purpose::STANDARD.encode(bytes));
    if let Some((image, strength)) = request.init_image {
        body["init_image"] = b64(image);
        body["strength"] = json!(strength.clamp(0.0, 1.0));
    }
    if !request.ref_images.is_empty() {
        body["ref_images"] = Value::Array(request.ref_images.iter().map(|i| b64(i)).collect());
    }
    if let Some(mask) = request.mask {
        body["mask_image"] = b64(mask);
    }
    if !request.loras.is_empty() {
        body["lora"] = Value::Array(
            request
                .loras
                .iter()
                .map(|(path, weight)| json!({ "path": path, "multiplier": weight, "is_high_noise": false }))
                .collect(),
        );
    }
    body
}

/// Ciò che si chiede per un video locale (`POST /sdcpp/v1/vid_gen`).
#[derive(Debug, Clone)]
pub struct VideoRequest<'a> {
    pub model: &'a ModelSpec,
    pub prompt: &'a str,
    pub negative_prompt: &'a str,
    pub width: u32,
    pub height: u32,
    pub video_frames: u32,
    pub fps: u32,
    pub seed: i64,
    pub steps: u32,
    pub cfg: f32,
    pub vae_tiling: bool,
    /// Primo fotogramma facoltativo (PNG o JPEG) e quanto cambiarlo (0-1).
    pub init_image: Option<(&'a [u8], f32)>,
    /// Ultimo fotogramma facoltativo (PNG o JPEG) per interpolazione.
    pub end_image: Option<&'a [u8]>,
    /// Fotogrammi di controllo per Wan VACE (PNG).
    pub control_frames: Vec<&'a [u8]>,
    /// Forza del condizionamento VACE (0-2, tipicamente 0.85–1.0).
    pub vace_strength: Option<f32>,
    pub loras: &'a [(String, f32)],
}

/// Il corpo di `POST /sdcpp/v1/vid_gen`. Chiede AVI MJPEG (nativo in
/// `sd-server`, senza ffmpeg), che il nucleo converte poi in MP4 H.264.
pub fn video_body(request: &VideoRequest<'_>) -> Value {
    use base64::Engine;
    let models: serde_json::Map<String, Value> = request
        .model
        .slots
        .iter()
        .map(|s| (s.slot.clone(), Value::String(s.file_id.clone())))
        .collect();
    let mut body = json!({
        "prompt": request.prompt,
        "negative_prompt": request.negative_prompt,
        "width": request.width,
        "height": request.height,
        "video_frames": request.video_frames,
        "fps": request.fps,
        "seed": request.seed,
        "preview": "proj",
        "preview_interval": 1,
        "output_format": "avi",
        "sample_params": {
            "sample_steps": request.steps,
            "guidance": { "txt_cfg": request.cfg },
        },
        "vae_tiling_params": { "enabled": request.vae_tiling },
        "model": { "recipe": request.model.recipe, "models": models },
    });
    let b64 = |bytes: &[u8]| Value::String(base64::engine::general_purpose::STANDARD.encode(bytes));
    if let Some((image, strength)) = request.init_image {
        body["init_image"] = b64(image);
        body["strength"] = json!(strength.clamp(0.0, 1.0));
    }
    if let Some(end) = request.end_image {
        body["end_image"] = b64(end);
    }
    if !request.control_frames.is_empty() {
        body["control_frames"] =
            Value::Array(request.control_frames.iter().map(|f| b64(f)).collect());
    }
    if let Some(vace) = request.vace_strength {
        body["vace_strength"] = json!(vace.clamp(0.0, 2.0));
    }
    if !request.loras.is_empty() {
        body["lora"] = Value::Array(
            request
                .loras
                .iter()
                .map(|(path, weight)| json!({ "path": path, "multiplier": weight, "is_high_noise": false }))
                .collect(),
        );
    }
    body
}

// ── PNG ─────────────────────────────────────────────────────────────────

/// Larghezza e altezza di un PNG, dall'intestazione.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// Aggiunge al PNG un blocco di testo UTF-8 (`iTXt`) dopo l'intestazione, come
/// fanno gli altri programmi per descrizione e impostazioni ("parameters").
pub fn png_with_text(png: &[u8], keyword: &str, text: &str) -> Result<Vec<u8>> {
    const IEND: &[u8] = b"\x00\x00\x00\x00IEND\xaeB`\x82";
    if png_size(png).is_none()
        || png[8..12] != [0, 0, 0, 13]
        || png.len() < 33 + IEND.len()
        || !png.ends_with(IEND)
    {
        return Err(Error::msg("sd-server ha restituito un PNG non valido."));
    }
    let mut data = Vec::with_capacity(keyword.len() + text.len() + 5);
    data.extend_from_slice(keyword.as_bytes());
    // Separatore, nessuna compressione, lingua e parola chiave tradotta vuote.
    data.extend_from_slice(&[0, 0, 0, 0, 0]);
    data.extend_from_slice(text.as_bytes());
    let mut chunk = Vec::with_capacity(data.len() + 12);
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = chunk.len();
    chunk.extend_from_slice(b"iTXt");
    chunk.extend_from_slice(&data);
    let crc = crc32(&chunk[start..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    // Subito dopo IHDR (firma 8 + blocco 25 byte): chi legge solo l'inizio
    // del file, fino ai dati dell'immagine, trova lo stesso il testo.
    const AFTER_IHDR: usize = 33;
    let mut out = Vec::with_capacity(png.len() + chunk.len());
    out.extend_from_slice(&png[..AFTER_IHDR]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&png[AFTER_IHDR..]);
    Ok(out)
}

/// Il CRC-32 dei blocchi PNG (lo stesso di zip).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Una miniatura PNG: il lato più lungo diventa `max_side` (media dei pixel).
pub fn thumbnail(png_bytes: &[u8], max_side: u32) -> Result<Vec<u8>> {
    let invalid = |e: &dyn std::fmt::Display| Error::msg(format!("immagine non leggibile: {e}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().map_err(|e| invalid(&e))?;
    let (hdr_w, hdr_h) = (reader.info().width, reader.info().height);
    if hdr_w == 0 || hdr_h == 0 || hdr_w > crate::picture::MAX_SIDE || hdr_h > crate::picture::MAX_SIDE {
        return Err(Error::msg("dimensioni dell'immagine non valide o troppo grandi"));
    }
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| Error::msg("immagine troppo grande"))?
    ];
    let info = reader.next_frame(&mut buffer).map_err(|e| invalid(&e))?;
    let channels: usize = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(Error::msg("immagine a colori indicizzati")),
    };
    let (width, height) = (info.width, info.height);
    let scale = (f64::from(max_side) / f64::from(width.max(height))).min(1.0);
    let out_w = ((f64::from(width) * scale).round() as u32).max(1);
    let out_h = ((f64::from(height) * scale).round() as u32).max(1);
    let mut out = vec![0u8; (out_w as usize) * (out_h as usize) * 3];
    for y in 0..out_h {
        let y0 = ((u64::from(y) * u64::from(height)) / u64::from(out_h)) as u32;
        let y1 = (((u64::from(y + 1) * u64::from(height)) / u64::from(out_h)) as u32).max(y0 + 1);
        for x in 0..out_w {
            let x0 = ((u64::from(x) * u64::from(width)) / u64::from(out_w)) as u32;
            let x1 = (((u64::from(x + 1) * u64::from(width)) / u64::from(out_w)) as u32).max(x0 + 1);
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let at = ((sy as usize) * (width as usize) + (sx as usize)) * channels;
                    let px = &buffer[at..at + channels];
                    let rgb = if channels >= 3 {
                        [px[0], px[1], px[2]]
                    } else {
                        [px[0], px[0], px[0]]
                    };
                    for c in 0..3 {
                        sum[c] += u32::from(rgb[c]);
                    }
                    n += 1;
                }
            }
            let at = ((y * out_w + x) * 3) as usize;
            for c in 0..3 {
                out[at + c] = (sum[c] / n.max(1)) as u8;
            }
        }
    }
    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, out_w, out_h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| invalid(&e))?;
        writer.write_image_data(&out).map_err(|e| invalid(&e))?;
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varianti_e_catalogo_coerenti() {
        for variant in SdVariant::ALL {
            for file in variant.files() {
                assert!(file.name.ends_with(".zip"));
                assert_eq!(file.sha256.len(), 64);
            }
            assert_eq!(SdVariant::from_dir_name(&variant.dir_name()), Some(variant));
            assert_eq!(build_of(&variant.dir_name()), SD_CPP_BUILD);
        }
        assert_eq!(build_number(SD_CPP_BUILD), Some(1185));
        assert_eq!(build_number("master-1190-abc1234-cuda"), Some(1190));
        assert_eq!(build_number("b1185"), None);
        let mut ids = std::collections::HashSet::new();
        for model in CATALOG {
            assert!(ids.insert(model.id), "{} doppio", model.id);
            assert_eq!(catalog_model(model.id).map(|m| m.id), Some(model.id));
            assert!(model.steps > 0 && model.size_multiple > 0);
            for (_, component) in model.slots {
                assert_eq!(component.sha256.len(), 64);
                assert!(!component.file.contains(['/', '\\']));
            }
        }
        // Un nome di file sul disco corrisponde sempre allo stesso file.
        let components = all_components();
        for a in &components {
            for b in &components {
                if a.file == b.file && a.category == b.category {
                    assert_eq!(a.sha256, b.sha256);
                }
            }
        }
        // Il VAE di FLUX è in comune: si scarica una volta sola.
        assert_eq!(
            components
                .iter()
                .filter(|c| c.file == "ae.safetensors")
                .count(),
            1
        );
    }

    #[test]
    fn archivi_di_una_release_piu_recente() {
        use crate::local::update::ReleaseFile;
        let file = |name: &str| ReleaseFile {
            name: name.into(),
            size: 1,
            sha256: "a".repeat(64),
        };
        let files = vec![
            file("sd-master-abc1234-bin-win-cuda12-x64.zip"),
            file("cudart-sd-bin-win-cu12-x64.zip"),
            file("sd-master-abc1234-bin-win-vulkan-x64.zip"),
            file("sd-master-abc1234-bin-Linux-Ubuntu-24.04-x86_64-vulkan.zip"),
        ];
        let tag = "master-1200-abc1234";
        #[cfg(target_os = "linux")]
        {
            assert!(SdVariant::Cuda.release_files(tag, &files).is_none());
            assert!(SdVariant::Vulkan.release_files(tag, &files).is_some());
            assert!(SdVariant::Cpu.release_files(tag, &files).is_none());
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(
                SdVariant::Cuda.release_files(tag, &files).map(|f| f.len()),
                Some(2)
            );
            assert!(SdVariant::Vulkan.release_files(tag, &files).is_some());
            assert!(SdVariant::Cpu.release_files(tag, &files).is_none());
        }
    }

    #[test]
    fn la_memoria_cresce_con_l_immagine_e_l_offload_ne_usa_meno() {
        let model = &catalog_model("z-image-turbo-q4_k").unwrap().spec();
        let small = memory_need(model, 512, 512);
        let big = memory_need(model, 2048, 2048);
        assert!(big.gpu_bytes > small.gpu_bytes);
        assert!(small.offload_gpu_bytes < small.gpu_bytes);
        assert_eq!(small.offload_ram_bytes, model.download_bytes());
        // Le misure vere (picco oltre la VRAM di partenza, RTX 3060, Vulkan):
        // la stima non resta sotto e non esagera di più di 1 GiB.
        const MIB: u64 = 1024 * 1024;
        let close = |side: u32, estimate: u64, measured: u64| {
            assert!(estimate >= measured, "{side}: {estimate} < {measured}");
            assert!(
                estimate - measured < 1024 * MIB,
                "{side}: {estimate} vs {measured}"
            );
        };
        for (side, measured) in [(512, 6822 * MIB), (1024, 8961 * MIB)] {
            close(side, memory_need(model, side, side).gpu_bytes, measured);
        }
        for (side, measured) in [(1536, 8038 * MIB), (2048, 9615 * MIB)] {
            let need = memory_need(model, side, side);
            close(side, need.tiled_gpu_bytes, measured);
            assert!(need.tiled_gpu_bytes < need.gpu_bytes);
        }
        assert_eq!(align(1000, 16), 1008);
        assert_eq!(align(3, 64), 64);
        // Chi riceve l'immagine come riferimento lavora su due immagini.
        let edit = &catalog_model("flux1-kontext-dev-q4_k_m").unwrap().spec();
        let create = &catalog_model("flux1-schnell-q4_k").unwrap().spec();
        let compute = |m: &ModelSpec| memory_need(m, 1024, 1024).gpu_bytes - m.download_bytes();
        assert!(compute(edit) > compute(create) * 3 / 2);
        // ESRGAN lavora a riquadri: la misura non conta.
        let esrgan = &catalog_model("realesrgan-x4plus").unwrap().spec();
        assert_eq!(
            memory_need(esrgan, 512, 512),
            memory_need(esrgan, 4096, 4096)
        );
    }

    #[test]
    fn avanzamento_di_sd_cli() {
        assert_eq!(
            parse_tiles("  |=====>      | 3/9 - 3.03it/s - ETA 00:08\u{1b}[K"),
            Some((3, 9))
        );
        assert_eq!(parse_tiles("  |==========| 9/9 - 3.04it/s"), Some((9, 9)));
        assert_eq!(parse_tiles("[I] upscaling from (256 x 256)"), None);
    }

    #[test]
    fn il_corpo_del_lavoro_sceglie_i_file_per_slot() {
        let model = &catalog_model("flux1-schnell-q4_k").unwrap().spec();
        let body = image_body(&ImageRequest {
            model,
            prompt: "un pino",
            negative_prompt: "",
            width: 1024,
            height: 768,
            count: 2,
            seed: 42,
            steps: 4,
            cfg: 1.0,
            init_image: None,
            vae_tiling: false,
            ref_images: Vec::new(),
            mask: None,
            loras: &[],
        });
        assert_eq!(body["model"]["recipe"], "flux1-schnell");
        assert_eq!(
            body["model"]["models"]["t5xxl"],
            "text_encoders/t5-v1_1-xxl-encoder-Q4_K_M.gguf"
        );
        assert_eq!(body["embed_image_metadata"], false);
        assert_eq!(body["batch_count"], 2);
        assert!(body.get("init_image").is_none());
        let body = image_body(&ImageRequest {
            init_image: Some((b"png", 1.5)),
            ..ImageRequest {
                model,
                prompt: "",
                negative_prompt: "",
                width: 64,
                height: 64,
                count: 1,
                seed: 1,
                steps: 1,
                cfg: 1.0,
                init_image: None,
                vae_tiling: true,
                ref_images: vec![b"ref"],
                mask: Some(b"mask"),
                loras: &[("pino.safetensors".to_string(), 0.8)],
            }
        });
        assert_eq!(body["strength"], 1.0);
        assert_eq!(body["vae_tiling_params"]["enabled"], true);
        assert_eq!(body["ref_images"][0], "cmVm");
        assert_eq!(body["mask_image"], "bWFzaw==");
        assert_eq!(body["lora"][0]["path"], "pino.safetensors");
        assert_eq!(body["lora"][0]["multiplier"], 0.800000011920929);
    }

    #[test]
    fn la_chiave_non_finisce_tra_gli_argomenti() {
        let config = ServerConfig {
            exe: PathBuf::from("sd-server.exe"),
            models_dir: PathBuf::from("m"),
            offload: true,
            device: Some("CUDA1".into()),
        };
        let args = server_args(&config, 1234, Path::new("k.key"));
        let at = args.iter().position(|a| a == "--api-key-file").unwrap();
        assert_eq!(args[at + 1], "k.key");
        assert!(!args.iter().any(|a| a == "--api-key"));
        assert!(args.contains(&"--offload-to-cpu".to_string()));
        assert_eq!(
            args[args.iter().position(|a| a == "--listen-ip").unwrap() + 1],
            "127.0.0.1"
        );
        assert!(!safe_job_id("../x") && safe_job_id("job_01HTX"));
        let at = args.iter().position(|a| a == "--backend").unwrap();
        assert_eq!(args[at + 1], "CUDA1");
        // Come lo stampa la build master-1185 con Vulkan.
        let devices = parse_devices(
            "ggml_vulkan: Found 1 Vulkan devices:\nload_backend: loaded Vulkan backend from C:\\x\\ggml-vulkan.dll\nVulkan0\tNVIDIA GeForce RTX 3060\nCPU\tIntel(R) Core(TM) i5-14400F\n",
        );
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "Vulkan0");
        assert_eq!(devices[1].description, "Intel(R) Core(TM) i5-14400F");
    }

    #[test]
    fn testo_e_miniatura_nei_png() {
        // Un PNG 4×2 rosso.
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 4, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255, 0, 0].repeat(8)).unwrap();
        }
        assert_eq!(png_size(&png_bytes), Some((4, 2)));
        let tagged = png_with_text(&png_bytes, "parameters", "un pino è verde").unwrap();
        // La libreria png rilegge il blocco: il CRC è giusto.
        let decoder = png::Decoder::new(std::io::Cursor::new(&tagged));
        let reader = decoder.read_info().unwrap();
        let texts = &reader.info().utf8_text;
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].keyword, "parameters");
        assert_eq!(texts[0].get_text().unwrap(), "un pino è verde");
        assert!(png_with_text(b"non png", "a", "b").is_err());

        let thumb = thumbnail(&png_bytes, 2).unwrap();
        assert_eq!(png_size(&thumb), Some((2, 1)));
    }

    #[test]
    fn catalogo_video_e_corpo_vid_gen() {
        let m5b = catalog_model("wan22-ti2v-5b-q4_k_m").unwrap().spec();
        assert!(m5b.can(ModelUse::CreateVideo));
        let v = m5b.video.expect("parametri video");
        assert_eq!((v.width, v.height, v.fps), (832, 480, 24));
        assert!(v.init_image && v.end_image);

        let m14b = catalog_model("wan22-t2v-a14b-q4_k_m").unwrap().spec();
        assert!(
            m14b.slots
                .iter()
                .any(|s| s.slot == "high_noise_diffusion_model")
        );
        assert!(
            video_memory_need(&m5b, 832, 480, 81).gpu_bytes
                > video_memory_need(&m5b, 832, 480, 25).gpu_bytes
        );
        assert_eq!(align_video_frames(1, 4), 5);
        assert_eq!(align_video_frames(48, 4), 49);
        assert_eq!(align_video_frames(50, 4), 49);
        assert_eq!(align_video_frames(80, 4), 81);

        let body = video_body(&VideoRequest {
            model: &m5b,
            prompt: "onde sulla spiaggia",
            negative_prompt: "sfocato",
            width: 832,
            height: 480,
            video_frames: 49,
            fps: 24,
            seed: 7,
            steps: 20,
            cfg: 5.0,
            vae_tiling: true,
            init_image: Some((b"start", 0.8)),
            end_image: Some(b"end"),
            control_frames: Vec::new(),
            vace_strength: None,
            loras: &[],
        });
        assert_eq!(body["model"]["recipe"], "wan22-ti2v-5b");
        assert_eq!(body["video_frames"], 49);
        assert_eq!(body["fps"], 24);
        assert_eq!(body["output_format"], "avi");
        assert_eq!(body["init_image"], "c3RhcnQ=");
        assert_eq!(body["end_image"], "ZW5k");
        assert!(body.get("control_frames").is_none());

        let vace = catalog_model("wan21-vace-1.3b-q4_k_m").unwrap().spec();
        assert!(vace.can(ModelUse::EditVideo));
        assert!(vace.can_extend_video());
        assert!(m5b.can_extend_video());
        assert!(!m14b.can_extend_video());
        let vace_body = video_body(&VideoRequest {
            model: &vace,
            prompt: "stile acquerello",
            negative_prompt: "",
            width: 832,
            height: 480,
            video_frames: 17,
            fps: 16,
            seed: 9,
            steps: 20,
            cfg: 5.0,
            vae_tiling: true,
            init_image: None,
            end_image: None,
            control_frames: vec![b"f1", b"f2"],
            vace_strength: Some(0.85),
            loras: &[],
        });
        assert_eq!(vace_body["model"]["recipe"], "wan21-vace");
        assert_eq!(vace_body["control_frames"][0], "ZjE=");
        assert_eq!(vace_body["control_frames"][1], "ZjI=");
        assert!((vace_body["vace_strength"].as_f64().unwrap() - 0.85).abs() < 1e-4);

        let job = RemoteJob {
            status: "completed".into(),
            result: Some(json!({ "b64_json": "UklGRg==", "output_format": "avi" })),
            ..Default::default()
        };
        assert_eq!(job.video_bytes().unwrap(), b"RIFF");
    }
}
