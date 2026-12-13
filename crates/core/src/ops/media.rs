//! Immagini e video con stable-diffusion.cpp (ADR 0040): motore, modelli,
//! impostazioni, coda dei lavori e galleria.

use std::sync::atomic::Ordering;

use crate::diffusion::{self, ModelSpec, ModelUse, SdServer, SdVariant, ServerConfig, SlotFile};
use crate::hub::HubPart;
use crate::media::{
    ComponentInfo, EditMode, Fit, ImageRequest, MediaActivity, MediaItem, MediaJob, MediaJobInfo,
    MediaMemory, MediaModelInfo, MediaServerInfo, MediaSettings, MediaStatus, MemoryChoice,
    MemoryMode, NewMediaItem, SdInstall, SdUpdate, SdVariantInfo, UserLora, UserModel,
    UserModelKind,
};
use crate::picture::{self, Rgba};
use crate::transcription::{Cancel, JobPhase};
use crate::*;

/// Le impostazioni nell'archivio.
const SETTING_MEDIA: &str = "media";
/// Il registro di `sd-server`.
pub(crate) const SD_LOG: &str = "sd-server.log";
/// Quanti lavori conclusi si tengono, al massimo, se l'utente non li toglie.
const MAX_FINISHED_JOBS: usize = 30;
/// Le immagini di partenza più grandi di così non si leggono.
const MAX_INPUT_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
/// Ogni quanto si chiede a `sd-server` come va il lavoro.
const POLL: std::time::Duration = std::time::Duration::from_millis(400);
/// Il lato delle miniature della galleria.
const THUMB_SIDE: u32 = 384;
/// Quante voci della galleria si mostrano.
pub const GALLERY_LIMIT: usize = 500;
/// Per quanto vale la release di GitHub letta.
const RELEASE_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Un numero sensato di immagini in un lavoro (si fanno una dopo l'altra:
/// la memoria non cresce con il numero).
const MAX_IMAGES_PER_JOB: u32 = 100;

impl Core {
    // ── Impostazioni ────────────────────────────────────────────────────

    pub fn media_settings(&self) -> MediaSettings {
        self.store()
            .setting(SETTING_MEDIA)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn set_media_settings(&self, settings: &MediaSettings) -> Result<()> {
        let mut settings = settings.clone();
        if let Some(device) = &settings.device
            && (device.is_empty()
                || device.len() > 32
                || !device
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        {
            return Err(Error::msg("Nome del dispositivo non valido."));
        }
        let saved = self.media_settings();
        let known = |id: &str| {
            diffusion::catalog_model(id).is_some() || saved.user_models.iter().any(|u| u.id == id)
        };
        for id in [
            &settings.model,
            &settings.edit_model,
            &settings.inpaint_model,
            &settings.upscale_model,
        ]
        .into_iter()
        .flatten()
        {
            if !known(id) {
                return Err(Error::msg("Modello di immagini sconosciuto."));
            }
        }
        if let Some(dir) = &settings.output_dir {
            let path = Path::new(dir);
            if !path.is_absolute() || !path.is_dir() {
                return Err(Error::msg(
                    "La cartella per le immagini non esiste: scegline una che c'è.",
                ));
            }
        }
        // Le misure dei tempi, i modelli e i LoRA aggiunti li scrive solo il
        // nucleo: quelli che arrivano dall'interfaccia possono essere vecchi
        // di un lavoro o di un'aggiunta appena fatta, quindi restano quelli
        // salvati.
        settings.timings = saved.timings;
        settings.user_models = saved.user_models;
        settings.loras = saved.loras;
        self.store()
            .set_setting(SETTING_MEDIA, &serde_json::to_string(&settings)?)
    }

    /// Salva le impostazioni come sono (anche modelli e LoRA dell'utente).
    fn write_media_settings(&self, settings: &MediaSettings) -> Result<()> {
        self.store()
            .set_setting(SETTING_MEDIA, &serde_json::to_string(settings)?)
    }

    /// Un modello del catalogo o aggiunto dall'utente, come lo usa un lavoro.
    pub(crate) fn media_model(&self, id: &str) -> Option<ModelSpec> {
        if let Some(model) = diffusion::catalog_model(id) {
            return Some(model.spec());
        }
        let settings = self.media_settings();
        settings
            .user_models
            .iter()
            .find(|u| u.id == id)
            .and_then(user_model_spec)
    }

    /// Tutti i modelli che si possono usare: catalogo e aggiunti.
    fn all_media_models(&self) -> Vec<ModelSpec> {
        let settings = self.media_settings();
        diffusion::CATALOG
            .iter()
            .map(|m| m.spec())
            .chain(settings.user_models.iter().filter_map(user_model_spec))
            .collect()
    }

    /// I file del modello ci sono tutti, della dimensione giusta.
    fn media_model_ready(&self, model: &ModelSpec) -> bool {
        let models_dir = diffusion::models_dir(&self.data_dir);
        model.slots.iter().all(|s| slot_ready(&models_dir, s))
    }

    /// Salva le misure dei tempi, lasciando com'è il resto delle impostazioni.
    fn save_media_timings(&self, timings: std::collections::HashMap<String, f64>) -> Result<()> {
        let mut settings = self.media_settings();
        settings.timings = timings;
        settings.timings.retain(|_, v| v.is_finite() && *v > 0.0);
        self.write_media_settings(&settings)
    }

    /// La cartella dei risultati: quella scelta, se c'è ancora, o `media/`.
    pub fn media_output_dir(&self) -> PathBuf {
        self.media_settings()
            .output_dir
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.data_dir.join("media"))
    }

    fn media_thumbs_dir(&self) -> PathBuf {
        self.data_dir.join("media-thumbs")
    }

    // ── Stato ───────────────────────────────────────────────────────────

    /// Tutto ciò che mostra la pagina Immagini e video.
    pub async fn media_status(&self) -> MediaStatus {
        let settings = self.media_settings();
        let data_dir = self.data_dir.clone();
        let (engines, memory) = tokio::task::spawn_blocking(move || {
            (diffusion::installed(&data_dir), sysmon::snapshot())
        })
        .await
        .unwrap_or_default();
        let active = diffusion::find(&self.data_dir, settings.variant).map(|e| e.dir_name);
        let has_nvidia = memory.gpu.is_some();
        let cpu_only = active
            .as_deref()
            .and_then(SdVariant::from_dir_name)
            .is_some_and(|v| v == SdVariant::Cpu)
            || settings.device.as_deref() == Some("CPU");
        let vram_total = memory.gpu.as_ref().map(|g| g.total_bytes);
        // Si propone pensando alla GPU intera: i modelli di chat si possono
        // scaricare (ADR 0040). Il margine resta al sistema, come per l'ADR 0029.
        let vram_usable = vram_total.map(|t| t.saturating_sub(local::pool::vram_reserve(t)));
        let ram_usable = memory
            .ram_total_bytes
            .saturating_sub(local::pool::ram_reserve(memory.ram_total_bytes));
        let models_dir = diffusion::models_dir(&self.data_dir);
        let all = self.all_media_models();
        let ready: Vec<&ModelSpec> = all
            .iter()
            .filter(|m| m.slots.iter().all(|s| slot_ready(&models_dir, s)))
            .collect();
        let fit_of = |need: &diffusion::MemoryNeed| {
            // Entra se entra almeno con il VAE a riquadri, che il lavoro
            // sceglie da solo quando serve.
            if cpu_only {
                Fit::Cpu
            } else if vram_usable.is_none() {
                Fit::Unmeasured
            } else if plan_for(need, vram_usable.unwrap_or(0)).is_some() {
                Fit::Gpu
            } else if need.offload_gpu_bytes <= vram_usable.unwrap_or(0)
                && need.offload_ram_bytes <= ram_usable
            {
                Fit::Offload
            } else {
                Fit::TooBig
            }
        };
        let models: Vec<MediaModelInfo> = all
            .iter()
            .map(|spec| {
                let catalog = diffusion::catalog_model(&spec.id);
                let need = diffusion::memory_need(spec, spec.base_side, spec.base_side);
                let files: Vec<ComponentInfo> = spec
                    .slots
                    .iter()
                    .map(|slot| {
                        let component = catalog
                            .and_then(|m| m.components().find(|c| c.file_id() == slot.file_id));
                        ComponentInfo {
                            file: slot
                                .file_id
                                .rsplit('/')
                                .next()
                                .unwrap_or(&slot.file_id)
                                .to_string(),
                            repo: component.map(|c| c.repo.to_string()).unwrap_or_default(),
                            size_bytes: slot.size,
                            ready: slot_ready(&models_dir, slot),
                            shared: ready.iter().any(|other| {
                                other.id != spec.id
                                    && other.slots.iter().any(|o| o.file_id == slot.file_id)
                            }),
                        }
                    })
                    .collect();
                let quant = catalog.map(|m| m.quant.to_string()).unwrap_or_default();
                MediaModelInfo {
                    id: spec.id.clone(),
                    name: spec.name.clone(),
                    quant,
                    display_name: spec.display_name.clone(),
                    ready: files.iter().all(|f| f.ready),
                    missing_bytes: files
                        .iter()
                        .filter(|f| !f.ready)
                        .map(|f| f.size_bytes)
                        .sum(),
                    files,
                    download_bytes: spec.download_bytes(),
                    license: catalog.map(|m| m.license.to_string()).unwrap_or_default(),
                    license_url: catalog
                        .map(|m| m.license_url.to_string())
                        .unwrap_or_default(),
                    // Per i modelli aggiunti la licenza la sa l'utente.
                    commercial: catalog.is_none_or(|m| m.commercial),
                    steps: spec.steps,
                    cfg: spec.cfg,
                    negative: spec.negative,
                    base_side: spec.base_side,
                    max_megapixels: spec.max_megapixels,
                    size_multiple: spec.size_multiple,
                    fast: catalog.is_some_and(|m| m.fast),
                    vram_bytes: if need.gpu_bytes <= vram_usable.unwrap_or(u64::MAX) {
                        need.gpu_bytes
                    } else {
                        need.tiled_gpu_bytes
                    },
                    memory: need,
                    fit: fit_of(&need),
                    secs_per_step_mp: settings.timings.get(&spec.id).copied(),
                    uses: spec.uses.clone(),
                    user: catalog.is_none(),
                    reference: spec.reference,
                    mask_strength: spec.mask_strength,
                }
            })
            .collect();
        let recommended_by_use = [
            (ModelUse::EditImage, "editImage"),
            (ModelUse::Inpaint, "inpaint"),
            (ModelUse::Upscale, "upscale"),
        ]
        .into_iter()
        .filter_map(|(wanted, key)| {
            recommended_for(&models, wanted).map(|id| (key.to_string(), id.to_string()))
        })
        .collect();
        MediaStatus {
            build: diffusion::SD_CPP_BUILD,
            recommended_variant: if has_nvidia {
                SdVariant::Cuda
            } else {
                SdVariant::Vulkan
            },
            variants: SdVariant::ALL
                .into_iter()
                .map(|variant| SdVariantInfo {
                    variant,
                    download_bytes: variant.download_bytes(),
                })
                .collect(),
            engines,
            active,
            recommended_model: recommended_model(&models).map(str::to_string),
            recommended_by_use,
            models,
            memory: MediaMemory {
                ram_total_bytes: memory.ram_total_bytes,
                gpu_name: memory.gpu.as_ref().map(|g| g.name.clone()),
                vram_total_bytes: vram_total,
            },
            output_dir: self.media_output_dir().to_string_lossy().into_owned(),
            settings,
            has_nvidia,
        }
    }

    /// Ciò che si sta facendo: lavori, download, installazione.
    pub fn media_activity(&self) -> MediaActivity {
        let jobs = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|j| {
                let mut info = j.info.clone();
                if let Some(started) = j.started
                    && matches!(info.phase, JobPhase::Running)
                {
                    info.elapsed_secs = started.elapsed().as_secs_f64();
                }
                info
            })
            .collect();
        let server = self.media.server.try_lock().ok().and_then(|s| {
            s.as_ref().map(|s| MediaServerInfo {
                model_name: None,
                offload: s.config.offload,
            })
        });
        MediaActivity {
            jobs,
            downloads: self
                .media
                .downloads
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            installing: self.media.installing.try_lock().is_err(),
            install: self
                .media
                .install
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            server,
        }
    }

    /// I dispositivi che la versione in uso del motore vede. Si chiedono una
    /// volta per versione (avvia `sd-server --list-devices`).
    pub async fn media_devices(&self) -> Result<Vec<diffusion::Device>> {
        let installed = diffusion::find(&self.data_dir, self.media_settings().variant)
            .ok_or_else(|| {
                Error::msg("stable-diffusion.cpp non è installato: installalo dalla pagina Immagini e video.")
            })?;
        if let Some(known) = self
            .media
            .devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&installed.dir_name)
        {
            return Ok(known.clone());
        }
        let devices = diffusion::list_devices(&installed.exe).await?;
        self.media
            .devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(installed.dir_name, devices.clone());
        Ok(devices)
    }

    // ── Motore ──────────────────────────────────────────────────────────

    /// Scarica e installa una variante di stable-diffusion.cpp: la build
    /// fissata nell'app, oppure (`latest`) l'ultima pubblicata su GitHub.
    /// Avanzamento ed esito restano in [`Core::media_activity`].
    pub async fn install_sd(&self, variant: SdVariant, latest: bool) -> Result<()> {
        let _guard = self
            .media
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un'installazione è già in corso."))?;
        let build = if latest {
            self.latest_sd_release(false)
                .await
                .map(|r| r.0)
                .unwrap_or_default()
        } else {
            diffusion::SD_CPP_BUILD.to_string()
        };
        self.set_sd_install(Some(SdInstall {
            variant,
            build: build.clone(),
            progress: None,
            running: true,
            error: None,
        }));
        let result = self.install_sd_inner(variant, latest).await;
        if let Err(e) = &result {
            log::error(format!(
                "installazione di stable-diffusion.cpp {variant:?} non riuscita: {e}"
            ));
        }
        self.update_sd_install(|state| {
            state.running = false;
            state.error = result.as_ref().err().map(|e| e.to_string());
        });
        result
    }

    async fn install_sd_inner(&self, variant: SdVariant, latest: bool) -> Result<()> {
        let bin_dir = diffusion::bin_dir(&self.data_dir);
        std::fs::create_dir_all(&bin_dir)?;
        let on_progress =
            |progress| self.update_sd_install(|state| state.progress = Some(progress));
        if latest {
            let (tag, _, files) = self.latest_sd_release(false).await?;
            let files = variant.release_files(&tag, &files).ok_or_else(|| {
                Error::msg("La release più recente di stable-diffusion.cpp non ha i file per questa variante.")
            })?;
            let dir_name = format!("{tag}-{}", variant.id());
            let target = bin_dir.join(&dir_name);
            let _turn = self.media_idle(|c| c.exe.starts_with(&target)).await?;
            install::install_archives(
                &self.cloud_http,
                &bin_dir,
                &dir_name,
                &format!("https://github.com/leejet/stable-diffusion.cpp/releases/download/{tag}"),
                &files,
                on_progress,
            )
            .await?;
        } else {
            let target = bin_dir.join(variant.dir_name());
            let _turn = self.media_idle(|c| c.exe.starts_with(&target)).await?;
            install::install_archives(
                &self.cloud_http,
                &bin_dir,
                &variant.dir_name(),
                &SdVariant::release_url(),
                variant.files(),
                on_progress,
            )
            .await?;
        }
        let mut settings = self.media_settings();
        settings.variant = Some(variant);
        self.set_media_settings(&settings)
    }

    /// L'ultima release su GitHub: (tag, data, archivi con impronta).
    async fn latest_sd_release(
        &self,
        force: bool,
    ) -> Result<(String, Option<String>, Vec<local::update::ReleaseFile>)> {
        if !force
            && let Some((at, tag, date, files)) = self
                .media
                .release
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            && at.elapsed() < RELEASE_TTL
        {
            return Ok((tag, date, files));
        }
        let json = local::update::get(
            &self.cloud_http,
            diffusion::LATEST_RELEASE_API,
            4 * 1024 * 1024,
        )
        .await?;
        let release = local::update::read_release(&String::from_utf8_lossy(&json))?;
        let tag = release.tag_name.clone();
        let valid = diffusion::build_number(&tag).is_some()
            && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && tag.len() <= 64;
        if release.draft || !valid {
            return Err(Error::msg(format!(
                "release di stable-diffusion.cpp inattesa: {tag}"
            )));
        }
        let files = local::update::release_files(release.assets);
        *self.media.release.lock().unwrap_or_else(|e| e.into_inner()) = Some((
            std::time::Instant::now(),
            tag.clone(),
            release.published_at.clone(),
            files.clone(),
        ));
        Ok((tag, release.published_at, files))
    }

    /// C'è una build più recente della variante scelta?
    pub async fn check_sd_update(&self, force: bool) -> Result<SdUpdate> {
        let settings = self.media_settings();
        let installed = diffusion::find(&self.data_dir, settings.variant);
        let variant = settings
            .variant
            .or_else(|| installed.as_ref().and_then(|e| e.variant))
            .unwrap_or(SdVariant::Cuda);
        let current = diffusion::installed(&self.data_dir)
            .into_iter()
            .rev()
            .find(|e| e.variant == Some(variant))
            .map(|e| diffusion::build_of(&e.dir_name).to_string());
        let (tag, published_at, files) = self.latest_sd_release(force).await?;
        let archives = variant.release_files(&tag, &files);
        let newer =
            diffusion::build_number(&tag) > current.as_deref().and_then(diffusion::build_number);
        Ok(SdUpdate {
            variant,
            available: newer && archives.is_some(),
            download_bytes: archives
                .map(|f| f.iter().map(|a| a.size).sum())
                .unwrap_or(0),
            current,
            latest: tag,
            published_at,
        })
    }

    fn set_sd_install(&self, state: Option<SdInstall>) {
        *self.media.install.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }

    fn update_sd_install(&self, change: impl FnOnce(&mut SdInstall)) {
        if let Some(state) = self
            .media
            .install
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            change(state);
        }
    }

    pub fn dismiss_sd_install(&self) {
        let mut state = self.media.install.lock().unwrap_or_else(|e| e.into_inner());
        if state.as_ref().is_some_and(|s| !s.running) {
            *state = None;
        }
    }

    /// Elimina una versione installata, se non sta lavorando.
    pub async fn remove_sd(&self, dir_name: &str) -> Result<()> {
        let engine = diffusion::installed(&self.data_dir)
            .into_iter()
            .find(|e| e.dir_name == dir_name)
            .ok_or_else(|| {
                Error::msg("Questa versione di stable-diffusion.cpp non è installata.")
            })?;
        let _guard = self
            .media
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un'installazione è in corso: riprova quando finisce."))?;
        let _turn = self.media_idle(|c| c.exe == engine.exe).await?;
        std::fs::remove_dir_all(diffusion::bin_dir(&self.data_dir).join(&engine.dir_name))?;
        Ok(())
    }

    /// Prende il turno della coda, così nessun lavoro parte, e spegne il
    /// server se `matches` dice che usa ciò che si vuole toccare. Se un
    /// lavoro è al lavoro (o in coda), rifiuta.
    async fn media_idle(
        &self,
        matches: impl Fn(&ServerConfig) -> bool,
    ) -> Result<tokio::sync::MutexGuard<'_, ()>> {
        let turn = self.media.queue.try_lock().map_err(|_| {
            Error::msg("Un'immagine è in lavorazione: interrompila o aspetta che finisca.")
        })?;
        let mut server = self.media.server.lock().await;
        if server.as_ref().is_some_and(|s| matches(&s.config))
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
        Ok(turn)
    }

    /// Spegne `sd-server` se non lavora da un po' (dalla manutenzione): la
    /// memoria dei modelli torna libera.
    pub(crate) async fn stop_sd_if_idle(&self) {
        let idle = self
            .media
            .last_use
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed();
        if idle < diffusion::IDLE {
            return;
        }
        // Occupato vuol dire che sta lavorando.
        if let Ok(mut server) = self.media.server.try_lock()
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
    }

    /// Cancella i file `.part` rimasti se l'app si è chiusa a metà di un
    /// salvataggio. Solo a coda vuota e solo i nomi che dà l'app.
    pub(crate) fn clean_media_parts(&self) {
        let Ok(_turn) = self.media.queue.try_lock() else {
            return;
        };
        for entry in std::fs::read_dir(self.media_output_dir())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            if is_media_part(&name.to_string_lossy()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        // Le maschere che nessuna voce della galleria usa, dopo un giorno
        // (prima possono servire a "Riprova" di un lavoro non riuscito).
        let day = std::time::Duration::from_secs(24 * 60 * 60);
        for entry in std::fs::read_dir(self.media_masks_dir())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > day);
            let ours = name.len() == 28
                && name.ends_with(".png")
                && name[..24].bytes().all(|b| b.is_ascii_hexdigit());
            if ours && old && !self.store().media_request_mentions(&name).unwrap_or(true) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    // ── Modelli ─────────────────────────────────────────────────────────

    /// Scarica i file che mancano a un modello del catalogo, uno dopo
    /// l'altro. Termina a download concluso; l'avanzamento è in
    /// [`Core::media_activity`], con l'identificatore del modello.
    pub async fn download_media_model(&self, id: &str) -> Result<()> {
        let model = diffusion::catalog_model(id)
            .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;
        let models_dir = diffusion::models_dir(&self.data_dir);
        let missing: Vec<&diffusion::Component> = model
            .components()
            .filter(|c| !diffusion::component_ready(&models_dir, c))
            .collect();
        if missing.is_empty() {
            return Err(Error::msg(format!(
                "{} è già scaricato.",
                model.display_name()
            )));
        }
        // Un file che sta scaricando un altro modello non si scarica due volte.
        let busy: Vec<String> = self
            .media
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|d| d.phase == DownloadPhase::Downloading)
            .filter_map(|d| diffusion::catalog_model(&d.id))
            .flat_map(|m| m.components().map(|c| c.file_id()))
            .collect();
        if missing.iter().any(|c| busy.contains(&c.file_id())) {
            return Err(Error::msg(
                "Un file di questo modello si sta già scaricando con un altro: aspetta che finisca.",
            ));
        }
        let total: u64 = missing.iter().map(|c| c.size).sum();
        let cancel = Arc::new(Notify::new());
        {
            let mut all = self
                .media
                .downloads
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            all.retain(|d| d.id != id);
            all.push(DownloadState {
                id: id.to_string(),
                repo: missing[0].repo.to_string(),
                file: missing[0].file.to_string(),
                done_bytes: 0,
                total_bytes: total,
                phase: DownloadPhase::Downloading,
                error: None,
                unverified: false,
            });
            self.media
                .download_cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), cancel.clone());
        }
        let mut before = 0u64;
        let mut result: Result<DownloadEnd> = Ok(DownloadEnd::Cancelled);
        for component in &missing {
            let dir = models_dir.join(component.category);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                result = Err(e.into());
                break;
            }
            self.update_media_download(id, |state| {
                state.repo = component.repo.to_string();
                state.file = component.file.to_string();
            });
            let part = HubPart {
                path: component.path.to_string(),
                size_bytes: component.size,
                sha256: Some(component.sha256.to_string()),
            };
            result = hub::download_piece(
                &self.cloud_http,
                component.repo,
                &part,
                &dir,
                component.file,
                cancel.clone(),
                |done| self.update_media_download(id, |state| state.done_bytes = before + done),
            )
            .await;
            if !matches!(result, Ok(DownloadEnd::Completed(_))) {
                break;
            }
            before += component.size;
        }
        self.media
            .download_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.update_media_download(id, |state| match &result {
            Ok(DownloadEnd::Completed(_)) => state.phase = DownloadPhase::Done,
            Ok(DownloadEnd::Cancelled) => state.phase = DownloadPhase::Cancelled,
            Err(e) => {
                state.phase = DownloadPhase::Failed;
                state.error = Some(e.to_string());
            }
        });
        if let Err(e) = &result {
            log::error(format!(
                "download del modello di immagini {id} non riuscito: {e}"
            ));
        }
        // Il primo modello scaricato per un uso diventa quello in uso.
        if matches!(result, Ok(DownloadEnd::Completed(_))) {
            let mut settings = self.media_settings();
            let slot = match model.uses.first() {
                Some(ModelUse::EditImage) => &mut settings.edit_model,
                Some(ModelUse::Inpaint) => &mut settings.inpaint_model,
                Some(ModelUse::Upscale) => &mut settings.upscale_model,
                _ => &mut settings.model,
            };
            let chosen_ready = slot
                .as_deref()
                .and_then(|chosen| self.media_model(chosen))
                .is_some_and(|m| self.media_model_ready(&m));
            if !chosen_ready {
                *slot = Some(id.to_string());
                self.write_media_settings(&settings)?;
            }
        }
        result.map(|_| ())
    }

    fn update_media_download(&self, id: &str, change: impl FnOnce(&mut DownloadState)) {
        if let Some(state) = self
            .media
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
            .find(|d| d.id == id)
        {
            change(state);
        }
    }

    /// Interrompe un download; il file parziale resta per riprendere.
    pub fn cancel_media_download(&self, id: &str) {
        if let Some(cancel) = self
            .media
            .download_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            cancel.notify_one();
        }
    }

    pub fn dismiss_media_download(&self, id: &str) {
        self.media
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|d| d.id != id || d.phase == DownloadPhase::Downloading);
    }

    /// Cancella dal disco i file di un modello, tranne quelli che servono a
    /// un altro modello scaricato (il VAE in comune, per esempio).
    pub async fn remove_media_model(&self, id: &str) -> Result<()> {
        let Some(model) = diffusion::catalog_model(id) else {
            return self.remove_user_media_model(id).await;
        };
        if self
            .media
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|d| d.id == id && d.phase == DownloadPhase::Downloading)
        {
            return Err(Error::msg(
                "Il modello si sta scaricando: interrompi prima il download.",
            ));
        }
        // Il server acceso può avere i file aperti.
        let _turn = self.media_idle(|_| true).await?;
        *self
            .media
            .server_model
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let models_dir = diffusion::models_dir(&self.data_dir);
        let keep: Vec<String> = self
            .all_media_models()
            .into_iter()
            .filter(|m| m.id != id && self.media_model_ready(m))
            .flat_map(|m| m.slots.into_iter().map(|s| s.file_id))
            .collect();
        for component in model.components() {
            if keep.contains(&component.file_id()) {
                continue;
            }
            let path = component.path_in(&models_dir);
            for file in [
                path.clone(),
                path.with_file_name(format!("{}.part", component.file)),
            ] {
                if file.is_file() {
                    std::fs::remove_file(&file)?;
                }
            }
        }
        let mut settings = self.media_settings();
        forget_model_choice(&mut settings, id);
        self.write_media_settings(&settings)
    }

    // ── Modelli e LoRA aggiunti dall'utente ─────────────────────────────

    /// Aggiunge un modello scelto dall'utente: il file entra nella cartella
    /// dei modelli con un collegamento fisso (niente spazio in più) se sta
    /// sullo stesso disco, altrimenti con una copia. L'originale non si tocca.
    pub async fn add_media_model(
        &self,
        path: &str,
        kind: UserModelKind,
        base: Option<String>,
        name: &str,
    ) -> Result<String> {
        let base = match kind {
            UserModelKind::Variant => {
                let base = base.ok_or_else(|| {
                    Error::msg("Scegli il modello del catalogo da cui prendere gli altri file.")
                })?;
                let model = diffusion::catalog_model(&base)
                    .filter(|m| {
                        m.uses.contains(&ModelUse::CreateImage)
                            || m.uses.contains(&ModelUse::EditImage)
                    })
                    .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;
                Some(model.id.to_string())
            }
            _ => None,
        };
        let category = match kind {
            UserModelKind::Sd1 | UserModelKind::Sdxl => "checkpoints",
            UserModelKind::Variant => {
                let model = diffusion::catalog_model(base.as_deref().unwrap_or_default())
                    .expect("controllato");
                main_slot(model.slots.iter().map(|(slot, c)| (*slot, c.category)))
                    .map(|(_, category)| category)
                    .ok_or_else(|| {
                        Error::msg("Questo modello non ha un file principale da sostituire.")
                    })?
            }
        };
        let (file, size) = self
            .import_model_file(path, category, MODEL_EXTENSIONS)
            .await?;
        let mut settings = self.media_settings();
        let id = next_user_id(settings.user_models.iter().map(|u| u.id.as_str()), "user-");
        let name = clean_name(name, &file);
        settings.user_models.push(UserModel {
            id: id.clone(),
            name,
            kind,
            file,
            size,
            base,
        });
        self.write_media_settings(&settings)?;
        Ok(id)
    }

    async fn remove_user_media_model(&self, id: &str) -> Result<()> {
        let mut settings = self.media_settings();
        let user = settings
            .user_models
            .iter()
            .find(|u| u.id == id)
            .cloned()
            .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;
        let spec = user_model_spec(&user);
        let _turn = self.media_idle(|_| true).await?;
        *self
            .media
            .server_model
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        // Il file proprio (il primo slot sostituito o il checkpoint); quelli
        // presi dal catalogo restano.
        if let Some(own) = spec.as_ref().and_then(|s| own_slot(s, &user)) {
            let path = diffusion::models_dir(&self.data_dir).join(&own.file_id);
            let used_elsewhere = settings
                .user_models
                .iter()
                .filter(|u| u.id != id)
                .any(|u| u.file == user.file);
            if path.is_file() && !used_elsewhere {
                std::fs::remove_file(&path)?;
            }
        }
        settings.user_models.retain(|u| u.id != id);
        forget_model_choice(&mut settings, id);
        self.write_media_settings(&settings)
    }

    /// Aggiunge un LoRA scelto dall'utente (come i modelli: collegamento o copia).
    pub async fn add_media_lora(&self, path: &str, name: &str) -> Result<String> {
        let (file, size) = self
            .import_model_file(path, diffusion::LORAS, LORA_EXTENSIONS)
            .await?;
        let mut settings = self.media_settings();
        let id = next_user_id(settings.loras.iter().map(|l| l.id.as_str()), "lora-");
        let name = clean_name(name, &file);
        settings.loras.push(UserLora {
            id: id.clone(),
            name,
            file,
            size,
        });
        self.write_media_settings(&settings)?;
        Ok(id)
    }

    pub async fn remove_media_lora(&self, id: &str) -> Result<()> {
        let mut settings = self.media_settings();
        let lora = settings
            .loras
            .iter()
            .find(|l| l.id == id)
            .cloned()
            .ok_or_else(|| Error::msg("Questo LoRA non c'è più."))?;
        // Un lavoro in corso può averlo aperto.
        let _turn = self.media_idle(|_| false).await?;
        let path = diffusion::models_dir(&self.data_dir)
            .join(diffusion::LORAS)
            .join(&lora.file);
        if path.is_file() {
            std::fs::remove_file(&path)?;
        }
        settings.loras.retain(|l| l.id != id);
        self.write_media_settings(&settings)
    }

    /// Porta un file dell'utente in `models/diffusion/<categoria>/`, con un
    /// nome libero. Restituisce nome e dimensione.
    async fn import_model_file(
        &self,
        path: &str,
        category: &str,
        extensions: &[&str],
    ) -> Result<(String, u64)> {
        let source = PathBuf::from(path);
        let meta =
            std::fs::metadata(&source).map_err(|_| Error::msg("Il file scelto non esiste."))?;
        let extension = source
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !meta.is_file() || !extensions.contains(&extension.as_str()) {
            return Err(Error::msg(format!(
                "Scegli un file {}.",
                extensions
                    .iter()
                    .map(|e| format!(".{e}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        if meta.len() < 1024 * 1024 {
            return Err(Error::msg(
                "Il file scelto è troppo piccolo per essere un modello.",
            ));
        }
        let dir = diffusion::models_dir(&self.data_dir).join(category);
        std::fs::create_dir_all(&dir)?;
        let stem = safe_file_stem(&source);
        let mut name = format!("{stem}.{extension}");
        let mut n = 2;
        while dir.join(&name).exists() {
            name = format!("{stem}-{n}.{extension}");
            n += 1;
        }
        let target = dir.join(&name);
        let size = meta.len();
        tokio::task::spawn_blocking(move || -> Result<()> {
            if std::fs::hard_link(&source, &target).is_ok() {
                return Ok(());
            }
            let part = target.with_extension(format!("{extension}.part"));
            let copied =
                std::fs::copy(&source, &part).and_then(|_| std::fs::rename(&part, &target));
            if copied.is_err() {
                let _ = std::fs::remove_file(&part);
            }
            Ok(copied?)
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        Ok((name, size))
    }

    // ── Lavori ──────────────────────────────────────────────────────────

    /// Mette in coda un lavoro di immagini e restituisce il suo numero.
    pub fn start_image_job(self: &Arc<Self>, request: &ImageRequest) -> Result<u64> {
        let request = self.checked_image_request(request)?;
        let model = self.media_model(&request.model).expect("controllato");
        let id = self.media.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(Cancel::default());
        let megapixels = f64::from(request.width) * f64::from(request.height) / 1_000_000.0;
        let upscale = request.mode == EditMode::Upscale;
        let steps = if upscale {
            0
        } else {
            request.steps.unwrap_or(model.steps)
        };
        let settings = self.media_settings();
        let estimate_secs = settings
            .timings
            .get(&model.id)
            .filter(|_| !upscale)
            .map(|per_step| {
                let overhead = settings
                    .timings
                    .get(&overhead_key(&model.id))
                    .copied()
                    .unwrap_or(0.0);
                (per_step * f64::from(steps) + overhead) * megapixels * f64::from(request.count)
            });
        {
            let mut jobs = self.media.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let finished =
                |j: &MediaJob| !matches!(j.info.phase, JobPhase::Queued | JobPhase::Running);
            if jobs.iter().filter(|j| finished(j)).count() >= MAX_FINISHED_JOBS
                && let Some(oldest) = jobs.iter().position(finished)
            {
                jobs.remove(oldest);
            }
            jobs.push(MediaJob {
                info: MediaJobInfo {
                    id,
                    phase: JobPhase::Queued,
                    model_name: model.display_name.clone(),
                    stage: String::new(),
                    image: 0,
                    step: 0,
                    steps,
                    elapsed_secs: 0.0,
                    estimate_secs,
                    error: None,
                    memory_choice: None,
                    results: Vec::new(),
                    preview_rev: 0,
                    offload: request.memory == MemoryMode::Offload,
                    freed_gpu: false,
                    request,
                },
                cancel: cancel.clone(),
                preview: None,
                started: None,
            });
        }
        let core = self.clone();
        tokio::spawn(async move {
            let result = core.run_image_job(id, cancel.clone()).await;
            core.update_media_job(id, |job| {
                job.info.phase = match &result {
                    Ok(()) if cancel.is_cancelled() => JobPhase::Cancelled,
                    Ok(()) => JobPhase::Done,
                    Err(e) => {
                        job.info.error = Some(e.to_string());
                        JobPhase::Failed
                    }
                };
                // L'anteprima serve solo mentre lavora.
                job.preview = None;
                if let Some(started) = job.started {
                    job.info.elapsed_secs = started.elapsed().as_secs_f64();
                    log::info(format!(
                        "immagini {:?} ({:?}): {} con {} in {:.0} s",
                        job.info.phase,
                        job.info.request.mode,
                        job.info.results.len(),
                        job.info.model_name,
                        job.info.elapsed_secs
                    ));
                }
            });
            *core
                .media
                .last_use
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
        });
        Ok(id)
    }

    /// La richiesta con i valori mancanti presi dal modello, le misure
    /// portate al multiplo che il modello vuole e, per "Modifica", la misura
    /// dell'immagine da modificare. La maschera dipinta finisce in un file.
    fn checked_image_request(&self, request: &ImageRequest) -> Result<ImageRequest> {
        let mut request = request.clone();
        let settings = self.media_settings();
        let wanted = match request.mode {
            EditMode::Create => ModelUse::CreateImage,
            EditMode::Instruct => ModelUse::EditImage,
            EditMode::Inpaint | EditMode::Outpaint => ModelUse::Inpaint,
            EditMode::Upscale => ModelUse::Upscale,
        };
        let usable = |m: &ModelSpec| match wanted {
            ModelUse::Inpaint => m.can_inpaint(),
            other => m.can(other),
        };
        if request.model.is_empty() {
            // Quello scelto per quest'uso, se no il primo scaricato (come fa
            // la pagina).
            let chosen = match request.mode {
                EditMode::Create => settings.model.clone(),
                EditMode::Instruct => settings.edit_model.clone(),
                EditMode::Inpaint | EditMode::Outpaint => settings.inpaint_model.clone(),
                EditMode::Upscale => settings.upscale_model.clone(),
            };
            request.model = chosen
                .filter(|id| self.media_model(id).is_some_and(|m| usable(&m)))
                .or_else(|| {
                    self.all_media_models()
                        .into_iter()
                        .find(|m| usable(m) && self.media_model_ready(m))
                        .map(|m| m.id)
                })
                .unwrap_or_default();
        }
        let model = self.media_model(&request.model).ok_or_else(|| {
            Error::msg("Scegli o scarica un modello di immagini dalla pagina Immagini e video.")
        })?;
        if !usable(&model) {
            return Err(Error::msg(format!(
                "{} non sa fare questo lavoro: scegline un altro.",
                model.display_name
            )));
        }
        if !self.media_model_ready(&model) {
            return Err(Error::msg(format!(
                "{} non è ancora scaricato: scaricalo dalla pagina Immagini e video.",
                model.display_name
            )));
        }
        request.prompt = request.prompt.trim().to_string();
        let needs_prompt = matches!(
            request.mode,
            EditMode::Create | EditMode::Instruct | EditMode::Inpaint
        );
        if needs_prompt && request.prompt.is_empty() {
            return Err(Error::msg(match request.mode {
                EditMode::Create => "Scrivi che cosa creare.",
                EditMode::Instruct => "Scrivi che cosa cambiare.",
                _ => "Scrivi che cosa mettere nella zona dipinta.",
            }));
        }
        if !model.negative {
            request.negative_prompt.clear();
        }
        request.count = request.count.clamp(1, MAX_IMAGES_PER_JOB);
        request.steps = request.steps.map(|s| s.clamp(1, 1000));
        request.cfg = request
            .cfg
            .map(|c| c.clamp(0.0, 30.0))
            .filter(|c| c.is_finite());
        request.strength = request
            .strength
            .filter(|s| s.is_finite())
            .map(|s| s.clamp(0.0, 1.0));
        // I LoRA devono esserci ancora.
        for lora in &mut request.loras {
            if !settings.loras.iter().any(|l| l.id == lora.id) {
                return Err(Error::msg(
                    "Un LoRA scelto non c'è più: toglilo dal modulo.",
                ));
            }
            lora.weight = if lora.weight.is_finite() {
                lora.weight.clamp(-4.0, 4.0)
            } else {
                1.0
            };
        }
        if request.mode == EditMode::Create {
            request.source_image = None;
            request.mask_png = None;
            request.mask_file = None;
            // 64–4096 sono i limiti di `sd-server`, non del PC.
            let side = |v: u32| {
                diffusion::align(
                    if v == 0 { model.base_side } else { v },
                    model.size_multiple,
                )
                .clamp(64, 4096)
            };
            request.width = side(request.width);
            request.height = side(request.height);
            if let Some(path) = &request.init_image {
                check_input_file(path, "L'immagine di partenza non esiste più.")?;
            }
            return Ok(request);
        }

        // "Modifica": l'immagine da modificare, e la misura di lavoro.
        request.init_image = None;
        let source = request
            .source_image
            .clone()
            .ok_or_else(|| Error::msg("Scegli l'immagine da modificare."))?;
        check_input_file(&source, "L'immagine da modificare non esiste più.")?;
        let header = read_head(&source)?;
        let (source_w, source_h) = picture::size_of(&header)?;
        let area = f64::from(model.base_side) * f64::from(model.base_side);
        match request.mode {
            EditMode::Upscale => {
                request.scale = if request.scale == 2 { 2 } else { 4 };
                request.count = 1;
                request.width = source_w * request.scale;
                request.height = source_h * request.scale;
                request.loras.clear();
            }
            EditMode::Outpaint => {
                let e = request.expand;
                if e.is_empty() {
                    return Err(Error::msg("Scegli di quanto allargare almeno un lato."));
                }
                // Un lato nuovo non più grande di 4 volte l'immagine: oltre, il
                // modello non avrebbe niente da cui partire.
                let limit_w = source_w.saturating_mul(4);
                let limit_h = source_h.saturating_mul(4);
                if e.left + e.right > limit_w || e.top + e.bottom > limit_h {
                    return Err(Error::msg(
                        "Si può allargare al massimo di 4 volte la misura dell'immagine per lato.",
                    ));
                }
                let (w, h) = picture::working_size(
                    source_w + e.left + e.right,
                    source_h + e.top + e.bottom,
                    area,
                    model.size_multiple,
                );
                (request.width, request.height) = (w, h);
            }
            _ => {
                let (w, h) = picture::working_size(source_w, source_h, area, model.size_multiple);
                (request.width, request.height) = (w, h);
            }
        }
        if request.mode == EditMode::Inpaint {
            if let Some(png) = request.mask_png.take() {
                request.mask_file = Some(self.save_mask(&png, source_w, source_h)?);
            }
            let file = request
                .mask_file
                .as_deref()
                .ok_or_else(|| Error::msg("Dipingi la zona da rifare."))?;
            let masks = self.media_masks_dir();
            let path = Path::new(file);
            if path.parent() != Some(masks.as_path()) || !path.is_file() {
                return Err(Error::msg(
                    "La maschera di questa modifica non c'è più: dipingila di nuovo.",
                ));
            }
        } else {
            request.mask_png = None;
            request.mask_file = None;
        }
        Ok(request)
    }

    fn media_masks_dir(&self) -> PathBuf {
        self.data_dir.join("media-masks")
    }

    /// Salva la maschera dipinta (PNG in base64) in `media-masks/`, con il
    /// nome dato dalla sua impronta: due lavori con la stessa maschera
    /// usano lo stesso file.
    fn save_mask(&self, png_base64: &str, width: u32, height: u32) -> Result<String> {
        use base64::Engine;
        use sha2::Digest;
        let data = png_base64
            .split_once("base64,")
            .map_or(png_base64, |(_, data)| data);
        if data.len() > 64 * 1024 * 1024 {
            return Err(Error::msg("La maschera è troppo grande."));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|_| Error::msg("La maschera non è un PNG valido."))?;
        let (mask, w, h) = picture::mask_from_png(&bytes)?;
        if (w, h) != (width, height) {
            return Err(Error::msg(
                "La maschera non ha la misura dell'immagine: dipingila di nuovo.",
            ));
        }
        if mask.iter().all(|&v| v < 128) {
            return Err(Error::msg("Dipingi la zona da rifare."));
        }
        let png = picture::encode_mask(&mask, w, h)?;
        let digest = sha2::Sha256::digest(&png);
        let name: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
        let dir = self.media_masks_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}.png"));
        if !path.is_file() {
            std::fs::write(&path, &png)?;
        }
        Ok(path.to_string_lossy().into_owned())
    }

    fn update_media_job(&self, id: u64, change: impl FnOnce(&mut MediaJob)) {
        if let Some(job) = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
            .find(|j| j.info.id == id)
        {
            change(job);
        }
    }

    /// Ferma un lavoro (in coda o al lavoro).
    pub fn cancel_media_job(&self, id: u64) {
        if let Some(job) = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
        {
            job.cancel.cancel();
        }
    }

    /// Toglie un lavoro dall'elenco, fermandolo se serve.
    pub fn dismiss_media_job(&self, id: u64) {
        self.cancel_media_job(id);
        self.media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|j| j.info.id != id);
    }

    /// L'ultima anteprima di un lavoro in corso (PNG).
    pub fn media_job_preview(&self, id: u64) -> Option<Vec<u8>> {
        self.media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
            .and_then(|j| j.preview.clone())
    }

    /// Svolge un lavoro: aspetta il turno, controlla la memoria, lavora.
    async fn run_image_job(&self, id: u64, cancel: Arc<Cancel>) -> Result<()> {
        let _turn = tokio::select! {
            turn = self.media.queue.lock() => turn,
            _ = cancel.cancelled() => return Ok(()),
        };
        let request = {
            let jobs = self.media.jobs.lock().unwrap_or_else(|e| e.into_inner());
            jobs.iter()
                .find(|j| j.info.id == id)
                .map(|j| j.info.request.clone())
                .ok_or_else(|| Error::msg("Lavoro tolto."))?
        };
        let model = self
            .media_model(&request.model)
            .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;
        let settings = self.media_settings();
        let installed = diffusion::find(&self.data_dir, settings.variant).ok_or_else(|| {
            Error::msg(
                "stable-diffusion.cpp non è installato: installalo dalla pagina Immagini e video.",
            )
        })?;
        self.update_media_job(id, |job| {
            job.info.phase = JobPhase::Running;
            job.info.stage = "preparing".into();
            job.started = Some(std::time::Instant::now());
        });
        if request.mode == EditMode::Upscale {
            return self
                .run_upscale(id, &model, &request, &installed, &settings, &cancel)
                .await;
        }
        let cpu =
            installed.variant == Some(SdVariant::Cpu) || settings.device.as_deref() == Some("CPU");
        let config = ServerConfig {
            exe: installed.exe.clone(),
            models_dir: diffusion::models_dir(&self.data_dir),
            offload: request.memory == MemoryMode::Offload,
            device: settings.device.clone(),
        };
        // Liberare la GPU: i modelli di chat si scaricano e, alla fine,
        // si ricaricano com'erano.
        let mut restore = Vec::new();
        if request.memory == MemoryMode::FreeGpu {
            restore = self.loaded_models();
            if !restore.is_empty() {
                self.unload_model().await;
                self.update_media_job(id, |job| job.info.freed_gpu = true);
            }
        }
        // Il VAE a riquadri dà la stessa immagine con molta meno memoria: si
        // usa quando l'immagine intera non entra.
        let vae_tiling = match request.memory {
            _ if cpu => false,
            MemoryMode::Offload => true,
            MemoryMode::Auto => match self.media_memory_plan(&model, &config, &request).await? {
                MemoryPlan::Full => false,
                MemoryPlan::Tiled => true,
                MemoryPlan::TooBig(choice) => {
                    let message = memory_notice(&choice);
                    self.update_media_job(id, |job| job.info.memory_choice = Some(choice));
                    return Err(message);
                }
            },
            // Con la GPU libera si prova comunque: se non basta, a riquadri.
            // (Senza `?`: i modelli di chat scaricati vanno ricaricati comunque.)
            MemoryMode::FreeGpu => !matches!(
                self.media_memory_plan(&model, &config, &request).await,
                Ok(MemoryPlan::Full)
            ),
        };
        let result = self
            .generate_images(id, &model, &request, config, vae_tiling, &settings, &cancel)
            .await;
        if !restore.is_empty() {
            // La GPU torna ai modelli di chat: il server non tiene la sua parte
            // per i 5 minuti di attesa.
            if let Some(server) = self.media.server.lock().await.take() {
                server.stop().await;
            }
        }
        for loaded in restore {
            let options = LoadOptions {
                force: true,
                replace_others: false,
                make_primary: false,
            };
            if let Err(e) = self
                .load_model_with(&loaded.model_path, &loaded.params, options)
                .await
            {
                log::error(format!(
                    "{} non si è ricaricato dopo le immagini: {e}",
                    loaded.model_name
                ));
            }
        }
        result
    }

    /// Ingrandisce con `sd-cli` (ESRGAN ×4; per ×2 si dimezza il risultato).
    async fn run_upscale(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        installed: &diffusion::InstalledSd,
        settings: &MediaSettings,
        cancel: &Cancel,
    ) -> Result<()> {
        let cli = installed.cli();
        if !cli.is_file() {
            return Err(Error::msg(
                "Questa versione di stable-diffusion.cpp non ha sd-cli: reinstallala dalla pagina Immagini e video.",
            ));
        }
        let source = PathBuf::from(request.source_image.as_deref().unwrap_or_default());
        let models_dir = diffusion::models_dir(&self.data_dir);
        let weights = model
            .slots
            .first()
            .map(|s| models_dir.join(&s.file_id))
            .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;
        // Il risultato ×4 sta tutto in memoria (anche per il ×2): se la RAM
        // libera non basta lo si dice prima, invece di bloccare il PC.
        let (w, h) = picture::size_of(&read_head(&source.to_string_lossy())?)?;
        let big_pixels = u64::from(w) * 4 * u64::from(h) * 4;
        let memory = tokio::task::spawn_blocking(sysmon::snapshot)
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let ram_need = big_pixels * 12;
        if ram_need > memory.ram_available_bytes {
            return Err(Error::msg(format!(
                "Per ingrandire questa immagine servono circa {} GB di RAM libera e ce ne sono {} GB: chiudi qualche programma o ingrandisci un'immagine più piccola.",
                gib(ram_need),
                gib(memory.ram_available_bytes)
            )));
        }
        // Se il server tiene un modello sulla GPU e la VRAM libera non basta
        // a ESRGAN, si spegne (si riaccende al prossimo lavoro).
        let need = diffusion::memory_need(model, w, h).gpu_bytes;
        if memory.gpu.as_ref().is_some_and(|g| g.free_bytes < need)
            && let Some(server) = self.media.server.lock().await.take()
        {
            server.stop().await;
        }
        let tmp = self.data_dir.join("tmp").join("stable-diffusion");
        std::fs::create_dir_all(&tmp)?;
        let output = tmp.join(format!("upscale-{id}.png"));
        let _cleanup = RemoveOnDrop(output.clone());
        self.update_media_job(id, |job| job.info.stage = "upscaling".into());
        let log = log::dir(&self.data_dir).join(SD_CLI_LOG);
        let device = settings.device.as_deref();
        let finished = diffusion::upscale(
            &cli,
            &weights,
            &source,
            &output,
            device,
            &log,
            cancel,
            |done, total| {
                self.update_media_job(id, |job| {
                    job.info.step = done;
                    job.info.steps = total;
                });
            },
        )
        .await?;
        if !finished {
            return Ok(());
        }
        let scale = request.scale;
        let png = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            let bytes = std::fs::read(&output)?;
            if scale == 4 {
                return Ok(bytes);
            }
            let big = picture::decode(&bytes)?;
            let half = picture::resize(&big, big.width / 2, big.height / 2);
            picture::encode_png(&half)
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        self.save_images(id, model, request, None, 0, 0.0, settings, vec![png])
            .await
    }

    /// Come entra il lavoro nella VRAM libera, con il margine dell'ADR 0029
    /// se ci sono modelli di chat: intero, con il VAE a riquadri, o per
    /// niente (allora la pagina chiede che cosa fare). Se il server ha già il
    /// modello in memoria, i suoi pesi contano come liberi. Senza una misura
    /// (nessuna GPU NVIDIA letta) non si blocca, ma si lavora a riquadri.
    async fn media_memory_plan(
        &self,
        model: &ModelSpec,
        config: &ServerConfig,
        request: &ImageRequest,
    ) -> Result<MemoryPlan> {
        let resident = {
            let mut server = self.media.server.lock().await;
            let same_model = self
                .media
                .server_model
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                == Some(model.id.as_str());
            let reusable = same_model
                && server
                    .as_mut()
                    .is_some_and(|s| s.config == *config && s.alive());
            if !reusable && let Some(old) = server.take() {
                // Si spegne ora, così la sua VRAM conta come libera.
                old.stop().await;
            }
            if reusable { model.download_bytes() } else { 0 }
        };
        let need = diffusion::memory_need(model, request.width, request.height);
        let others = !self.loaded_models().is_empty();
        let memory = tokio::task::spawn_blocking(sysmon::snapshot)
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let Some(gpu) = memory.gpu else {
            return Ok(MemoryPlan::Tiled);
        };
        let reserve = if others {
            local::pool::vram_reserve(gpu.total_bytes)
        } else {
            0
        };
        let free = (gpu.free_bytes + resident).saturating_sub(reserve);
        Ok(
            plan_for(&need, free).unwrap_or(MemoryPlan::TooBig(MemoryChoice {
                need_bytes: need.tiled_gpu_bytes,
                free_bytes: free,
                can_free_gpu: others,
                offload_gpu_bytes: need.offload_gpu_bytes,
                offload_ram_bytes: need.offload_ram_bytes,
                ram_available_bytes: memory.ram_available_bytes,
            })),
        )
    }

    /// Avvia (o riavvia) il server, manda il lavoro, ne segue l'avanzamento e
    /// salva le immagini.
    #[allow(clippy::too_many_arguments)]
    async fn generate_images(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        config: ServerConfig,
        vae_tiling: bool,
        settings: &MediaSettings,
        cancel: &Cancel,
    ) -> Result<()> {
        let inputs = {
            let request = request.clone();
            let mask_strength = model.mask_strength;
            tokio::task::spawn_blocking(move || prepare_inputs(&request, mask_strength))
                .await
                .map_err(|e| Error::msg(e.to_string()))??
        };
        let loras: Vec<(String, f32)> = request
            .loras
            .iter()
            .filter_map(|choice| {
                settings
                    .loras
                    .iter()
                    .find(|l| l.id == choice.id)
                    .map(|l| (l.file.clone(), choice.weight))
            })
            .collect();
        let seed = match request.seed {
            Some(seed) => seed.clamp(0, i64::from(u32::MAX)),
            None => random_seed()?,
        };
        let steps = request.steps.unwrap_or(model.steps);
        let cfg = request.cfg.unwrap_or(model.cfg);
        let mut server = self.media.server.lock().await;
        let same_model = self
            .media
            .server_model
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(model.id.as_str());
        // Un server appena avviato carica il modello durante il lavoro: quel
        // tempo non va nelle stime dei prossimi.
        let fresh = !same_model
            || server
                .as_mut()
                .is_none_or(|s| s.config != config || !s.alive());
        if fresh {
            if let Some(old) = server.take() {
                old.stop().await;
            }
            self.update_media_job(id, |job| job.info.stage = "starting".into());
            let log = log::dir(&self.data_dir).join(SD_LOG);
            let tmp = self.data_dir.join("tmp").join("stable-diffusion");
            let started = tokio::select! {
                started = SdServer::start(&self.http, config.clone(), &tmp, &log) => started?,
                _ = cancel.cancelled() => return Ok(()),
            };
            *server = Some(started);
            *self
                .media
                .server_model
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(model.id.clone());
        }
        let running = server.as_ref().expect("appena avviato");
        let body = diffusion::image_body(&diffusion::ImageRequest {
            model,
            prompt: &request.prompt,
            negative_prompt: &request.negative_prompt,
            width: request.width,
            height: request.height,
            count: request.count,
            seed,
            steps,
            cfg,
            init_image: inputs.init.as_deref().map(|bytes| (bytes, inputs.strength)),
            vae_tiling,
            ref_images: inputs.refs.iter().map(Vec::as_slice).collect(),
            mask: inputs.mask.as_deref(),
            loras: &loras,
        });
        let remote = running.submit_image(&self.http, &body).await?;

        let mut last_preview = (0, 0);
        let mut sampling_secs = 0.0f64;
        let mut last_poll = std::time::Instant::now();
        let mut was_sampling = false;
        let job = loop {
            tokio::select! {
                _ = tokio::time::sleep(POLL) => {}
                _ = cancel.cancelled() => {
                    running.cancel(&self.http, &remote).await;
                    if !running.wait_cancelled(&self.http, &remote).await
                        && let Some(stuck) = server.take()
                    {
                        // Non si ferma: si chiude, la memoria torna libera.
                        stuck.stop().await;
                    }
                    return Ok(());
                }
            }
            let job = match running.job(&self.http, &remote).await {
                Ok(job) => job,
                Err(e) => {
                    let log = log::dir(&self.data_dir).join(SD_LOG);
                    let Some(mut dead) = server.take() else {
                        return Err(e);
                    };
                    // Il processo può metterci un attimo a chiudersi del tutto.
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let crashed = !dead.alive();
                    dead.stop().await;
                    if !crashed {
                        return Err(Error::msg(format!("{e}\n{}", sd_log_tail(&log))));
                    }
                    // Quasi sempre è la memoria finita (la decodifica del VAE è
                    // il picco): la pagina offre le stesse scelte di prima.
                    let need = diffusion::memory_need(model, request.width, request.height);
                    let others = !self.loaded_models().is_empty();
                    self.update_media_job(id, |job| {
                        job.info.memory_choice = Some(MemoryChoice {
                            need_bytes: need.tiled_gpu_bytes,
                            free_bytes: 0,
                            can_free_gpu: others,
                            offload_gpu_bytes: need.offload_gpu_bytes,
                            offload_ram_bytes: need.offload_ram_bytes,
                            ram_available_bytes: u64::MAX,
                        });
                    });
                    return Err(Error::msg(format!(
                        "sd-server si è chiuso a metà del lavoro, forse per memoria finita: prova un'immagine più piccola, libera la GPU o sposta parti sulla RAM.\n{}",
                        sd_log_tail(&log)
                    )));
                }
            };
            let now = std::time::Instant::now();
            if was_sampling {
                sampling_secs += now.duration_since(last_poll).as_secs_f64();
            }
            last_poll = now;
            let progress = job.progress.clone().unwrap_or_default();
            was_sampling = progress.stage == "sampling";
            let preview = job
                .preview
                .as_ref()
                .filter(|p| (p.pass, p.step) != last_preview && !p.b64_json.is_empty())
                .and_then(|p| {
                    use base64::Engine;
                    last_preview = (p.pass, p.step);
                    base64::engine::general_purpose::STANDARD
                        .decode(&p.b64_json)
                        .ok()
                });
            self.update_media_job(id, |entry| {
                entry.info.stage = progress.stage.clone();
                if progress.pass > 0 {
                    entry.info.image = progress.pass.min(request.count);
                }
                if progress.unit.as_deref() == Some("steps") {
                    entry.info.step = progress.completed.unwrap_or(0);
                    if let Some(total) = progress.total {
                        entry.info.steps = total;
                    }
                }
                if let Some(preview) = preview {
                    entry.preview = Some(preview);
                    entry.info.preview_rev += 1;
                }
            });
            if job.finished() {
                break job;
            }
        };
        drop(server);
        match job.status.as_str() {
            "completed" => {}
            "cancelled" => return Ok(()),
            _ => {
                let error = job.error.unwrap_or_default();
                let log = log::dir(&self.data_dir).join(SD_LOG);
                return Err(Error::msg(format!(
                    "sd-server non ha creato l'immagine: {}\n{}",
                    if error.message.is_empty() {
                        error.code
                    } else {
                        error.message
                    },
                    sd_log_tail(&log)
                )));
            }
        }
        let mut images = job.images()?;
        // Zona e tela allargata: la parte nuova torna nell'immagine intera,
        // alla sua misura, e il resto resta com'era.
        if let Some(paste) = inputs.paste {
            images = tokio::task::spawn_blocking(move || -> Result<Vec<Vec<u8>>> {
                images
                    .iter()
                    .map(|png| {
                        let made = picture::decode(png)?;
                        let made =
                            picture::resize(&made, paste.original.width, paste.original.height);
                        picture::encode_png(&picture::blend(&paste.original, &made, &paste.mask)?)
                    })
                    .collect()
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        }
        let total_secs = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
            .and_then(|j| j.started)
            .map(|s| s.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        self.save_images(id, model, request, Some(seed), steps, cfg, settings, images)
            .await?;
        self.record_media_timing(
            model,
            request,
            steps,
            sampling_secs,
            (!fresh).then_some(total_secs),
        );
        Ok(())
    }

    /// Scrive le immagini (prima `.part`, poi il nome vero), le miniature e
    /// le voci della galleria. `seed` manca per l'ingrandimento.
    #[allow(clippy::too_many_arguments)]
    async fn save_images(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        seed: Option<i64>,
        steps: u32,
        cfg: f32,
        settings: &MediaSettings,
        images: Vec<Vec<u8>>,
    ) -> Result<()> {
        let dir = self.media_output_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(self.media_thumbs_dir())?;
        let stamp = jiff::Timestamp::now()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        for (index, png) in images.into_iter().enumerate() {
            // `sd-server` dà a ogni immagine il seme dopo quello della precedente.
            let image_seed = seed.map(|s| s + index as i64);
            let (width, height) =
                diffusion::png_size(&png).unwrap_or((request.width, request.height));
            let bytes = if settings.png_metadata && image_seed.is_some() {
                let text = media::png_parameters(
                    &request.prompt,
                    &request.negative_prompt,
                    steps,
                    cfg,
                    image_seed.unwrap_or(0),
                    width,
                    height,
                    &model.display_name,
                );
                diffusion::png_with_text(&png, "parameters", &text)?
            } else {
                png.clone()
            };
            let suffix =
                image_seed.map_or_else(|| format!("x{}", request.scale), |s| s.to_string());
            let path = unique_path(&dir, &format!("{stamp}-{suffix}"));
            let part = path.with_file_name(format!(
                "{}.part",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            {
                let (temp, target) = (part.clone(), path.clone());
                tokio::task::spawn_blocking(move || -> Result<()> {
                    std::fs::write(&temp, &bytes)?;
                    std::fs::rename(&temp, &target)?;
                    Ok(())
                })
                .await
                .map_err(|e| Error::msg(e.to_string()))?
                .inspect_err(|_| {
                    let _ = std::fs::remove_file(&part);
                })?;
            }
            let mut saved = request.clone();
            saved.seed = image_seed;
            saved.count = 1;
            if image_seed.is_some() {
                saved.steps = Some(steps);
                saved.cfg = Some(cfg);
            }
            saved.memory = MemoryMode::Auto;
            let request_json = serde_json::to_value(&saved)?;
            let path_text = path.to_string_lossy().into_owned();
            let item = self.store().add_media_item(&NewMediaItem {
                kind: "image",
                path: &path_text,
                prompt: &request.prompt,
                negative_prompt: &request.negative_prompt,
                model_id: &model.id,
                model_name: &model.display_name,
                origin: "local",
                seed: image_seed,
                width,
                height,
                request: &request_json,
            })?;
            let thumb_path = self.media_thumbs_dir().join(format!("{item}.png"));
            tokio::task::spawn_blocking(move || {
                if let Ok(thumb) = diffusion::thumbnail(&png, THUMB_SIDE) {
                    let _ = std::fs::write(thumb_path, thumb);
                }
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
            self.update_media_job(id, |job| job.info.results.push(item));
        }
        Ok(())
    }

    /// Ricorda quanto è durato il lavoro, per stimare i prossimi con lo
    /// stesso modello: secondi per passo e per megapixel durante il
    /// campionamento, e il resto (testo, VAE, salvataggio) per megapixel.
    /// `total_secs` manca se il lavoro ha avviato il server: il caricamento
    /// del modello non si ripete ai lavori dopo.
    fn record_media_timing(
        &self,
        model: &ModelSpec,
        request: &ImageRequest,
        steps: u32,
        sampling_secs: f64,
        total_secs: Option<f64>,
    ) {
        let work = f64::from(request.width) * f64::from(request.height) / 1_000_000.0
            * f64::from(request.count);
        if sampling_secs <= 0.0 || work <= 0.0 || steps == 0 {
            return;
        }
        let per_step = sampling_secs / f64::from(steps) / work;
        let mut settings = self.media_settings();
        // Una media con le misure di prima: un lavoro storto non sposta
        // troppo la stima.
        let blend = |old: Option<&f64>, new: f64| old.map_or(new, |old| old * 0.5 + new * 0.5);
        let per_step = blend(settings.timings.get(&model.id), per_step);
        settings.timings.insert(model.id.clone(), per_step);
        if let Some(total_secs) = total_secs {
            let overhead = (total_secs - sampling_secs).max(0.0) / work;
            let overhead = blend(settings.timings.get(&overhead_key(&model.id)), overhead);
            settings.timings.insert(overhead_key(&model.id), overhead);
        }
        if let Err(e) = self.save_media_timings(settings.timings) {
            log::error(format!("tempi delle immagini non salvati: {e}"));
        }
    }

    // ── Galleria ────────────────────────────────────────────────────────

    pub fn media_items(&self) -> Result<Vec<MediaItem>> {
        self.store().media_items(GALLERY_LIMIT)
    }

    /// Il file di una voce della galleria, se c'è ancora.
    pub fn media_item_file(&self, id: i64) -> Result<PathBuf> {
        let item = self.store().media_item(id)?;
        let path = PathBuf::from(item.path);
        path.is_file()
            .then_some(path)
            .ok_or_else(|| Error::msg("Il file non c'è più."))
    }

    /// L'immagine intera di una voce della galleria.
    pub fn media_item_bytes(&self, id: i64) -> Result<Vec<u8>> {
        Ok(std::fs::read(self.media_item_file(id)?)?)
    }

    /// Un'immagine di partenza scelta dall'utente, per mostrarla e dipingerci
    /// sopra la zona: solo PNG o JPEG, entro la misura dei lavori.
    pub fn media_source_image(&self, path: &str) -> Result<Vec<u8>> {
        check_input_file(path, "L'immagine di partenza non c'è più.")?;
        let bytes = std::fs::read(path)?;
        if !picture::is_png(&bytes) && !picture::is_jpeg(&bytes) {
            return Err(Error::msg("L'immagine di partenza dev'essere PNG o JPEG."));
        }
        Ok(bytes)
    }

    /// La miniatura (rifatta dall'immagine se manca).
    pub fn media_item_thumbnail(&self, id: i64) -> Result<Vec<u8>> {
        let thumb = self.media_thumbs_dir().join(format!("{id}.png"));
        if let Ok(bytes) = std::fs::read(&thumb) {
            return Ok(bytes);
        }
        let image = self.media_item_bytes(id)?;
        let bytes = diffusion::thumbnail(&image, THUMB_SIDE)?;
        if std::fs::create_dir_all(self.media_thumbs_dir()).is_ok() {
            let _ = std::fs::write(&thumb, &bytes);
        }
        Ok(bytes)
    }

    /// Toglie una voce dalla galleria e cancella il suo file e la miniatura.
    pub fn delete_media_item(&self, id: i64) -> Result<()> {
        let item = self.store().media_item(id)?;
        let path = Path::new(&item.path);
        if path.is_file() {
            std::fs::remove_file(path)?;
        }
        let _ = std::fs::remove_file(self.media_thumbs_dir().join(format!("{id}.png")));
        self.store().delete_media_item(id)
    }
}

/// La proposta per questo PC: tra i modelli veloci, quello di qualità più
/// alta che entra tutto nella GPU; altrimenti il più leggero con l'offload.
fn recommended_model(models: &[MediaModelInfo]) -> Option<&str> {
    let fast = models
        .iter()
        .filter(|m| m.fast && m.uses.contains(&ModelUse::CreateImage));
    fast.clone()
        .filter(|m| m.fit == Fit::Gpu)
        .max_by_key(|m| {
            let quality = diffusion::catalog_model(&m.id).map_or(0, |c| c.quality);
            // A parità di qualità, la famiglia proposta di base (Z-Image).
            (quality, m.name == "Z-Image Turbo")
        })
        .or_else(|| fast.min_by_key(|m| m.download_bytes))
        .map(|m| m.id.as_str())
}

/// Come un lavoro sta nella VRAM.
enum MemoryPlan {
    /// Tutto sulla GPU, VAE intero.
    Full,
    /// Tutto sulla GPU, VAE a riquadri.
    Tiled,
    /// Non entra: la pagina chiede che cosa fare.
    TooBig(MemoryChoice),
}

/// Il piano per una stima e la VRAM libera; `None` se non entra.
fn plan_for(need: &diffusion::MemoryNeed, free: u64) -> Option<MemoryPlan> {
    if need.gpu_bytes <= free {
        Some(MemoryPlan::Full)
    } else if need.tiled_gpu_bytes <= free {
        Some(MemoryPlan::Tiled)
    } else {
        None
    }
}

/// L'errore di un lavoro che non entra nella VRAM libera. Il testo resta
/// scritto per intero: la prova delle traduzioni lo cerca così nel codice.
fn memory_notice(choice: &MemoryChoice) -> Error {
    if choice.can_free_gpu {
        Error::msg(format!(
            "Il modello di immagini non entra nella VRAM libera (servono circa {} GB, liberi {} GB). Puoi liberare la GPU scaricando i modelli di chat finché il lavoro dura, oppure spostare parti sulla RAM (più lento).",
            gib(choice.need_bytes),
            gib(choice.free_bytes)
        ))
    } else {
        Error::msg(format!(
            "Il modello di immagini non entra nella VRAM libera (servono circa {} GB, liberi {} GB). Puoi spostare parti sulla RAM (più lento) o fare un'immagine più piccola.",
            gib(choice.need_bytes),
            gib(choice.free_bytes)
        ))
    }
}

/// Le ultime righe utili del registro di `sd-server`: senza le barre di
/// avanzamento (che riscrivono la riga con `\r`) né i colori del terminale.
fn sd_log_tail(log: &Path) -> String {
    let raw = whisper::log_tail(log, 40);
    let lines: Vec<String> = raw
        .lines()
        .map(|line| strip_ansi(line.rsplit('\r').next().unwrap_or(line)))
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('|')
        })
        .collect();
    lines[lines.len().saturating_sub(6)..].join("\n")
}

/// Toglie le sequenze di controllo del terminale (`ESC [ … lettera`).
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// La chiave del tempo "fuori dal campionamento" di un modello.
fn overhead_key(model: &str) -> String {
    format!("{model}:resto")
}

/// Un seme casuale, come lo accettano i modelli (32 bit).
fn random_seed() -> Result<i64> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes)
        .map_err(|e| Error::msg(format!("generatore casuale di sistema: {e}")))?;
    Ok(i64::from(u32::from_le_bytes(bytes) >> 1))
}

/// La proposta per un uso di "Modifica": tra i modelli del catalogo fatti
/// per quell'uso, il migliore che entra tutto nella GPU (a pari qualità
/// quello che permette l'uso commerciale); altrimenti il più leggero.
fn recommended_for(models: &[MediaModelInfo], wanted: ModelUse) -> Option<&str> {
    let fitting = models
        .iter()
        .filter(|m| !m.user && m.uses.contains(&wanted));
    fitting
        .clone()
        .filter(|m| m.fit == Fit::Gpu)
        .max_by_key(|m| {
            let quality = diffusion::catalog_model(&m.id).map_or(0, |c| c.quality);
            (quality, m.commercial, std::cmp::Reverse(m.download_bytes))
        })
        .or_else(|| fitting.min_by_key(|m| m.download_bytes))
        .map(|m| m.id.as_str())
}

/// Il registro di `sd-cli` (ingrandimento).
const SD_CLI_LOG: &str = "sd-cli.log";

/// I file che si possono aggiungere come modello o come LoRA (quelli che
/// stable-diffusion.cpp sa leggere; `.ckpt` lo legge senza eseguire niente).
const MODEL_EXTENSIONS: &[&str] = &["safetensors", "gguf", "ckpt", "sft"];
const LORA_EXTENSIONS: &[&str] = &["safetensors", "gguf", "ckpt", "pt"];

/// Il file c'è, della dimensione giusta (`models_dir/<categoria>/<nome>`).
fn slot_ready(models_dir: &Path, slot: &SlotFile) -> bool {
    std::fs::metadata(models_dir.join(&slot.file_id)).is_ok_and(|m| m.len() == slot.size)
}

/// Lo slot con il modello vero e proprio: `diffusion_model`, o `model` per
/// i file unici (SDXL).
fn main_slot<'a>(
    mut slots: impl Iterator<Item = (&'a str, &'a str)> + Clone,
) -> Option<(&'a str, &'a str)> {
    slots
        .clone()
        .find(|(slot, _)| *slot == "diffusion_model")
        .or_else(|| slots.find(|(slot, _)| *slot == "model"))
}

/// Il modello di un utente come lo usa un lavoro.
fn user_model_spec(user: &UserModel) -> Option<ModelSpec> {
    let own = |category: &str, slot: &str| SlotFile {
        slot: slot.to_string(),
        file_id: format!("{category}/{}", user.file),
        size: user.size,
    };
    let checkpoint = |recipe: &str, side: u32, megapixels: f32, cfg: f32| ModelSpec {
        id: user.id.clone(),
        name: user.name.clone(),
        display_name: user.name.clone(),
        recipe: recipe.to_string(),
        uses: vec![ModelUse::CreateImage],
        slots: vec![own("checkpoints", "model")],
        steps: 25,
        cfg,
        negative: true,
        base_side: side,
        max_megapixels: megapixels,
        size_multiple: 64,
        reference: false,
        mask_strength: None,
    };
    match user.kind {
        UserModelKind::Sd1 => Some(checkpoint("sd1-checkpoint", 512, 0.6, 7.0)),
        UserModelKind::Sdxl => Some(checkpoint("sdxl-checkpoint", 1024, 1.1, 5.0)),
        UserModelKind::Variant => {
            let base = diffusion::catalog_model(user.base.as_deref()?)?;
            let mut spec = base.spec();
            let (slot, category) =
                main_slot(base.slots.iter().map(|(slot, c)| (*slot, c.category)))?;
            let replacement = own(category, slot);
            for entry in &mut spec.slots {
                if entry.slot == slot {
                    *entry = replacement.clone();
                }
            }
            spec.id = user.id.clone();
            spec.display_name = user.name.clone();
            Some(spec)
        }
    }
}

/// Lo slot con il file proprio dell'utente.
fn own_slot<'a>(spec: &'a ModelSpec, user: &UserModel) -> Option<&'a SlotFile> {
    spec.slots
        .iter()
        .find(|s| s.file_id.rsplit('/').next() == Some(user.file.as_str()))
}

/// Toglie il modello dalle scelte per uso, se c'era.
fn forget_model_choice(settings: &mut MediaSettings, id: &str) {
    for slot in [
        &mut settings.model,
        &mut settings.edit_model,
        &mut settings.inpaint_model,
        &mut settings.upscale_model,
    ] {
        if slot.as_deref() == Some(id) {
            *slot = None;
        }
    }
}

/// Il prossimo identificatore libero: `<prefisso><numero>`.
fn next_user_id<'a>(ids: impl Iterator<Item = &'a str>, prefix: &str) -> String {
    let max = ids
        .filter_map(|id| id.strip_prefix(prefix)?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

/// Il nome da mostrare: quello scritto, o quello del file.
fn clean_name(name: &str, file: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if name.is_empty() {
        file.rsplit_once('.')
            .map_or(file, |(stem, _)| stem)
            .to_string()
    } else {
        name
    }
}

/// Il nome del file senza estensione, con solo caratteri sicuri.
fn safe_file_stem(path: &Path) -> String {
    let stem: String = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect();
    let stem = stem.trim_matches('.').to_string();
    if stem.is_empty() {
        "modello".into()
    } else {
        stem
    }
}

/// Un'immagine data dall'utente: c'è ed è di una misura che si legge.
fn check_input_file(path: &str, missing: &str) -> Result<()> {
    let meta = std::fs::metadata(path).map_err(|_| Error::msg(missing.to_string()))?;
    if !meta.is_file() || meta.len() > MAX_INPUT_IMAGE_BYTES {
        return Err(Error::msg("L'immagine è troppo grande (al massimo 64 MB)."));
    }
    Ok(())
}

/// L'inizio di un file d'immagine, abbastanza per leggerne la misura (nei
/// JPEG i dati EXIF possono stare prima).
fn read_head(path: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path)?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut head)?;
    Ok(head)
}

/// Cancella un file quando esce di scena.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Le immagini da mandare al motore per un lavoro.
struct Inputs {
    init: Option<Vec<u8>>,
    strength: f32,
    refs: Vec<Vec<u8>>,
    mask: Option<Vec<u8>>,
    /// Dove rimettere il risultato (zona, tela allargata).
    paste: Option<Paste>,
}

/// L'immagine intera e la maschera sfumata con cui fondere il risultato.
struct Paste {
    original: Rgba,
    mask: Vec<u8>,
}

/// Le due maschere di una zona da rifare: quella per il motore (piena, un
/// po' più larga) e quella sfumata per rimettere il risultato al suo posto.
/// La sfumatura cade tutta dentro la zona che il motore rifà.
fn zone_masks(mask: &[u8], width: u32, height: u32) -> (Vec<u8>, Vec<u8>) {
    let binary: Vec<u8> = mask
        .iter()
        .map(|&v| if v >= 128 { 255 } else { 0 })
        .collect();
    let radius = (width.max(height) / 96).max(4);
    let soft = picture::feather(&binary, width, height, radius);
    let model = soft.iter().map(|&v| if v > 0 { 255 } else { 0 }).collect();
    (model, soft)
}

/// Prepara le immagini per il modo del lavoro (sul processore: decodifiche
/// e ridimensionamenti).
fn prepare_inputs(request: &ImageRequest, mask_strength: Option<f32>) -> Result<Inputs> {
    let read = |path: &str| -> Result<Vec<u8>> {
        let bytes = std::fs::read(path)?;
        if !picture::is_png(&bytes) && !picture::is_jpeg(&bytes) {
            return Err(Error::msg("L'immagine deve essere un PNG o un JPEG."));
        }
        Ok(bytes)
    };
    let source = request.source_image.as_deref().unwrap_or_default();
    let mut inputs = Inputs {
        init: None,
        strength: request.strength.unwrap_or(0.75),
        refs: Vec::new(),
        mask: None,
        paste: None,
    };
    let (w, h) = (request.width, request.height);
    // Il motore lavora alla misura di lavoro; la zona rifatta torna poi
    // nell'immagine alla sua misura.
    let mut zone = |original: Rgba, mask: Vec<u8>| -> Result<()> {
        let (model_mask, soft) = zone_masks(&mask, original.width, original.height);
        let small = picture::resize_mask(&model_mask, original.width, original.height, w, h);
        let small: Vec<u8> = small.iter().map(|&v| if v > 0 { 255 } else { 0 }).collect();
        inputs.init = Some(picture::encode_png(&picture::resize(&original, w, h))?);
        inputs.mask = Some(picture::encode_mask(&small, w, h)?);
        inputs.strength = request.strength.or(mask_strength).unwrap_or(1.0);
        inputs.paste = Some(Paste {
            original,
            mask: soft,
        });
        Ok(())
    };
    match request.mode {
        EditMode::Create => {
            if let Some(path) = &request.init_image {
                inputs.init = Some(read(path).map_err(|e| {
                    if e.to_string().starts_with("L'immagine deve") {
                        Error::msg("L'immagine di partenza deve essere un PNG o un JPEG.")
                    } else {
                        e
                    }
                })?);
            }
        }
        EditMode::Instruct => inputs.refs.push(read(source)?),
        EditMode::Inpaint => {
            let original = picture::decode(&read(source)?)?;
            let mask_path = request.mask_file.as_deref().unwrap_or_default();
            let (mask, mw, mh) = picture::mask_from_png(&std::fs::read(mask_path)?)?;
            if (mw, mh) != (original.width, original.height) {
                return Err(Error::msg(
                    "La maschera non ha la misura dell'immagine: dipingila di nuovo.",
                ));
            }
            zone(original, mask)?;
        }
        EditMode::Outpaint => {
            let original = picture::decode(&read(source)?)?;
            let e = request.expand;
            let (padded, mask) = picture::pad(&original, e.left, e.top, e.right, e.bottom);
            zone(padded, mask)?;
        }
        EditMode::Upscale => {}
    }
    Ok(inputs)
}

/// Un nome libero nella cartella: `<base>.png`, poi `<base>-2.png`…
fn unique_path(dir: &Path, base: &str) -> PathBuf {
    let mut path = dir.join(format!("{base}.png"));
    let mut n = 2;
    while path.exists() || path.with_extension("png.part").exists() {
        path = dir.join(format!("{base}-{n}.png"));
        n += 1;
    }
    path
}

/// Un file `.part` lasciato dall'app: `AAAAMMGG-HHMMSS-<seme>[-n].png.part`,
/// o `…-x<scala>[-n].png.part` per le immagini ingrandite.
fn is_media_part(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".png.part") else {
        return false;
    };
    let bytes = stem.as_bytes();
    let rest = stem.get(16..).unwrap_or_default();
    let rest = rest.strip_prefix('x').unwrap_or(rest);
    bytes.len() > 16
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'-'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'-'
        && rest.starts_with(|c: char| c.is_ascii_digit())
        && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piano_della_memoria() {
        let model = &diffusion::catalog_model("z-image-turbo-q4_k")
            .unwrap()
            .spec();
        const GIB: u64 = 1024 * 1024 * 1024;
        // Su una 12 GB con circa 11,6 GB liberi: 1024² intera, 2048² a
        // riquadri (senza, `sd-server` si chiudeva), 4096² non entra.
        let free = 11 * GIB + GIB / 2;
        let at = |side| plan_for(&diffusion::memory_need(model, side, side), free);
        assert!(matches!(at(1024), Some(MemoryPlan::Full)));
        assert!(matches!(at(2048), Some(MemoryPlan::Tiled)));
        assert!(at(4096).is_none());
    }

    #[test]
    fn registro_senza_barre_e_colori() {
        let dir = std::env::temp_dir().join(format!("sd-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("sd-server.log");
        std::fs::write(
            &log,
            "[I] sampling started --- sampling.cpp:60\n\r  |=====>     | 1/9 - 14.15s/it\u{1b}[K\r  |==========| 9/9 - 12.62s/it\u{1b}[K\n[W] ggml: \u{1b}[33mFailed to allocate pinned memory\u{1b}[0m\n",
        )
        .unwrap();
        let tail = sd_log_tail(&log);
        assert_eq!(
            tail,
            "[I] sampling started --- sampling.cpp:60\n[W] ggml: Failed to allocate pinned memory"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn solo_i_resti_dell_app_si_cancellano() {
        assert!(is_media_part("20261203-191500-123456.png.part"));
        assert!(is_media_part("20261203-191500-123456-2.png.part"));
        assert!(!is_media_part("vacanze.png.part"));
        assert!(!is_media_part("20261203-191500-123456.png"));
        assert!(!is_media_part("20261203-191500-.png.part"));
        assert!(is_media_part("20261203-191500-x4.png.part"));
        assert!(is_media_part("20261203-191500-x2-3.png.part"));
        assert!(!is_media_part("20261203-191500-x.png.part"));
    }

    /// Un nucleo in una cartella di prova, con i file finti (della
    /// dimensione giusta) dei modelli indicati.
    fn core_with_models(name: &str, ids: &[&str]) -> (Arc<Core>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Arc::new(Core::new(&dir).unwrap());
        let models_dir = diffusion::models_dir(&dir);
        for id in ids {
            for component in diffusion::catalog_model(id).unwrap().components() {
                let path = component.path_in(&models_dir);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let file = std::fs::File::create(&path).unwrap();
                file.set_len(component.size).unwrap();
            }
        }
        (core, dir)
    }

    fn png_file(dir: &Path, name: &str, w: u32, h: u32) -> String {
        let image = Rgba {
            width: w,
            height: h,
            pixels: [90, 120, 60, 255].repeat((w * h) as usize),
        };
        let path = dir.join(name);
        std::fs::write(&path, picture::encode_png(&image).unwrap()).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn modifica_misure_maschere_e_modelli_giusti() {
        use base64::Engine;
        let (core, dir) = core_with_models(
            "media-modifica",
            &[
                "z-image-turbo-q4_k",
                "realesrgan-x4plus",
                "flux1-kontext-dev-q4_k_m",
            ],
        );
        let source = png_file(&dir, "foto.png", 2000, 1500);
        let base = ImageRequest {
            source_image: Some(source.clone()),
            prompt: "rendila notturna".into(),
            ..Default::default()
        };
        // A parole: il modello di modifica scaricato, alla misura di lavoro
        // con le proporzioni dell'immagine.
        let instruct = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::Instruct,
                ..base.clone()
            })
            .unwrap();
        assert_eq!(instruct.model, "flux1-kontext-dev-q4_k_m");
        assert_eq!((instruct.width, instruct.height), (1184, 880));
        // Un modello per creare non sa modificare a parole.
        let error = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::Instruct,
                model: "z-image-turbo-q4_k".into(),
                ..base.clone()
            })
            .unwrap_err()
            .to_string();
        assert!(error.contains("non sa fare questo lavoro"), "{error}");
        // Ingrandire: ESRGAN, misura finale, niente descrizione richiesta.
        let upscale = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::Upscale,
                prompt: String::new(),
                scale: 2,
                ..base.clone()
            })
            .unwrap();
        assert_eq!(upscale.model, "realesrgan-x4plus");
        assert_eq!((upscale.width, upscale.height), (4000, 3000));
        // Zona: la maschera dipinta va in un file, fuori dalla richiesta;
        // un modello per creare va bene.
        let mut painted = Rgba::new(2000, 1500);
        for px in painted.pixels.as_chunks_mut::<4>().0.iter_mut().take(5000) {
            px.copy_from_slice(&[255, 255, 255, 255]);
        }
        let mask_png = base64::engine::general_purpose::STANDARD
            .encode(picture::encode_png(&painted).unwrap());
        let inpaint = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::Inpaint,
                mask_png: Some(format!("data:image/png;base64,{mask_png}")),
                ..base.clone()
            })
            .unwrap();
        assert_eq!(inpaint.model, "z-image-turbo-q4_k");
        assert!(inpaint.mask_png.is_none());
        let mask_file = inpaint.mask_file.clone().unwrap();
        assert!(Path::new(&mask_file).starts_with(dir.join("media-masks")));
        assert!(!serde_json::to_string(&inpaint).unwrap().contains("maskPng"));
        // Una maschera fuori dalla sua cartella non si accetta.
        assert!(
            core.checked_image_request(&ImageRequest {
                mask_file: Some(source.clone()),
                mask_png: None,
                ..inpaint.clone()
            })
            .is_err()
        );
        // Le immagini per il motore: alla misura di lavoro, con la maschera.
        let inputs = prepare_inputs(&inpaint, None).unwrap();
        let init = inputs.init.as_deref().unwrap();
        assert_eq!(
            picture::size_of(init).unwrap(),
            (inpaint.width, inpaint.height)
        );
        assert_eq!(inputs.strength, 1.0);
        let paste = inputs.paste.unwrap();
        assert_eq!((paste.original.width, paste.original.height), (2000, 1500));
        // Allargare: niente lati = errore; la tela cresce.
        assert!(
            core.checked_image_request(&ImageRequest {
                mode: EditMode::Outpaint,
                ..base.clone()
            })
            .is_err()
        );
        let outpaint = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::Outpaint,
                expand: media::Expand {
                    right: 1000,
                    ..Default::default()
                },
                ..base.clone()
            })
            .unwrap();
        let inputs = prepare_inputs(&outpaint, None).unwrap();
        let paste = inputs.paste.unwrap();
        assert_eq!((paste.original.width, paste.original.height), (3000, 1500));
        // A sinistra resta l'originale, a destra è tutto da rifare.
        assert_eq!(paste.mask[0], 0);
        assert_eq!(paste.mask[2999], 255);
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modelli_e_lora_dell_utente() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (core, dir) = core_with_models("media-utente", &["z-image-turbo-q4_k"]);
        let outside = dir.join("fuori");
        std::fs::create_dir_all(&outside).unwrap();
        let fake = |name: &str| {
            let path = outside.join(name);
            std::fs::File::create(&path)
                .unwrap()
                .set_len(2 * 1024 * 1024)
                .unwrap();
            path.to_string_lossy().into_owned()
        };
        rt.block_on(async {
            // Un derivato di Z-Image: prende encoder e VAE dal catalogo.
            let id = core
                .add_media_model(
                    &fake("mio z.safetensors"),
                    UserModelKind::Variant,
                    Some("z-image-turbo-q4_k".into()),
                    " Il mio Z ",
                )
                .await
                .unwrap();
            assert_eq!(id, "user-1");
            let spec = core.media_model(&id).unwrap();
            assert_eq!(spec.display_name, "Il mio Z");
            assert_eq!(spec.recipe, "z-image-turbo");
            assert_eq!(spec.slots[0].file_id, "diffusion_models/mio_z.safetensors");
            assert_eq!(
                spec.slots[1].file_id,
                "text_encoders/Qwen3-4B-Instruct-2507-Q4_K_M.gguf"
            );
            assert!(core.media_model_ready(&spec));
            // Un file unico SDXL.
            let sdxl = core
                .add_media_model(&fake("stile.safetensors"), UserModelKind::Sdxl, None, "")
                .await
                .unwrap();
            let spec = core.media_model(&sdxl).unwrap();
            assert_eq!(spec.slots[0].file_id, "checkpoints/stile.safetensors");
            assert_eq!(spec.display_name, "stile");
            // Le impostazioni dall'interfaccia non li cancellano.
            let mut settings = core.media_settings();
            settings.user_models.clear();
            settings.model = Some(sdxl.clone());
            core.set_media_settings(&settings).unwrap();
            assert_eq!(core.media_settings().user_models.len(), 2);
            // Un file che non è un modello.
            assert!(
                core.add_media_model(&fake("note.txt"), UserModelKind::Sd1, None, "")
                    .await
                    .is_err()
            );
            // Un LoRA, usato da un lavoro e poi tolto.
            let lora = core
                .add_media_lora(&fake("pino.safetensors"), "Pino")
                .await
                .unwrap();
            let loras_dir = diffusion::models_dir(&dir).join(diffusion::LORAS);
            assert!(loras_dir.join("pino.safetensors").is_file());
            let checked = core
                .checked_image_request(&ImageRequest {
                    prompt: "un pino".into(),
                    loras: vec![media::LoraChoice {
                        id: lora.clone(),
                        weight: f32::NAN,
                    }],
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(checked.loras[0].weight, 1.0);
            core.remove_media_lora(&lora).await.unwrap();
            assert!(!loras_dir.join("pino.safetensors").exists());
            // Togliere il modello cancella il suo file, non quelli del catalogo,
            // e lo toglie dalle scelte.
            core.remove_media_model(&sdxl).await.unwrap();
            assert!(core.media_model(&sdxl).is_none());
            assert!(core.media_settings().model.is_none());
            core.remove_media_model("user-1").await.unwrap();
            let catalog = diffusion::catalog_model("z-image-turbo-q4_k")
                .unwrap()
                .spec();
            assert!(core.media_model_ready(&catalog));
            // L'originale dell'utente resta dov'era.
            assert!(outside.join("mio z.safetensors").is_file());
        });
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_richiesta_si_completa_con_i_valori_del_modello() {
        let dir = std::env::temp_dir().join(format!("media-richiesta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Core::new(&dir).unwrap();
        let request = ImageRequest {
            model: "z-image-turbo-q4_k".into(),
            prompt: "  un pino  ".into(),
            ..Default::default()
        };
        // Il modello non è scaricato.
        let error = core
            .checked_image_request(&request)
            .unwrap_err()
            .to_string();
        assert!(error.contains("non è ancora scaricato"), "{error}");
        // Con i file (finti, della dimensione giusta) si completa.
        let models_dir = diffusion::models_dir(&dir);
        let model = diffusion::catalog_model("z-image-turbo-q4_k").unwrap();
        for component in model.components() {
            let path = component.path_in(&models_dir);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file = std::fs::File::create(&path).unwrap();
            file.set_len(component.size).unwrap();
        }
        let checked = core
            .checked_image_request(&ImageRequest {
                width: 1000,
                height: 0,
                count: 0,
                negative_prompt: "sfocato".into(),
                ..request.clone()
            })
            .unwrap();
        assert_eq!(checked.prompt, "un pino");
        // Senza modello: il primo scaricato.
        let unnamed = core
            .checked_image_request(&ImageRequest {
                model: String::new(),
                ..request.clone()
            })
            .unwrap();
        assert_eq!(unnamed.model, "z-image-turbo-q4_k");
        assert_eq!((checked.width, checked.height), (1008, 1024));
        assert_eq!(checked.count, 1);
        // Z-Image Turbo non usa "cosa evitare".
        assert!(checked.negative_prompt.is_empty());
        assert!(
            core.checked_image_request(&ImageRequest {
                prompt: " ".into(),
                ..request
            })
            .is_err()
        );
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn proposta_per_la_memoria() {
        let info = |id: &str, fit: Fit| {
            let m = diffusion::catalog_model(id).unwrap();
            MediaModelInfo {
                id: id.into(),
                name: m.name.into(),
                quant: m.quant.into(),
                display_name: m.display_name(),
                files: Vec::new(),
                ready: false,
                download_bytes: m.download_bytes(),
                missing_bytes: 0,
                license: String::new(),
                license_url: String::new(),
                commercial: true,
                steps: 1,
                cfg: 1.0,
                negative: false,
                base_side: 1024,
                max_megapixels: 1.0,
                size_multiple: 16,
                fast: m.fast,
                vram_bytes: 0,
                memory: diffusion::memory_need(&m.spec(), 1024, 1024),
                fit,
                secs_per_step_mp: None,
                uses: m.uses.to_vec(),
                user: false,
                reference: m.reference,
                mask_strength: m.mask_strength,
            }
        };
        let models = vec![
            info("z-image-turbo-q4_k", Fit::Gpu),
            info("z-image-turbo-q8_0", Fit::Gpu),
            info("z-image-turbo-bf16", Fit::Offload),
            info("flux1-schnell-q4_k", Fit::Gpu),
            info("qwen-image-q8_0", Fit::Gpu),
            // Veloce, ma non serve a creare.
            info("realesrgan-x4plus", Fit::Gpu),
        ];
        assert_eq!(recommended_model(&models), Some("z-image-turbo-q8_0"));
        assert_eq!(
            recommended_for(&models, ModelUse::Upscale),
            Some("realesrgan-x4plus")
        );
        // Per modificare: a pari qualità quello che si può usare per lavoro.
        let edit = vec![
            info("flux1-kontext-dev-q4_k_m", Fit::Gpu),
            info("qwen-image-edit-2511-q4_k_m", Fit::Gpu),
            info("qwen-image-edit-2511-q8_0", Fit::Offload),
        ];
        let mut edit = edit;
        edit[0].commercial = false;
        assert_eq!(
            recommended_for(&edit, ModelUse::EditImage),
            Some("qwen-image-edit-2511-q4_k_m")
        );
        edit.iter_mut().for_each(|m| m.fit = Fit::Offload);
        assert_eq!(
            recommended_for(&edit, ModelUse::EditImage),
            Some("flux1-kontext-dev-q4_k_m")
        );
        let small: Vec<MediaModelInfo> = models
            .into_iter()
            .map(|mut m| {
                m.fit = Fit::Offload;
                m
            })
            .collect();
        assert_eq!(recommended_model(&small), Some("z-image-turbo-q4_k"));
    }

    /// Crea, rifà una zona, allarga e ingrandisce davvero, con il motore e
    /// Z-Image Turbo già installati nella cartella dati dell'app (collegati
    /// con giunzioni a una cartella temporanea: i dati veri non si toccano).
    /// `REALESRGAN_PTH` indica il file di Real-ESRGAN ×4; `MEDIA_LIVE_OUT`
    /// la cartella in cui copiare i risultati da guardare.
    #[tokio::test]
    #[ignore = "usa la GPU, il motore e i modelli installati"]
    async fn modifica_dal_vivo() {
        let app = PathBuf::from(std::env::var("APPDATA").unwrap()).join("dev.personaily.hub");
        let dir = std::env::temp_dir().join(format!("pa-media-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let models = diffusion::models_dir(&dir);
        std::fs::create_dir_all(&models).unwrap();
        let junction = |link: &Path, target: &Path| {
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
        };
        // Il motore con una giunzione; i modelli con collegamenti fissi ai
        // file (sd-server non entra nelle giunzioni quando cerca i modelli).
        let links = [(dir.join("bin"), app.join("bin"))];
        for category in ["diffusion_models", "text_encoders", "vae"] {
            let from = diffusion::models_dir(&app).join(category);
            std::fs::create_dir_all(models.join(category)).unwrap();
            for entry in std::fs::read_dir(&from).unwrap().flatten() {
                std::fs::hard_link(entry.path(), models.join(category).join(entry.file_name()))
                    .unwrap();
            }
        }
        // Anche se la prova si ferma: prima le giunzioni (si toglie il
        // collegamento, non ciò che c'è dentro), poi la cartella.
        struct Cleanup(Vec<PathBuf>, PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for link in &self.0 {
                    let _ = std::fs::remove_dir(link);
                }
                if self.0.iter().all(|link| !link.exists()) {
                    let _ = std::fs::remove_dir_all(&self.1);
                }
            }
        }
        let _cleanup = Cleanup(links.iter().map(|(l, _)| l.clone()).collect(), dir.clone());
        for (link, target) in &links {
            junction(link, target);
        }
        let esrgan = models.join("upscale_models").join("RealESRGAN_x4plus.pth");
        std::fs::create_dir_all(esrgan.parent().unwrap()).unwrap();
        std::fs::copy(std::env::var("REALESRGAN_PTH").unwrap(), &esrgan).unwrap();
        let out = PathBuf::from(std::env::var("MEDIA_LIVE_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();

        std::fs::create_dir_all(dir.join("media")).unwrap();
        let core = Arc::new(Core::new(&dir).unwrap());
        core.set_media_settings(&MediaSettings {
            variant: Some(SdVariant::Vulkan),
            output_dir: Some(dir.join("media").to_string_lossy().into_owned()),
            ..MediaSettings::default()
        })
        .unwrap();

        let run = |request: ImageRequest, name: &'static str| {
            let core = core.clone();
            let out = out.clone();
            async move {
                let started = std::time::Instant::now();
                let id = core.start_image_job(&request).unwrap();
                let info = loop {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let job = core
                        .media_activity()
                        .jobs
                        .into_iter()
                        .find(|j| j.id == id)
                        .unwrap();
                    if !matches!(job.phase, JobPhase::Queued | JobPhase::Running) {
                        break job;
                    }
                };
                assert!(
                    matches!(info.phase, JobPhase::Done),
                    "{name}: {:?} {:?}",
                    info.error,
                    info.memory_choice
                );
                let file = core.media_item_file(info.results[0]).unwrap();
                let bytes = std::fs::read(&file).unwrap();
                let (w, h) = picture::size_of(&bytes).unwrap();
                println!(
                    "{name}: {w}×{h} in {:.1} s ({} immagini)",
                    started.elapsed().as_secs_f64(),
                    info.results.len()
                );
                std::fs::write(out.join(format!("{name}.png")), &bytes).unwrap();
                (file.to_string_lossy().into_owned(), w, h)
            }
        };

        let (photo, w, h) = run(
            ImageRequest {
                prompt: "a red apple on a wooden kitchen table, soft window light, photo".into(),
                width: 768,
                height: 512,
                count: 1,
                seed: Some(7),
                ..Default::default()
            },
            "crea",
        )
        .await;
        assert_eq!((w, h), (768, 512));

        // Zona: un cerchio al centro, dove c'è la mela.
        let mut painted = Rgba::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0);
                if dx * dx + dy * dy < 140.0 * 140.0 {
                    let i = ((y * w + x) * 4) as usize;
                    painted.pixels[i..i + 4].copy_from_slice(&[255, 0, 128, 255]);
                }
            }
        }
        use base64::Engine;
        let mask = base64::engine::general_purpose::STANDARD
            .encode(picture::encode_png(&painted).unwrap());
        let (_, iw, ih) = run(
            ImageRequest {
                mode: EditMode::Inpaint,
                source_image: Some(photo.clone()),
                mask_png: Some(format!("data:image/png;base64,{mask}")),
                prompt: "a blue ceramic coffee cup".into(),
                seed: Some(7),
                ..Default::default()
            },
            "zona",
        )
        .await;
        assert_eq!((iw, ih), (w, h), "la zona torna alla misura originale");

        let (_, ow, oh) = run(
            ImageRequest {
                mode: EditMode::Outpaint,
                source_image: Some(photo.clone()),
                expand: crate::media::Expand {
                    right: 256,
                    left: 0,
                    top: 0,
                    bottom: 128,
                },
                prompt: "the rest of the kitchen".into(),
                seed: Some(7),
                ..Default::default()
            },
            "allarga",
        )
        .await;
        assert_eq!((ow, oh), (w + 256, h + 128));

        let (_, uw, uh) = run(
            ImageRequest {
                mode: EditMode::Upscale,
                source_image: Some(photo.clone()),
                scale: 2,
                ..Default::default()
            },
            "ingrandisci",
        )
        .await;
        assert_eq!((uw, uh), (w * 2, h * 2));

        if let Ok(mut server) = core.media.server.try_lock()
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
        drop(core);
    }
}
