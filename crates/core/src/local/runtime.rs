//! Avvio, controllo e arresto di `llama-server`.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::process::{Child, Command};

use super::install::Variant;
use super::{LoadParams, Support, build_args, lora_scales, support_args};
use crate::error::{Error, Result};
use crate::gguf::TemplateLimits;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Tempo massimo di attesa perché il modello sia pronto.
const LOAD_TIMEOUT: Duration = Duration::from_secs(600);

#[cfg(windows)]
const SERVER_EXE: &str = "llama-server.exe";
#[cfg(not(windows))]
const SERVER_EXE: &str = "llama-server";

/// Il modello attualmente caricato.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LoadedModel {
    pub model_path: String,
    pub model_name: String,
    pub params: LoadParams,
    pub port: u16,
    pub pid: u32,
    /// Cartella della versione di llama.cpp che lo esegue (`b12110-cuda`).
    pub engine: String,
    /// Caricato con il suo componente visivo (`mmproj`): legge le immagini.
    pub vision: bool,
    /// Il fattore YaRN con cui il contesto è stato esteso, se lo è (ADR 0030).
    pub yarn_factor: Option<f64>,
    /// Chiave casuale scelta a ogni avvio: senza, qualunque programma (o
    /// pagina web) sul computer potrebbe usare `llama-server` saltando le
    /// protezioni dell'API locale. Non esce mai dal nucleo.
    #[serde(skip)]
    pub api_key: String,
    /// Pesi che llama.cpp tiene in RAM in memoria bloccata per la GPU: Windows
    /// li conta come memoria condivisa, ma non sono uno sconfinamento.
    #[serde(skip)]
    #[ts(skip)]
    pub pinned_host_bytes: u64,
    /// Limiti del template di chat: la conversazione va adattata.
    #[serde(skip)]
    #[ts(skip)]
    pub template: TemplateLimits,
}

/// Cartella in cui l'app tiene le versioni scaricate di llama.cpp.
pub fn bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin").join("llama.cpp")
}

/// Una versione di llama.cpp installata.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledEngine {
    /// Nome della cartella, per esempio `b12110-cuda`.
    pub dir_name: String,
    /// `None` per una cartella dal nome inatteso (copiata a mano).
    pub variant: Option<Variant>,
    #[serde(skip)]
    pub exe: PathBuf,
}

/// Assicura che un binario estratto sia eseguibile su Unix (`chmod +x`):
/// gli archivi `.zip` scaricati da GitHub spesso non conservano i bit POSIX.
fn ensure_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let mode = meta.permissions().mode();
            if mode & 0o111 == 0 {
                let _ = std::fs::set_permissions(
                    path,
                    std::fs::Permissions::from_mode(mode | 0o755),
                );
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Cerca un eseguibile dentro una cartella di installazione: direttamente
/// nella radice, in sottocartelle note (`Release`, `bin`, `build/bin`) o una
/// cartella dentro (gli archivi `.tar.gz` di Linux racchiudono tutto in una
/// cartella con il nome della build).
pub(crate) fn find_exe_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    for candidate in [
        dir.join(name),
        dir.join("Release").join(name),
        dir.join("bin").join(name),
        dir.join("build").join("bin").join(name),
    ] {
        if candidate.is_file() {
            ensure_executable(&candidate);
            return Some(candidate);
        }
    }
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let sub = entry.path();
        if !sub.is_dir() {
            continue;
        }
        for candidate in [sub.join(name), sub.join("bin").join(name)] {
            if candidate.is_file() {
                ensure_executable(&candidate);
                return Some(candidate);
            }
        }
    }
    None
}

/// Le versioni installate, per numero di build (`b9999` prima di `b12110`);
/// le cartelle dal nome inatteso per prime, in ordine alfabetico.
pub fn installed_engines(data_dir: &Path) -> Vec<InstalledEngine> {
    let mut found: Vec<InstalledEngine> = std::fs::read_dir(bin_dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            // Le cartelle di lavoro dell'installazione (`.tmp`, `_download`) non contano.
            if dir_name.ends_with(".tmp") || dir_name.starts_with('_') {
                return None;
            }
            let exe = find_exe_in_dir(&entry.path(), SERVER_EXE)?;
            Some(InstalledEngine {
                variant: Variant::from_dir_name(&dir_name),
                dir_name,
                exe,
            })
        })
        .collect();
    found.sort_by_key(|e| (super::update::build_number(&e.dir_name), e.dir_name.clone()));
    found
}

/// Sceglie `llama-server` tra le versioni installate: la build più recente
/// della variante preferita; se quella non c'è, la più recente delle altre
/// (CUDA, poi Vulkan, poi solo processore). Non serve il motore: si può
/// chiedere anche mentre un modello si carica.
pub fn find_server(data_dir: &Path, preferred: Option<Variant>) -> Result<InstalledEngine> {
    let engines = installed_engines(data_dir);
    let newest = |variant: Option<Variant>| engines.iter().rev().find(|e| e.variant == variant);
    preferred
        .and_then(|v| newest(Some(v)))
        .or_else(|| Variant::ALL.into_iter().find_map(|v| newest(Some(v))))
        .or_else(|| engines.last())
        .cloned()
        .ok_or_else(|| {
            Error::msg(format!(
                "llama.cpp non è installato: manca {SERVER_EXE} in {}",
                bin_dir(data_dir).display()
            ))
        })
}

/// Gestisce un processo `llama-server`, con un modello alla volta. Per più
/// modelli insieme il nucleo ne tiene uno per modello (vedi [`super::pool`]).
pub struct LocalRuntime {
    data_dir: PathBuf,
    http: reqwest::Client,
    /// Nome del registro in `logs/`: ogni istanza ha il suo.
    log_name: String,
    current: Option<(LoadedModel, Child)>,
    #[cfg(windows)]
    job: Option<win32job::Job>,
}

impl LocalRuntime {
    pub fn new(data_dir: PathBuf, http: reqwest::Client) -> Self {
        Self::named(data_dir, http, "llama-server.log")
    }

    /// Un'altra istanza di `llama-server` (per esempio quella degli
    /// embedding), con il suo registro.
    pub fn named(data_dir: PathBuf, http: reqwest::Client, log_name: impl Into<String>) -> Self {
        Self {
            data_dir,
            http,
            log_name: log_name.into(),
            current: None,
            #[cfg(windows)]
            job: None,
        }
    }

    /// Cartella in cui l'app tiene le versioni scaricate di llama.cpp.
    pub fn bin_dir(&self) -> PathBuf {
        bin_dir(&self.data_dir)
    }

    pub fn log_path(&self) -> PathBuf {
        self.data_dir.join("logs").join(&self.log_name)
    }

    /// Ciò che si sa del modello caricato leggendone il file: vedi
    /// [`LoadedModel::pinned_host_bytes`] e [`LoadedModel::template`].
    pub fn set_model_facts(&mut self, pinned_host_bytes: u64, template: TemplateLimits) {
        if let Some((model, _)) = &mut self.current {
            model.pinned_host_bytes = pinned_host_bytes;
            model.template = template;
        }
    }

    /// Il modello caricato, se il suo processo è ancora vivo.
    pub fn loaded(&mut self) -> Option<LoadedModel> {
        if let Some((_, child)) = &mut self.current
            && !matches!(child.try_wait(), Ok(None))
        {
            // Il processo è terminato da solo (crash o chiusura esterna).
            self.current = None;
        }
        self.current.as_ref().map(|(model, _)| model.clone())
    }

    /// Carica un modello con la versione di llama.cpp indicata, scaricando
    /// prima quello eventualmente presente. `support` sono i file di supporto
    /// da caricare insieme (visione, MTP, bozza, LoRA: ADR 0037); `thinking`
    /// dice come se ne spegne il ragionamento.
    #[allow(clippy::too_many_arguments)]
    pub async fn load(
        &mut self,
        engine: &InstalledEngine,
        model_path: &str,
        model_name: &str,
        params: &LoadParams,
        support: &Support<'_>,
        thinking: crate::gguf::ThinkingControl,
        native_context: Option<u64>,
    ) -> Result<LoadedModel> {
        let port = free_port()?;
        let mut args = build_args(
            model_path,
            params,
            port,
            support.mmproj,
            thinking,
            native_context,
        );
        args.extend(support_args(params, support)?);
        let loaded = self
            .start(
                engine,
                model_path,
                model_name,
                params,
                port,
                args,
                support.mmproj.is_some(),
            )
            .await?;
        // `--lora` carica gli adattatori a forza 1: le altre si impostano ora.
        if let Some(scales) = lora_scales(support.loras) {
            let url = format!("http://127.0.0.1:{port}/lora-adapters");
            let ok = self
                .http
                .post(&url)
                .bearer_auth(&loaded.api_key)
                .json(&scales)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
            if !ok {
                self.unload().await;
                return Err(Error::msg(
                    "llama-server non ha accettato la forza degli adattatori LoRA.",
                ));
            }
        }
        Ok(loaded)
    }

    /// Avvia `llama-server` con gli argomenti dati (che devono contenere
    /// `port`), scaricando prima il modello eventualmente presente.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &mut self,
        engine: &InstalledEngine,
        model_path: &str,
        model_name: &str,
        params: &LoadParams,
        port: u16,
        args: Vec<String>,
        vision: bool,
    ) -> Result<LoadedModel> {
        self.unload().await;

        let exe = &engine.exe;
        let api_key = crate::instance::new_token()?;
        let log_path = self.log_path();
        if let Some(dir) = log_path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log = File::create(&log_path)?;

        let mut cmd = Command::new(exe);
        cmd.args(&args)
            // Nell'ambiente e non tra gli argomenti: la riga di comando di un
            // processo si legge facilmente (Gestione attività, `wmic`).
            .env("LLAMA_API_KEY", &api_key)
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        configure_unix_engine(&mut cmd, exe, Some(&self.bin_dir().join(&engine.dir_name)));

        let mut child = spawn_engine(cmd)?;
        let pid = child.id().unwrap_or(0);
        self.bind_to_app_lifetime(&child);

        if let Err(e) = self.wait_until_ready(&mut child, port).await {
            let _ = child.kill().await;
            return Err(e);
        }

        let yarn_factor = args
            .windows(2)
            .find(|w| w[0] == "--rope-scale")
            .and_then(|w| w[1].parse().ok());
        let model = LoadedModel {
            model_path: model_path.to_string(),
            model_name: model_name.to_string(),
            params: params.clone(),
            port,
            pid,
            engine: engine.dir_name.clone(),
            vision,
            yarn_factor,
            api_key,
            pinned_host_bytes: 0,
            template: TemplateLimits::default(),
        };
        self.current = Some((model.clone(), child));
        Ok(model)
    }

    /// Termina il processo: è così che la memoria torna tutta al sistema.
    pub async fn unload(&mut self) {
        if let Some((_, mut child)) = self.current.take() {
            let _ = child.kill().await;
        }
    }

    /// Fa in modo che `llama-server` muoia insieme all'app anche se questa
    /// va in crash o viene terminata a forza: altrimenti resterebbe acceso
    /// con tutta la memoria occupata.
    ///
    /// Su Windows si usa un "job": quando l'ultimo riferimento al job si chiude
    /// (cioè quando il nostro processo finisce, in qualunque modo), il sistema
    /// termina i processi che ne fanno parte.
    fn bind_to_app_lifetime(&mut self, child: &Child) {
        #[cfg(windows)]
        bind_to_job(&mut self.job, child);
        #[cfg(not(windows))]
        let _ = child;
    }

    async fn wait_until_ready(&self, child: &mut Child, port: u16) -> Result<()> {
        let url = format!("http://127.0.0.1:{port}/health");
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Err(Error::msg(format!(
                    "llama-server si è chiuso durante il caricamento ({status}).\n{}",
                    self.log_tail(12)
                )));
            }
            // Mentre carica risponde 503; quando è pronto, 200.
            if let Ok(response) = self.http.get(&url).send().await
                && response.status().is_success()
            {
                return Ok(());
            }
            if start.elapsed() > LOAD_TIMEOUT {
                return Err(Error::msg(
                    "il caricamento del modello ha superato il tempo massimo",
                ));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Ultime righe del registro di `llama-server`, per spiegare un errore.
    pub fn log_tail(&self, lines: usize) -> String {
        let text = std::fs::read(self.log_path())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }
}

/// Mette un processo nel "job" di Windows che lo termina quando l'app finisce,
/// in qualunque modo (vedi [`LocalRuntime`]); il job si crea al primo uso.
#[cfg(windows)]
pub(crate) fn bind_to_job(job: &mut Option<win32job::Job>, child: &Child) {
    if job.is_none() {
        *job = win32job::Job::create().ok().and_then(|job| {
            let mut info = job.query_extended_limit_info().ok()?;
            info.limit_kill_on_job_close();
            job.set_extended_limit_info(&info).ok()?;
            Some(job)
        });
    }
    if let (Some(job), Some(handle)) = (job.as_ref(), child.raw_handle()) {
        let _ = job.assign_process(handle as _);
    }
}

/// Su Linux/Unix imposta `LD_LIBRARY_PATH` perché l'eseguibile trovi le sue
/// `.so` (comprese `../lib`, `../lib64` e le librerie CUDA estratte in cartelle sorelle).
pub(crate) fn configure_unix_engine(cmd: &mut Command, exe: &Path, install_root: Option<&Path>) {
    #[cfg(unix)]
    {
        ensure_executable(exe);
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut push_dir = |p: PathBuf| {
            if p.is_dir() && !dirs.iter().any(|d| d == &p) {
                dirs.push(p);
            }
        };
        if let Some(parent) = exe.parent() {
            push_dir(parent.to_path_buf());
            push_dir(parent.join("lib"));
            push_dir(parent.join("lib64"));
            if let Some(grand) = parent.parent() {
                push_dir(grand.join("lib"));
                push_dir(grand.join("lib64"));
            }
        }
        if let Some(root) = install_root {
            push_dir(root.to_path_buf());
            push_dir(root.join("lib"));
            push_dir(root.join("lib64"));
            if let Ok(entries) = std::fs::read_dir(root) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        push_dir(p.clone());
                        push_dir(p.join("lib"));
                        push_dir(p.join("lib64"));
                    }
                }
            }
        }
        if !dirs.is_empty() {
            let mut entries: Vec<std::ffi::OsString> =
                dirs.into_iter().map(PathBuf::into_os_string).collect();
            if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                entries.extend(std::env::split_paths(&existing).map(PathBuf::into_os_string));
            }
            if let Ok(joined) = std::env::join_paths(entries) {
                cmd.env("LD_LIBRARY_PATH", joined);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (cmd, exe, install_root);
}

/// Avvia un processo motore (`llama-server`, `whisper-server`, `sd-server`, …).
///
/// Su Linux `PR_SET_PDEATHSIG` invia il segnale quando termina il *thread*
/// che ha chiamato `fork()`, non l'intero processo: eseguirlo su un thread
/// effimero del pool di Tokio ucciderebbe il server appena quel thread va a
/// riposo. Per questo su Linux tutti i motori nascono da un unico thread
/// permanente dedicato che vive quanto il processo dell'app.
pub(crate) fn spawn_engine(mut cmd: Command) -> std::io::Result<Child> {
    #[cfg(target_os = "linux")]
    {
        use std::sync::{OnceLock, mpsc};
        type Job = (
            Command,
            tokio::runtime::Handle,
            mpsc::Sender<std::io::Result<Child>>,
        );
        static SPAWNER: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

        let Ok(rt_handle) = tokio::runtime::Handle::try_current() else {
            return cmd.spawn();
        };
        let tx = SPAWNER.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("engine-spawner".into())
                .spawn(move || {
                    let parent_pid = unsafe { libc::getpid() };
                    while let Ok((mut cmd, handle, reply)) = rx.recv() {
                        // SAFETY: eseguite nel figlio subito dopo `fork()`, tutte async-signal-safe.
                        unsafe {
                            cmd.pre_exec(move || {
                                libc::setpgid(0, 0);
                                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                                if libc::getppid() != parent_pid {
                                    libc::_exit(1);
                                }
                                Ok(())
                            });
                        }
                        let _guard = handle.enter();
                        let _ = reply.send(cmd.spawn());
                    }
                })
                .expect("avvio thread engine-spawner");
            tx
        });
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send((cmd, rt_handle, reply_tx))
            .map_err(|_| std::io::Error::other("spawner dei motori non disponibile"))?;
        reply_rx
            .recv()
            .map_err(|_| std::io::Error::other("nessuna risposta dallo spawner dei motori"))?
    }
    #[cfg(not(target_os = "linux"))]
    {
        cmd.spawn()
    }
}

/// Chiede al sistema una porta libera su 127.0.0.1.
pub fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}
