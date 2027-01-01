//! whisper.cpp, il motore della trascrizione dei file audio (ADR 0031).
//!
//! Si installa come llama.cpp: una build fissata qui, archivi con dimensione
//! e impronta scritte nel codice, una cartella per variante in
//! `bin/whisper.cpp`. `whisper-server` parte solo quando serve una
//! trascrizione, su una porta libera di 127.0.0.1, e si chiude dopo qualche
//! minuto senza lavoro.
//!
//! `whisper-server` non ha una chiave d'accesso come `llama-server`: al suo
//! posto ogni avvio sceglie un segreto casuale come inizio di tutti gli
//! indirizzi (`--request-path`). Senza, qualunque programma o pagina web sul
//! computer potrebbe usarlo (risponde con `Access-Control-Allow-Origin: *`).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::process::{Child, Command};

use crate::error::{Error, Result};
use crate::local::install::EngineFile;

/// La build di whisper.cpp che l'app installa (release del 20-11-2026).
pub const WHISPER_CPP_BUILD: &str = "b5907";
const RELEASE_URL: &str = "https://github.com/ggml-org/whisper.cpp/releases/download";
/// Il repository dei modelli su Hugging Face.
pub const MODELS_REPO: &str = "ggerganov/whisper.cpp";
/// Tempo massimo di attesa perché il server abbia caricato il modello.
const START_TIMEOUT: Duration = Duration::from_secs(300);
/// Tempo massimo per trascrivere un pezzo (10 minuti di audio, sulla CPU).
const INFERENCE_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// Tempo massimo di `parakeet-cli` per un pezzo: 10 minuti di audio si
/// trascrivono in circa un minuto sul processore (i5-14400F), quindi c'è
/// margine anche per PC molto più lenti; oltre, il programma è bloccato.
const PARAKEET_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[cfg(windows)]
const SERVER_EXE: &str = "whisper-server.exe";
#[cfg(not(windows))]
const SERVER_EXE: &str = "whisper-server";

/// Versione di whisper.cpp. Non c'è una build Vulkan per Windows: chi ha una
/// GPU AMD o Intel trascrive sulla CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WhisperVariant {
    /// GPU NVIDIA; sa lavorare anche sulla CPU.
    Cuda,
    /// Solo processore (con OpenBLAS).
    Cpu,
}

impl WhisperVariant {
    pub const ALL: [WhisperVariant; 2] = [WhisperVariant::Cuda, WhisperVariant::Cpu];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Cpu => "cpu",
        }
    }

    pub fn from_dir_name(name: &str) -> Option<Self> {
        let (_, id) = name.rsplit_once('-')?;
        Self::ALL.into_iter().find(|v| v.id() == id)
    }

    /// Gli archivi della variante per la piattaforma corrente (Windows x64 o
    /// Linux x64), con le impronte pubblicate nella release.
    pub fn files(self) -> &'static [EngineFile] {
        #[cfg(target_os = "linux")]
        {
            match self {
                // whisper.cpp non pubblica una build CUDA per Linux.
                Self::Cuda => &[],
                Self::Cpu => &[EngineFile {
                    name: "whisper-bin-ubuntu-x64.tar.gz",
                    size: 10_413_708,
                    sha256: "a6199027fe5b4239c84171d2bca4c0ff44ec86a515494d5a39b237b212d429bd",
                }],
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            match self {
                // Contiene anche le librerie CUDA 12.4 di NVIDIA.
                Self::Cuda => &[EngineFile {
                    name: "whisper-bin-win-cuda-12.4.0-x64.zip",
                    size: 735_571_214,
                    sha256: "34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039",
                }],
                Self::Cpu => &[EngineFile {
                    name: "whisper-blas-bin-x64.zip",
                    size: 21_955_392,
                    sha256: "98a4691eb23a3a2afe91b0773bea5b2b4bcd5e7432a49e588724e84268711f11",
                }],
            }
        }
    }

    pub fn download_bytes(self) -> u64 {
        self.files().iter().map(|f| f.size).sum()
    }

    pub fn dir_name(self) -> String {
        format!("{WHISPER_CPP_BUILD}-{}", self.id())
    }

    pub fn release_url() -> String {
        format!("{RELEASE_URL}/{WHISPER_CPP_BUILD}")
    }
}

/// Cartella delle versioni di whisper.cpp installate.
pub fn bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin").join("whisper.cpp")
}

/// Cartella dei modelli scaricati dall'app.
pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join("whisper")
}

/// Una versione di whisper.cpp installata.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledWhisper {
    pub dir_name: String,
    pub variant: Option<WhisperVariant>,
    #[serde(skip)]
    pub exe: PathBuf,
}

/// Le versioni installate, in ordine di nome (quindi di build).
pub fn installed(data_dir: &Path) -> Vec<InstalledWhisper> {
    let mut found: Vec<InstalledWhisper> = std::fs::read_dir(bin_dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            if dir_name.ends_with(".tmp") || dir_name.starts_with('_') {
                return None;
            }
            // Gli archivi ufficiali mettono tutto in `Release/` (Windows) o in
            // una sottocartella con il nome dell'archivio (Linux).
            let exe = crate::local::runtime::find_exe_in_dir(&entry.path(), SERVER_EXE)?;
            Some(InstalledWhisper {
                variant: WhisperVariant::from_dir_name(&dir_name),
                dir_name,
                exe,
            })
        })
        .collect();
    found.sort_by(|a, b| a.dir_name.cmp(&b.dir_name));
    found
}

/// La versione da usare: la più recente della variante preferita, altrimenti
/// CUDA, poi la CPU, poi qualunque.
pub fn find(data_dir: &Path, preferred: Option<WhisperVariant>) -> Option<InstalledWhisper> {
    let all = installed(data_dir);
    let newest = |v: WhisperVariant| all.iter().rev().find(|e| e.variant == Some(v));
    preferred
        .and_then(newest)
        .or_else(|| WhisperVariant::ALL.into_iter().find_map(newest))
        .or_else(|| all.last())
        .cloned()
}

// ── Modelli ─────────────────────────────────────────────────────────────

/// Con quale programma di whisper.cpp si usa un modello (ADR 0034).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelEngine {
    /// `whisper-server`: 99 lingue; traduce, se il modello lo sa fare.
    Whisper,
    /// `parakeet-cli` (Parakeet TDT di NVIDIA): 25 lingue europee, non traduce.
    Parakeet,
}

/// Un modello che l'app sa scaricare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogModel {
    pub id: &'static str,
    /// Il repository su Hugging Face.
    pub repo: &'static str,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub engine: ModelEngine,
    /// Sa tradurre in inglese (i turbo e Parakeet no).
    pub translates: bool,
}

const fn whisper_model(
    id: &'static str,
    file: &'static str,
    size: u64,
    sha256: &'static str,
    translates: bool,
) -> CatalogModel {
    CatalogModel {
        id,
        repo: MODELS_REPO,
        file,
        size,
        sha256,
        engine: ModelEngine::Whisper,
        translates,
    }
}

/// I modelli proposti (ADR 0034). Dimensioni e impronte dall'API di Hugging
/// Face (29-11-2026).
pub const CATALOG: &[CatalogModel] = &[
    whisper_model(
        "large-v3-turbo",
        "ggml-large-v3-turbo.bin",
        1_624_555_275,
        "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
        false,
    ),
    whisper_model(
        "large-v3-turbo-q8_0",
        "ggml-large-v3-turbo-q8_0.bin",
        874_188_075,
        "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
        false,
    ),
    whisper_model(
        "large-v3-turbo-q5_0",
        "ggml-large-v3-turbo-q5_0.bin",
        574_041_195,
        "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        false,
    ),
    CatalogModel {
        id: "parakeet-tdt-0.6b-v3",
        repo: PARAKEET_REPO,
        file: "ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
        size: 668_757_119,
        sha256: "4d64e9e96c2792186d072fde0034df0ad670cf680a2f53069052ead827fd600e",
        engine: ModelEngine::Parakeet,
        translates: false,
    },
    whisper_model(
        "large-v3",
        "ggml-large-v3.bin",
        3_095_033_483,
        "64d182b440b98d5203c4f9bd541544d84c605196c4f7b845dfa11fb23594d1e2",
        true,
    ),
    whisper_model(
        "large-v3-q5_0",
        "ggml-large-v3-q5_0.bin",
        1_081_140_203,
        "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
        true,
    ),
    whisper_model(
        "medium",
        "ggml-medium.bin",
        1_533_763_059,
        "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208",
        true,
    ),
    whisper_model(
        "medium-q5_0",
        "ggml-medium-q5_0.bin",
        539_212_467,
        "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
        true,
    ),
    whisper_model(
        "small",
        "ggml-small.bin",
        487_601_967,
        "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        true,
    ),
    whisper_model(
        "small-q5_1",
        "ggml-small-q5_1.bin",
        190_085_487,
        "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        true,
    ),
];

/// Il repository dei modelli Parakeet per whisper.cpp.
pub const PARAKEET_REPO: &str = "ggml-org/parakeet-GGUF";

/// Il modello del filtro VAD (Silero), che toglie le parti senza voce.
pub const VAD_MODEL: CatalogModel = CatalogModel {
    id: "vad",
    repo: "ggml-org/whisper-vad",
    file: "ggml-silero-v6.2.0.bin",
    size: 885_098,
    sha256: "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987",
    engine: ModelEngine::Whisper,
    translates: false,
};

pub fn catalog_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG
        .iter()
        .chain(std::iter::once(&VAD_MODEL))
        .find(|m| m.id == id)
}

/// Il modello del catalogo da proporre per i file (ADR 0034). Misurato il
/// 29-11-2026 su 11 minuti di parlato italiano: Parakeet q8_0 in 60 s sul
/// processore e 12 s sulla RTX 3060; turbo-q5_0 in 34 s sulla GPU e, sul
/// processore, a 1,5 volte il tempo reale (circa 7 minuti), con
/// la stessa qualità, e senza frasi inventate sul silenzio. Turbo resta per le
/// lingue fuori dalle 25 di Parakeet.
pub fn recommended_model() -> &'static str {
    "parakeet-tdt-0.6b-v3"
}

/// Le 25 lingue di Parakeet TDT 0.6B v3 (le stesse della pagina Trascrizione).
pub const PARAKEET_LANGUAGES: &[&str] = &[
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
    "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
];

/// Parakeet sa trascrivere la lingua scelta (`None` = riconosci da sola).
pub fn parakeet_speaks(language: Option<&str>) -> bool {
    language.is_none_or(|l| PARAKEET_LANGUAGES.contains(&l))
}

/// `parakeet-cli` accanto a `whisper-server`, nella stessa build.
pub fn parakeet_exe(server_exe: &Path) -> Option<PathBuf> {
    let exe = server_exe.with_file_name(PARAKEET_EXE);
    exe.is_file().then_some(exe)
}

#[cfg(windows)]
const PARAKEET_EXE: &str = "parakeet-cli.exe";
#[cfg(not(windows))]
const PARAKEET_EXE: &str = "parakeet-cli";

/// Il motore di un file di modello: Parakeet se lo dice il nome (i modelli
/// del catalogo e quelli pubblicati da `ggml-org` lo hanno nel nome).
pub fn engine_of(path: &str) -> ModelEngine {
    if model_name(path).to_ascii_lowercase().contains("parakeet") {
        ModelEngine::Parakeet
    } else {
        ModelEngine::Whisper
    }
}

/// Se un file di modello sa tradurre: quelli del catalogo lo dicono; degli
/// altri si sa dal nome che i turbo, i Parakeet e quelli solo inglesi (`.en`)
/// non traducono (il README di OpenAI: turbo "is not trained for translation").
pub fn translates(path: &str) -> bool {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    if let Some(model) = CATALOG.iter().find(|m| m.file == file) {
        return model.translates;
    }
    let name = model_name(path).to_ascii_lowercase();
    engine_of(path) == ModelEngine::Whisper && !name.contains("turbo") && !name.contains(".en")
}

/// `true` se il file inizia come un modello di whisper.cpp (`ggml`, scritto
/// al contrario perché è un numero a 32 bit little-endian).
pub fn looks_like_model(path: &Path) -> bool {
    file_magic(path) == Some(*b"lmgg")
}

/// `true` se il file ha un formato riconosciuto per il motore scelto:
/// - Whisper accetta i file `ggml` (`lmgg`, di solito `.bin`).
/// - Parakeet accetta sia `ggml` (`lmgg`) sia `GGUF` (`.gguf` / `.bin`).
pub fn looks_like_transcription_model(path: &Path, engine: Option<ModelEngine>) -> bool {
    let Some(magic) = file_magic(path) else {
        return false;
    };
    if &magic == b"lmgg" {
        return true;
    }
    if &magic == b"GGUF" {
        let inferred = engine.unwrap_or_else(|| engine_of(&path.to_string_lossy()));
        return inferred == ModelEngine::Parakeet;
    }
    false
}

fn file_magic(path: &Path) -> Option<[u8; 4]> {
    use std::io::Read;
    let mut magic = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .ok()?;
    Some(magic)
}

/// Il nome da mostrare di un modello: il file senza `ggml-` e `.bin`/`.gguf`.
pub fn model_name(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let name = name
        .strip_suffix(".bin")
        .or_else(|| name.strip_suffix(".gguf"))
        .unwrap_or(name);
    name.strip_prefix("ggml-").unwrap_or(name).to_string()
}

/// Memoria che il modello occupa mentre lavora: i pesi più le cache e i
/// buffer di calcolo, che crescono con il modello (stima prudente).
pub fn memory_estimate(model_bytes: u64) -> u64 {
    model_bytes + model_bytes / 5 + 300 * 1024 * 1024
}

/// Quanti thread dare a Whisper sulla CPU: metà dei processori logici (di
/// solito i core fisici), da 1 a 8. Oltre, il guadagno è minimo e il PC
/// smette di rispondere.
pub fn cpu_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get() / 2)
        .unwrap_or(4)
        .clamp(1, 8)
}

// ── Il server ───────────────────────────────────────────────────────────

/// Con che cosa è avviato il server: se cambia, si riavvia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// `whisper-server`, oppure `parakeet-cli` per i modelli Parakeet.
    pub exe: PathBuf,
    pub model: String,
    pub engine: ModelEngine,
    pub gpu: bool,
    /// Il modello del filtro VAD, se è acceso (solo Whisper).
    pub vad: Option<String>,
}

/// Un `whisper-server` acceso.
pub struct WhisperServer {
    pub config: ServerConfig,
    port: u16,
    /// L'inizio segreto di tutti gli indirizzi (vedi la nota del modulo).
    path: String,
    child: Child,
    #[cfg(windows)]
    _job: Option<win32job::Job>,
}

/// Le opzioni di una richiesta.
#[derive(Debug, Clone, Default)]
pub struct InferenceOptions {
    /// `None` = riconosci da sola.
    pub language: Option<String>,
    pub translate: bool,
    /// Il testo che precede, per non perdere il filo tra un pezzo e l'altro.
    pub prompt: String,
}

/// Un pezzo di testo con i suoi tempi, in secondi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Ciò che il server risponde con `verbose_json` (solo le parti usate).
#[derive(Debug, Clone, Deserialize)]
pub struct Inference {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub segments: Vec<Segment>,
}

impl WhisperServer {
    /// Avvia il server e aspetta che abbia caricato il modello.
    pub async fn start(
        http: &reqwest::Client,
        config: ServerConfig,
        log_path: &Path,
    ) -> Result<WhisperServer> {
        let port = crate::local::runtime::free_port()?;
        let path = format!("/{}", crate::instance::new_token()?);
        if let Some(dir) = log_path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log = File::create(log_path)?;
        let mut cmd = Command::new(&config.exe);
        // Sull'uscita normale il server stampa ogni segmento trascritto
        // (`[00:00:00.000 --> …]  testo`): non deve finire nel registro, che
        // va nella diagnostica. Avvio, caricamento ed errori sono sull'uscita
        // degli errori.
        cmd.args(server_args(&config, port, &path))
            .current_dir(config.exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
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

        let health = format!("http://127.0.0.1:{port}{path}/health");
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Err(Error::msg(format!(
                    "whisper-server si è chiuso durante l'avvio ({status}).\n{}",
                    log_tail(log_path, 12)
                )));
            }
            if let Ok(response) = http.get(&health).send().await
                && response.status().is_success()
            {
                break;
            }
            if started.elapsed() > START_TIMEOUT {
                let _ = child.kill().await;
                return Err(Error::msg(
                    "whisper-server non è partito entro il tempo massimo.",
                ));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Ok(WhisperServer {
            config,
            port,
            path,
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

    /// Trascrive un pezzo di audio in WAV.
    pub async fn transcribe(
        &self,
        http: &reqwest::Client,
        wav: Vec<u8>,
        options: &InferenceOptions,
    ) -> Result<Inference> {
        let file = reqwest::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")?;
        let mut form = reqwest::multipart::Form::new()
            .part("file", file)
            .text("response_format", "verbose_json")
            .text("temperature", "0.0")
            .text(
                "language",
                options.language.clone().unwrap_or_else(|| "auto".into()),
            )
            .text("translate", options.translate.to_string());
        if !options.prompt.is_empty() {
            form = form.text("prompt", options.prompt.clone());
        }
        let url = format!("http://127.0.0.1:{}{}/inference", self.port, self.path);
        let response = http
            .post(url)
            .multipart(form)
            .timeout(INFERENCE_TIMEOUT)
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(Error::msg(format!(
                "whisper-server ha risposto {status}: {}",
                body.chars().take(300).collect::<String>()
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| Error::msg(format!("risposta di whisper-server non valida: {e}")))
    }
}

/// Gli argomenti di `whisper-server`. Niente `--convert` (vorrebbe ffmpeg):
/// l'audio arriva già in WAV.
fn server_args(config: &ServerConfig, port: u16, path: &str) -> Vec<String> {
    let mut args = vec![
        "--model".into(),
        config.model.clone(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--request-path".into(),
        path.to_string(),
        "--threads".into(),
        cpu_threads().to_string(),
        // Nei verbose_json bastano i segmenti: senza le probabilità di ogni
        // lingua la risposta è più corta.
        "--no-language-probabilities".into(),
    ];
    if !config.gpu {
        args.push("--no-gpu".into());
    }
    if let Some(vad) = &config.vad {
        args.extend(["--vad".into(), "--vad-model".into(), vad.clone()]);
    }
    args
}

/// `true` per una riga di testo trascritto come la stampa `whisper-server`
/// (`[00:01:02.500 --> 00:01:05.000]  testo`).
pub fn is_transcript_line(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('[')
        && line.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        && line
            .find(']')
            .is_some_and(|close| line[..close].contains(" --> "))
}

/// Toglie dal registro di `whisper-server` le righe di testo trascritto che le
/// versioni di prima dell'app ci lasciavano scrivere. Il registro resta, per
/// la diagnostica; se non c'è niente da togliere il file non si tocca.
pub fn scrub_log(path: &Path) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let text = String::from_utf8_lossy(&bytes);
    if !text.lines().any(is_transcript_line) {
        return;
    }
    let kept: Vec<&str> = text.lines().filter(|l| !is_transcript_line(l)).collect();
    let _ = std::fs::write(path, kept.join("\n") + "\n");
}

/// Ultime righe del registro, per spiegare un errore.
pub fn log_tail(path: &Path, lines: usize) -> String {
    let text = std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

// ── Parakeet ────────────────────────────────────────────────────────────

/// Gli argomenti di `parakeet-cli` per un pezzo già scritto in `wav`. Con
/// `-ps` stampa, per ogni parola, i suoi tempi: servono per il `.srt`.
pub fn parakeet_args(config: &ServerConfig, wav: &Path) -> Vec<String> {
    let mut args = vec![
        "-m".into(),
        config.model.clone(),
        "-f".into(),
        wav.to_string_lossy().into_owned(),
        "-t".into(),
        cpu_threads().to_string(),
        "-ps".into(),
    ];
    if !config.gpu {
        args.push("-ng".into());
    }
    args
}

/// Trascrive un pezzo con `parakeet-cli` (non ha un server: il modello si
/// carica a ogni pezzo, in un paio di secondi). `None` = fermato.
pub async fn parakeet_transcribe(
    config: &ServerConfig,
    wav: &Path,
    cancelled: impl std::future::Future<Output = ()>,
) -> Result<Option<Inference>> {
    let mut cmd = Command::new(&config.exe);
    cmd.args(parakeet_args(config, wav))
        .current_dir(config.exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(crate::local::runtime::CREATE_NO_WINDOW);
    crate::local::runtime::configure_unix_engine(&mut cmd, &config.exe, None);
    let child = crate::local::runtime::spawn_engine(cmd)?;
    #[cfg(windows)]
    let _job = {
        let mut job = None;
        crate::local::runtime::bind_to_job(&mut job, &child);
        job
    };
    // Fermare (o superare il tempo massimo) lascia cadere il processo, che con
    // `kill_on_drop` si chiude.
    let output = tokio::select! {
        output = tokio::time::timeout(PARAKEET_TIMEOUT, child.wait_with_output()) => match output {
            Ok(output) => output?,
            // Bloccato (visto con i driver CUDA): l'errore fa riprovare il
            // pezzo, poi sul processore.
            Err(_) => {
                return Err(Error::msg(format!(
                    "parakeet-cli non ha finito il pezzo entro {} minuti.",
                    PARAKEET_TIMEOUT.as_secs() / 60
                )));
            }
        },
        _ = cancelled => return Ok(None),
    };
    let log = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let tail: Vec<&str> = log
            .lines()
            .filter(|l| !l.trim_start().starts_with('[') && !l.trim().is_empty())
            .collect();
        return Err(Error::msg(format!(
            "parakeet-cli si è chiuso con un errore ({}).\n{}",
            output.status,
            tail[tail.len().saturating_sub(8)..].join("\n")
        )));
    }
    Ok(Some(Inference {
        language: None,
        segments: parakeet_segments(&log),
    }))
}

/// Dalle parole stampate da `parakeet-cli -ps` (`t0=… t1=… word_start=… "▁pa"`,
/// tempi in centesimi di secondo) ricostruisce i segmenti dei sottotitoli: si
/// va a capo alla fine di una frase, dopo una pausa di più di un secondo o
/// dopo 8 secondi. Il programma, da solo, darebbe un segmento per tutto il pezzo.
pub fn parakeet_segments(log: &str) -> Vec<Segment> {
    struct Word {
        start: f64,
        end: f64,
        text: String,
    }
    let mut words: Vec<Word> = Vec::new();
    for line in log.lines() {
        let Some(token) = parse_token(line) else {
            continue;
        };
        let (t0, t1, word_start, text) = token;
        // `<unk>` è il segno di un suono che il modello non sa scrivere.
        let text = text.replace('\u{2581}', "").replace("<unk>", "");
        match words.last_mut() {
            Some(last) if !word_start => {
                last.text.push_str(&text);
                last.end = t1;
            }
            _ => words.push(Word {
                start: t0,
                end: t1,
                text,
            }),
        }
    }
    let mut segments: Vec<Segment> = Vec::new();
    let mut current: Option<Segment> = None;
    for word in words.into_iter().filter(|w| !w.text.is_empty()) {
        if let Some(segment) = current.as_mut() {
            let pause = word.start - segment.end > 1.0;
            let long = word.end - segment.start > 8.0;
            if pause || long {
                segments.push(current.take().expect("c'è"));
            }
        }
        let sentence_end = word.text.ends_with(['.', '?', '!']);
        match current.as_mut() {
            Some(segment) => {
                segment.text.push(' ');
                segment.text.push_str(&word.text);
                segment.end = word.end;
            }
            None => {
                current = Some(Segment {
                    start: word.start,
                    end: word.end,
                    text: word.text,
                })
            }
        }
        if sentence_end && let Some(segment) = current.take() {
            segments.push(segment);
        }
    }
    segments.extend(current);
    segments
}

/// Una riga di parola: `(inizio, fine, inizia una parola, testo)`, in secondi.
fn parse_token(line: &str) -> Option<(f64, f64, bool, &str)> {
    let field = |name: &str| -> Option<&str> {
        let at = line.find(name)? + name.len();
        line[at..].split_whitespace().next()
    };
    let t0: f64 = field(" t0=")?.parse().ok()?;
    let t1: f64 = field(" t1=")?.parse().ok()?;
    let word_start = field(" word_start=")? == "true";
    let open = line.find(" \"")? + 2;
    let text = line[open..].strip_suffix('"')?;
    Some((t0 / 100.0, t1 / 100.0, word_start, text))
}

// ── Testo e sottotitoli ─────────────────────────────────────────────────

/// Il testo di una trascrizione, da leggere: i segmenti si uniscono e si va a
/// capo alla fine di una frase o dopo una pausa di almeno 3 secondi. Un
/// segmento per riga spezzerebbe le frasi a metà: su un audio difficile i
/// segmenti sono spesso di una o due parole.
pub fn plain_text(segments: &[Segment]) -> String {
    let mut out = String::new();
    let mut last: Option<&Segment> = None;
    for segment in segments {
        let text = segment.text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(previous) = last {
            let ended = previous.text.trim_end().ends_with(['.', '?', '!', '…']);
            out.push(if ended || segment.start - previous.end >= 3.0 {
                '\n'
            } else {
                ' '
            });
        }
        out.push_str(text);
        last = Some(segment);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// I sottotitoli in formato SRT.
pub fn srt(segments: &[Segment]) -> String {
    let mut out = String::new();
    let mut n = 0;
    for segment in segments {
        let text = segment.text.trim();
        if text.is_empty() {
            continue;
        }
        n += 1;
        out.push_str(&format!(
            "{n}\n{} --> {}\n{text}\n\n",
            srt_time(segment.start),
            srt_time(segment.end.max(segment.start))
        ));
    }
    out
}

fn srt_time(secs: f64) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// Le ultime parole di un testo, da dare come `prompt` al pezzo successivo:
/// Whisper ne usa al massimo 224 token, circa 200 caratteri bastano.
pub fn tail_prompt(text: &str) -> String {
    let text = text.trim();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 200 {
        return text.to_string();
    }
    let tail: String = chars[chars.len() - 200..].iter().collect();
    // Si parte da una parola intera.
    match tail.split_once(' ') {
        Some((_, rest)) => rest.to_string(),
        None => tail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varianti_e_catalogo_coerenti() {
        for variant in WhisperVariant::ALL {
            for file in variant.files() {
                assert!(
                    file.name.ends_with(".zip") || file.name.ends_with(".tar.gz"),
                    "{}",
                    file.name
                );
                assert_eq!(file.sha256.len(), 64);
            }
            assert_eq!(
                WhisperVariant::from_dir_name(&variant.dir_name()),
                Some(variant)
            );
        }
        assert!(!WhisperVariant::Cpu.files().is_empty());
        for model in CATALOG {
            assert_eq!(model.sha256.len(), 64);
            assert!(model.file.starts_with("ggml-") && model.file.ends_with(".bin"));
            assert_eq!(catalog_model(model.id), Some(model));
        }
        assert_eq!(
            model_name("C:\\m\\ggml-large-v3-turbo.bin"),
            "large-v3-turbo"
        );
    }

    #[test]
    fn il_segreto_protegge_ogni_indirizzo_e_senza_gpu_si_dice() {
        let config = ServerConfig {
            exe: PathBuf::from("whisper-server.exe"),
            model: "m.bin".into(),
            engine: ModelEngine::Whisper,
            gpu: false,
            vad: Some("v.bin".into()),
        };
        let args = server_args(&config, 1234, "/abc");
        let at = args.iter().position(|a| a == "--request-path").unwrap();
        assert_eq!(args[at + 1], "/abc");
        assert!(args.contains(&"--no-gpu".to_string()));
        assert!(!args.iter().any(|a| a == "--convert"));
        let at = args.iter().position(|a| a == "--vad-model").unwrap();
        assert_eq!(args[at + 1], "v.bin");
        assert!(args.contains(&"--vad".to_string()));
        let gpu = server_args(
            &ServerConfig {
                gpu: true,
                vad: None,
                ..config
            },
            1,
            "/x",
        );
        assert!(!gpu.contains(&"--no-gpu".to_string()));
        assert!(!gpu.contains(&"--vad".to_string()));
    }

    #[test]
    fn testo_e_sottotitoli() {
        let segments = vec![
            Segment {
                start: 0.0,
                end: 2.5,
                text: " Buongiorno.".into(),
            },
            Segment {
                start: 2.5,
                end: 2.5,
                text: " ".into(),
            },
            Segment {
                start: 3661.25,
                end: 3663.0,
                text: " Fine.".into(),
            },
        ];
        assert_eq!(plain_text(&segments), "Buongiorno.\nFine.\n");
        // Una frase spezzata in più segmenti torna su una riga; una pausa
        // lunga va a capo anche senza punto.
        let pieces = |parts: &[(f64, f64, &str)]| -> Vec<Segment> {
            parts
                .iter()
                .map(|&(start, end, text)| Segment {
                    start,
                    end,
                    text: text.into(),
                })
                .collect()
        };
        assert_eq!(
            plain_text(&pieces(&[
                (0.0, 1.0, "come chi"),
                (2.5, 4.0, " insegna,"),
                (4.5, 5.0, "che"),
                (9.0, 10.0, "faremo")
            ])),
            "come chi insegna, che\nfaremo\n"
        );
        assert_eq!(plain_text(&[]), "");
        assert_eq!(
            srt(&segments),
            "1\n00:00:00,000 --> 00:00:02,500\nBuongiorno.\n\n2\n01:01:01,250 --> 01:01:03,000\nFine.\n\n"
        );
        let long = "parola ".repeat(60);
        let prompt = tail_prompt(&long);
        assert!(prompt.chars().count() <= 200 && prompt.starts_with("parola"));
    }

    #[test]
    fn parakeet_dalle_parole_ai_sottotitoli() {
        // Come le stampa `parakeet-cli -ps` (b5907), con le righe che non sono parole.
        let log = "parakeet_model_load: loading model\n\
            Segment 0: [0 -> 37] \"Buongiorno a tutti. Oggi\"\n\
            [0] id= 1 frame=0 dur_idx= 4 dur_val= 4 p=1.0000 plog=0.0 t0=0 t1=32 word_start=true \"\u{2581}Buon\"\n\
            [1] id= 2 frame=4 dur_idx= 4 dur_val= 4 p=1.0000 plog=0.0 t0=32 t1=80 word_start=false \"giorno\"\n\
            [2] id= 3 frame=9 dur_idx= 2 dur_val= 2 p=1.0000 plog=0.0 t0=90 t1=110 word_start=true \"\u{2581}a\"\n\
            [3] id= 4 frame=12 dur_idx= 4 dur_val= 4 p=1.0000 plog=0.0 t0=120 t1=150 word_start=true \"\u{2581}tutti\"\n\
            [4] id= 5 frame=15 dur_idx= 4 dur_val= 4 p=1.0000 plog=0.0 t0=150 t1=150 word_start=false \".\"\n\
            [5] id= 6 frame=40 dur_idx= 4 dur_val= 4 p=1.0000 plog=0.0 t0=400 t1=440 word_start=true \"\u{2581}Oggi\"\n\
            [6] id= 0 frame=44 dur_idx= 1 dur_val= 1 p=0.5000 plog=0.0 t0=440 t1=450 word_start=false \"<unk>\"\n\
            [7] id= 0 frame=46 dur_idx= 1 dur_val= 1 p=0.5000 plog=0.0 t0=460 t1=470 word_start=true \"<unk>\"\n";
        let segments = parakeet_segments(log);
        assert_eq!(segments.len(), 2, "{segments:?}");
        assert_eq!(segments[0].text, "Buongiorno a tutti.");
        assert!((segments[0].start - 0.0).abs() < 1e-9 && (segments[0].end - 1.5).abs() < 1e-9);
        assert_eq!(segments[1].text, "Oggi");
        assert!((segments[1].start - 4.0).abs() < 1e-9);

        let config = ServerConfig {
            exe: PathBuf::from("parakeet-cli.exe"),
            model: "p.bin".into(),
            engine: ModelEngine::Parakeet,
            gpu: false,
            vad: None,
        };
        let args = parakeet_args(&config, Path::new("pezzo.wav"));
        assert!(args.contains(&"-ps".to_string()) && args.contains(&"-ng".to_string()));
        assert_eq!(
            engine_of("C:\\m\\ggml-parakeet-tdt-0.6b-v3-q8_0.bin"),
            ModelEngine::Parakeet
        );
        assert!(!translates("C:\\m\\ggml-large-v3-turbo-q8_0.bin"));
        assert!(translates("C:\\m\\ggml-medium.bin"));
        assert!(!translates("C:\\m\\ggml-small.en.bin"));
    }

    #[test]
    fn il_testo_trascritto_non_resta_nel_registro() {
        assert!(is_transcript_line(
            "[00:00:00.000 --> 00:00:02.500]   Buongiorno a tutti."
        ));
        assert!(!is_transcript_line("Received request: audio.wav"));
        assert!(!is_transcript_line("[INFO] whisper_init_from_file"));
        assert!(!is_transcript_line("load_backend: loaded CPU backend"));

        let dir = std::env::temp_dir().join(format!("whisper-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("whisper-server.log");
        std::fs::write(
            &log,
            "whisper_model_load: loading\nReceived request: audio.wav\n[00:00:00.000 --> 00:00:01.000]  segreto\nerror: fine\n",
        )
        .unwrap();
        scrub_log(&log);
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "whisper_model_load: loading\nReceived request: audio.wav\nerror: fine\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn riconosce_i_file_dei_modelli() {
        let dir = std::env::temp_dir().join(format!("whisper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("ggml-tiny.bin");
        std::fs::write(&good, b"lmgg\x00\x01").unwrap();
        let bad = dir.join("altro.bin");
        std::fs::write(&bad, b"GGUF").unwrap();
        assert!(looks_like_model(&good));
        assert!(!looks_like_model(&bad));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
