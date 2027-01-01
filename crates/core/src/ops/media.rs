//! Immagini e video con stable-diffusion.cpp (ADR 0040): motore, modelli,
//! impostazioni, coda dei lavori e galleria.

use std::sync::atomic::Ordering;

use crate::diffusion::{self, ModelSpec, ModelUse, SdServer, SdVariant, ServerConfig, SlotFile};
use crate::hub::HubPart;
use crate::media::{
    ApiMediaModel, CloudMediaModel, CloudMediaProvider, CloudMediaService, ComponentInfo, EditMode,
    Fit, ImageRequest, MediaActivity, MediaItem, MediaJob, MediaJobInfo, MediaMemory,
    MediaModelInfo, MediaServerInfo, MediaSettings, MediaStatus, MemoryChoice, MemoryMode,
    NewMediaItem, SdInstall, SdUpdate, SdVariantInfo, UserLora, UserModel, UserModelKind,
};
use crate::picture::{self, Rgba};
use crate::providers::images as cloud_images;
use crate::providers::videos as cloud_videos;
use crate::transcription::{Cancel, JobPhase};
use crate::video;
use crate::*;

/// Le impostazioni nell'archivio.
const SETTING_MEDIA: &str = "media";
/// Elenco dei modelli di immagini letti dai servizi cloud, per id del provider.
const SETTING_MEDIA_CLOUD_MODELS: &str = "media_cloud_models";
/// Elenco dei modelli video letti dai servizi cloud, per id del provider.
const SETTING_MEDIA_CLOUD_VIDEO_MODELS: &str = "media_cloud_video_models";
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
pub const MAX_IMAGES_PER_JOB: u32 = 100;
/// Prefisso dei file temporanei creati da `POST /v1/images/edits`.
const API_TMP_PREFIX: &str = "api-img-";
/// Prefisso dei file temporanei creati dagli strumenti `create_image`/`edit_image`.
const TOOL_TMP_PREFIX: &str = "media-tool-";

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
            &settings.video_model,
            &settings.video_edit_model,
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
        settings.cloud_provider_id = settings
            .cloud_provider_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        settings.cloud_model = settings
            .cloud_model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        settings.cloud_video_provider_id = settings
            .cloud_video_provider_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        settings.cloud_video_model = settings
            .cloud_video_model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        settings.tool_provider_id = settings
            .tool_provider_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        settings.tool_cloud_model = settings
            .tool_cloud_model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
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

    // ── Modelli cloud per immagini (fase 3) ─────────────────────────────

    fn cached_cloud_image_models(&self) -> std::collections::HashMap<String, Vec<CloudMediaModel>> {
        self.store()
            .setting(SETTING_MEDIA_CLOUD_MODELS)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save_cached_cloud_image_models(
        &self,
        provider_id: &str,
        models: Vec<CloudMediaModel>,
    ) {
        let mut all = self.cached_cloud_image_models();
        all.insert(provider_id.to_string(), models);
        if let Ok(json) = serde_json::to_string(&all) {
            let _ = self.store().set_setting(SETTING_MEDIA_CLOUD_MODELS, &json);
        }
    }

    pub(crate) fn remove_cached_cloud_image_models(&self, provider_id: &str) {
        let mut all = self.cached_cloud_image_models();
        if all.remove(provider_id).is_some()
            && let Ok(json) = serde_json::to_string(&all)
        {
            let _ = self.store().set_setting(SETTING_MEDIA_CLOUD_MODELS, &json);
        }
    }

    fn cached_cloud_video_models(&self) -> std::collections::HashMap<String, Vec<CloudMediaModel>> {
        self.store()
            .setting(SETTING_MEDIA_CLOUD_VIDEO_MODELS)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save_cached_cloud_video_models(
        &self,
        provider_id: &str,
        models: Vec<CloudMediaModel>,
    ) {
        let mut all = self.cached_cloud_video_models();
        all.insert(provider_id.to_string(), models);
        if let Ok(json) = serde_json::to_string(&all) {
            let _ = self
                .store()
                .set_setting(SETTING_MEDIA_CLOUD_VIDEO_MODELS, &json);
        }
    }

    pub(crate) fn remove_cached_cloud_video_models(&self, provider_id: &str) {
        let mut all = self.cached_cloud_video_models();
        if all.remove(provider_id).is_some()
            && let Ok(json) = serde_json::to_string(&all)
        {
            let _ = self
                .store()
                .set_setting(SETTING_MEDIA_CLOUD_VIDEO_MODELS, &json);
        }
    }

    /// I provider cloud già configurati che supportano immagini e video (OpenAI,
    /// Google Gemini), in ordine alfabetico.
    pub(crate) fn cloud_media_providers(&self) -> Vec<CloudMediaProvider> {
        let cached = self.cached_cloud_image_models();
        let cached_video = self.cached_cloud_video_models();
        let mut providers = self.stored_providers().unwrap_or_default();
        providers.sort_by_key(|p| p.name.to_lowercase());
        providers
            .into_iter()
            .filter_map(|provider| {
                let service = cloud_images::detect_service(&provider)?;
                let has_key = matches!(secrets::api_key(&provider.id), Ok(Some(_)));
                let (models, fetched) = match cached.get(&provider.id) {
                    Some(list) if !list.is_empty() => (list.clone(), true),
                    _ => {
                        // Unisce eventuali modelli di immagini già presenti
                        // nell'elenco chat del provider con quelli di base.
                        let mut merged = cloud_images::models_from_provider(&provider, service);
                        for fallback in cloud_images::default_models(service) {
                            if !merged.iter().any(|m| m.id == fallback.id) {
                                merged.push(fallback);
                            }
                        }
                        (merged, false)
                    }
                };
                let (video_models, video_fetched) = match cached_video.get(&provider.id) {
                    Some(list) if !list.is_empty() => (list.clone(), true),
                    _ => (cloud_videos::default_models(service), false),
                };
                Some(CloudMediaProvider {
                    id: provider.id,
                    name: provider.name,
                    service,
                    has_key,
                    models,
                    fetched,
                    video_models,
                    video_fetched,
                })
            })
            .collect()
    }

    /// Scarica dal servizio cloud scelto l'elenco aggiornato dei modelli di
    /// immagini e video disponibili e lo salva nell'archivio.
    pub async fn refresh_media_cloud_models(
        &self,
        provider_id: &str,
    ) -> Result<Vec<CloudMediaModel>> {
        let provider = self.provider(provider_id)?;
        let key = secrets::api_key(provider_id)?
            .ok_or_else(|| Error::msg("Inserisci prima la chiave API di questo provider."))?;
        let models = cloud_images::fetch_image_models(&self.cloud_http, &provider, &key).await?;
        self.save_cached_cloud_image_models(provider_id, models.clone());
        if let Ok(video_models) =
            cloud_videos::fetch_video_models(&self.cloud_http, &provider, &key).await
            && !video_models.is_empty()
        {
            self.save_cached_cloud_video_models(provider_id, video_models);
        }
        Ok(models)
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
        let has_nvidia = memory.gpu.as_ref().is_some_and(|g| g.is_nvidia());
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
                let (est_w, est_h) = spec
                    .video
                    .map_or((spec.base_side, spec.base_side), |v| (v.width, v.height));
                let need = diffusion::memory_need(spec, est_w, est_h);
                let files: Vec<ComponentInfo> = spec
                    .slots
                    .iter()
                    .map(|slot| {
                        let component = catalog
                            .and_then(|m| m.components().find(|c| c.file_id() == slot.file_id));
                        ComponentInfo {
                            slot: slot.slot.clone(),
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
                    video: spec.video,
                }
            })
            .collect();
        let recommended_by_use = [
            (ModelUse::EditImage, "editImage"),
            (ModelUse::Inpaint, "inpaint"),
            (ModelUse::Upscale, "upscale"),
            (ModelUse::CreateVideo, "createVideo"),
            (ModelUse::EditVideo, "editVideo"),
        ]
        .into_iter()
        .filter_map(|(wanted, key)| {
            recommended_for(&models, wanted).map(|id| (key.to_string(), id.to_string()))
        })
        .collect();
        MediaStatus {
            build: diffusion::SD_CPP_BUILD,
            recommended_variant: if has_nvidia && !SdVariant::Cuda.files().is_empty() {
                SdVariant::Cuda
            } else {
                SdVariant::Vulkan
            },
            variants: SdVariant::ALL
                .into_iter()
                .filter(|variant| !variant.files().is_empty())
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
            cloud_providers: self.cloud_media_providers(),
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
            let files = variant.files();
            if files.is_empty() {
                return Err(Error::msg(
                    "Questa variante di stable-diffusion.cpp non è disponibile per questo sistema.",
                ));
            }
            let target = bin_dir.join(variant.dir_name());
            let _turn = self.media_idle(|c| c.exe.starts_with(&target)).await?;
            install::install_archives(
                &self.cloud_http,
                &bin_dir,
                &variant.dir_name(),
                &SdVariant::release_url(),
                files,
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
        // File temporanei dell'API e degli strumenti rimasti da una chiusura improvvisa.
        for entry in std::fs::read_dir(self.data_dir.join("tmp"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(API_TMP_PREFIX) || name.starts_with(TOOL_TMP_PREFIX) {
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
                Some(ModelUse::CreateVideo) => &mut settings.video_model,
                Some(ModelUse::EditVideo) => &mut settings.video_edit_model,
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
        self.add_media_model_with_slots(path, kind, base, name, std::collections::BTreeMap::new())
            .await
    }

    /// Come [`Core::add_media_model`], ma permette di fornire anche i file
    /// secondari (VAE, text encoder, high-noise diffusion model, …) al posto di
    /// quelli del modello base del catalogo (immagini e video).
    pub async fn add_media_model_with_slots(
        &self,
        path: &str,
        kind: UserModelKind,
        base: Option<String>,
        name: &str,
        extra_slots: std::collections::BTreeMap<String, String>,
    ) -> Result<String> {
        let base_model = match kind {
            UserModelKind::Variant => {
                let base_id = base.ok_or_else(|| {
                    Error::msg("Scegli il modello del catalogo da cui prendere gli altri file.")
                })?;
                let model = diffusion::catalog_model(&base_id)
                    .ok_or_else(|| Error::msg("Modello sconosciuto."))?;
                Some(model)
            }
            _ => None,
        };
        let (main_slot_name, category) = match kind {
            UserModelKind::Sd1 | UserModelKind::Sdxl => ("model", "checkpoints"),
            UserModelKind::Variant => {
                let model = base_model.expect("controllato");
                main_slot(model.slots.iter().map(|(slot, c)| (*slot, c.category))).ok_or_else(
                    || Error::msg("Questo modello non ha un file principale da sostituire."),
                )?
            }
        };
        let allowed_ext = if category == "upscale_models" {
            &["pth", "safetensors", "gguf", "ckpt", "sft"][..]
        } else {
            MODEL_EXTENSIONS
        };
        let (file, size) = self.import_model_file(path, category, allowed_ext).await?;
        let mut extra_files = std::collections::BTreeMap::new();
        if let Some(model) = base_model {
            for (slot_name, slot_path) in extra_slots {
                let slot_path = slot_path.trim();
                if slot_path.is_empty() || slot_name == main_slot_name {
                    continue;
                }
                let Some((_, component)) = model.slots.iter().find(|(s, _)| *s == slot_name) else {
                    continue;
                };
                let (imported, imported_size) = self
                    .import_model_file(slot_path, component.category, MODEL_EXTENSIONS)
                    .await?;
                extra_files.insert(
                    slot_name,
                    media::UserModelSlot {
                        file: imported,
                        size: imported_size,
                    },
                );
            }
        }
        let mut settings = self.media_settings();
        let id = next_user_id(settings.user_models.iter().map(|u| u.id.as_str()), "user-");
        let name = clean_name(name, &file);
        settings.user_models.push(UserModel {
            id: id.clone(),
            name,
            kind,
            file,
            size,
            base: base_model.map(|m| m.id.to_string()),
            extra_files,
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
        // I file propri dell'utente (principale + eventuali slot secondari);
        // quelli presi dal catalogo restano.
        let mut own_file_names: Vec<&str> = vec![user.file.as_str()];
        own_file_names.extend(user.extra_files.values().map(|s| s.file.as_str()));
        if let Some(spec) = &spec {
            for slot in &spec.slots {
                let fname = slot.file_id.rsplit('/').next().unwrap_or_default();
                if !own_file_names.contains(&fname) {
                    continue;
                }
                let used_elsewhere =
                    settings.user_models.iter().filter(|u| u.id != id).any(|u| {
                        u.file == fname || u.extra_files.values().any(|s| s.file == fname)
                    });
                let path = diffusion::models_dir(&self.data_dir).join(&slot.file_id);
                if path.is_file() && !used_elsewhere {
                    std::fs::remove_file(&path)?;
                }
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
        let is_cloud = request.is_cloud();
        let (id, cancel) = self.enqueue_media_job(request)?;
        let core = self.clone();
        tokio::spawn(async move {
            // Un lavoro cloud non occupa la GPU e parte subito accanto ai
            // lavori locali (ADR 0040).
            let result = if is_cloud {
                core.run_cloud_image_job(id, cancel.clone()).await
            } else {
                core.run_image_job(id, cancel.clone(), true)
                    .await
                    .map(|_| ())
            };
            core.finish_media_job(id, is_cloud, &cancel, &result);
        });
        Ok(id)
    }

    /// Controlla la richiesta e registra il lavoro nell'elenco (fase `Queued`).
    fn enqueue_media_job(&self, request: &ImageRequest) -> Result<(u64, Arc<Cancel>)> {
        let is_cloud = request.is_cloud();
        if is_cloud {
            self.check_monthly_spend()?;
        }
        let request = self.checked_image_request(request)?;
        let id = self.media.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(Cancel::default());
        let (model_name, origin, steps, estimate_secs, offload) = if is_cloud {
            let provider_id = request.provider_id.as_deref().expect("controllato");
            let provider = self.provider(provider_id)?;
            let is_video = request.mode.is_video();
            let name = self
                .cloud_media_providers()
                .into_iter()
                .find(|p| p.id == provider.id)
                .and_then(|p| {
                    let list = if is_video { p.video_models } else { p.models };
                    list.into_iter().find(|m| m.id == request.model)
                })
                .map(|m| m.name)
                .unwrap_or_else(|| request.model.clone());
            (name, provider.name, 0, None, false)
        } else {
            let model = self.media_model(&request.model).expect("controllato");
            let megapixels = f64::from(request.width) * f64::from(request.height) / 1_000_000.0;
            let upscale = matches!(request.mode, EditMode::Upscale | EditMode::UpscaleVideo);
            let steps = if upscale {
                0
            } else {
                request.steps.unwrap_or(model.steps)
            };
            let settings = self.media_settings();
            let work_factor = if matches!(
                request.mode,
                EditMode::CreateVideo | EditMode::EditVideo | EditMode::ExtendVideo
            ) {
                f64::from(request.video_frames.unwrap_or(16)) / 16.0
            } else {
                f64::from(request.count)
            };
            let estimate_secs =
                settings
                    .timings
                    .get(&model.id)
                    .filter(|_| !upscale)
                    .map(|per_step| {
                        let overhead = settings
                            .timings
                            .get(&overhead_key(&model.id))
                            .copied()
                            .unwrap_or(0.0);
                        (per_step * f64::from(steps) + overhead) * megapixels * work_factor
                    });
            (
                model.display_name.clone(),
                "local".to_string(),
                steps,
                estimate_secs,
                request.memory == MemoryMode::Offload,
            )
        };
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
                    model_name,
                    origin,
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
                    offload,
                    freed_gpu: false,
                    notice: None,
                    progress_percent: None,
                    request,
                },
                cancel: cancel.clone(),
                preview: None,
                started: None,
            });
        }
        Ok((id, cancel))
    }

    /// Chiude un lavoro: aggiorna stato, durata e registro, e toglie l'anteprima.
    fn finish_media_job(&self, id: u64, is_cloud: bool, cancel: &Cancel, result: &Result<()>) {
        self.update_media_job(id, |job| {
            job.info.phase = match result {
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
                    "immagini {:?} ({:?}, {}): {} con {} in {:.0} s",
                    job.info.phase,
                    job.info.request.mode,
                    job.info.origin,
                    job.info.results.len(),
                    job.info.model_name,
                    job.info.elapsed_secs
                ));
            }
        });
        if !is_cloud {
            *self
                .media
                .last_use
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
        }
    }

    /// La richiesta con i valori mancanti presi dal modello, le misure
    /// portate al multiplo che il modello vuole e, per "Modifica", la misura
    /// dell'immagine da modificare. La maschera dipinta finisce in un file.
    fn checked_image_request(&self, request: &ImageRequest) -> Result<ImageRequest> {
        if request.is_cloud() {
            return self.checked_cloud_image_request(request);
        }
        let mut request = request.clone();
        let settings = self.media_settings();
        let wanted = match request.mode {
            EditMode::Create => ModelUse::CreateImage,
            EditMode::Instruct => ModelUse::EditImage,
            EditMode::Inpaint | EditMode::Outpaint => ModelUse::Inpaint,
            EditMode::Upscale | EditMode::UpscaleVideo => ModelUse::Upscale,
            EditMode::CreateVideo | EditMode::ExtendVideo => ModelUse::CreateVideo,
            EditMode::EditVideo => ModelUse::EditVideo,
        };
        let usable = |m: &ModelSpec| match request.mode {
            EditMode::Inpaint | EditMode::Outpaint => m.can_inpaint(),
            EditMode::ExtendVideo => m.can_extend_video(),
            _ => m.can(wanted),
        };
        if request.model.is_empty() {
            // Quello scelto per quest'uso, se no il primo scaricato (come fa
            // la pagina).
            let chosen = match request.mode {
                EditMode::Create => settings.model.clone(),
                EditMode::Instruct => settings.edit_model.clone(),
                EditMode::Inpaint | EditMode::Outpaint => settings.inpaint_model.clone(),
                EditMode::Upscale | EditMode::UpscaleVideo => settings.upscale_model.clone(),
                EditMode::CreateVideo => settings.video_model.clone(),
                EditMode::EditVideo => settings.video_edit_model.clone(),
                EditMode::ExtendVideo => settings
                    .video_model
                    .clone()
                    .filter(|id| self.media_model(id).is_some_and(|m| m.can_extend_video()))
                    .or_else(|| settings.video_edit_model.clone()),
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
            if request.mode == EditMode::EditVideo {
                Error::msg(
                    "Scegli o scarica un modello Wan VACE (Modelli → Per modificare video) dalla pagina Immagini e video.",
                )
            } else if request.mode == EditMode::UpscaleVideo {
                Error::msg("Scarica Real-ESRGAN (Modelli → Per ingrandire) dalla pagina Immagini e video.")
            } else if request.mode.is_video() {
                Error::msg("Scegli o scarica un modello video dalla pagina Immagini e video.")
            } else {
                Error::msg("Scegli o scarica un modello di immagini dalla pagina Immagini e video.")
            }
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
            EditMode::Create
                | EditMode::Instruct
                | EditMode::Inpaint
                | EditMode::CreateVideo
                | EditMode::EditVideo
                | EditMode::ExtendVideo
        );
        if needs_prompt && request.prompt.is_empty() {
            return Err(Error::msg(match request.mode {
                EditMode::Create | EditMode::CreateVideo => "Scrivi che cosa creare.",
                EditMode::Instruct => "Scrivi che cosa cambiare.",
                EditMode::EditVideo => "Scrivi come cambiare stile o contenuto del video.",
                EditMode::ExtendVideo => "Scrivi come continuare il video.",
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
            request.end_image = None;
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

        if request.mode == EditMode::CreateVideo {
            let defaults = model
                .video
                .ok_or_else(|| Error::msg("Questo modello non supporta la creazione di video."))?;
            request.source_image = None;
            request.mask_png = None;
            request.mask_file = None;
            request.count = 1;
            let side = |v: u32, fallback: u32| {
                diffusion::align(if v == 0 { fallback } else { v }, model.size_multiple)
                    .clamp(64, 2048)
            };
            request.width = side(request.width, defaults.width);
            request.height = side(request.height, defaults.height);
            let fps = request.fps.unwrap_or(defaults.fps).clamp(1, 60);
            let raw_frames = if let Some(f) = request.video_frames.filter(|&f| f > 0) {
                f
            } else if let Some(secs) = request.duration_secs.filter(|&s| s > 0) {
                secs.saturating_mul(fps).saturating_add(1)
            } else {
                defaults.default_frames
            };
            let frames =
                diffusion::align_video_frames(raw_frames.clamp(5, 481), defaults.frame_step);
            request.fps = Some(fps);
            request.video_frames = Some(frames);
            request.duration_secs = Some(
                ((f64::from(frames.saturating_sub(1)) / f64::from(fps)).round() as u32).max(1),
            );
            if let Some(path) = &request.init_image {
                if !defaults.init_image {
                    return Err(Error::msg(format!(
                        "{} crea video solo dal testo: togli l'immagine di partenza o scegli Wan 2.2 TI2V 5B.",
                        model.display_name
                    )));
                }
                check_input_file(path, "L'immagine di partenza non esiste più.")?;
            }
            if let Some(path) = &request.end_image {
                if !defaults.end_image {
                    return Err(Error::msg(format!(
                        "{} non supporta l'ultimo fotogramma: toglilo o scegli Wan 2.2 TI2V 5B.",
                        model.display_name
                    )));
                }
                check_input_file(path, "L'ultimo fotogramma scelto non esiste più.")?;
            }
            return Ok(request);
        }

        // Video → Modifica (ingrandisci, cambia stile con Wan VACE, continua).
        if request.mode.is_video_edit() {
            let source = request
                .source_video
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| Error::msg("Scegli il video da modificare."))?;
            let info = video::probe_video(Path::new(&source))?;
            request.source_video = Some(source);
            request.source_image = None;
            request.init_image = None;
            request.end_image = None;
            request.mask_png = None;
            request.mask_file = None;
            request.count = 1;
            match request.mode {
                EditMode::UpscaleVideo => {
                    request.scale = if request.scale == 2 { 2 } else { 4 };
                    request.width = info.width * request.scale;
                    request.height = info.height * request.scale;
                    request.fps = Some(info.fps);
                    request.video_frames = Some(info.frame_count);
                    request.duration_secs = Some(info.duration_secs.round().max(1.0) as u32);
                    request.loras.clear();
                }
                EditMode::EditVideo => {
                    let defaults = model.video.ok_or_else(|| {
                        Error::msg("Questo modello non supporta la modifica di video.")
                    })?;
                    let area = f64::from(defaults.width) * f64::from(defaults.height);
                    let (work_w, work_h) = if request.width > 0 && request.height > 0 {
                        (
                            diffusion::align(request.width, model.size_multiple).clamp(64, 2048),
                            diffusion::align(request.height, model.size_multiple).clamp(64, 2048),
                        )
                    } else {
                        picture::working_size(info.width, info.height, area, model.size_multiple)
                    };
                    request.width = work_w;
                    request.height = work_h;
                    let fps = request.fps.unwrap_or(info.fps).clamp(1, 60);
                    request.fps = Some(fps);
                    request.video_frames = Some(info.frame_count.max(1));
                    request.duration_secs = Some(
                        ((f64::from(info.frame_count) / f64::from(fps)).round() as u32).max(1),
                    );
                    request.strength = Some(request.strength.unwrap_or(0.85).clamp(0.05, 1.0));
                }
                EditMode::ExtendVideo => {
                    let defaults = model.video.ok_or_else(|| {
                        Error::msg("Questo modello non supporta la continuazione di video.")
                    })?;
                    let area = f64::from(defaults.width) * f64::from(defaults.height);
                    let (work_w, work_h) = if request.width > 0 && request.height > 0 {
                        (
                            diffusion::align(request.width, model.size_multiple).clamp(64, 2048),
                            diffusion::align(request.height, model.size_multiple).clamp(64, 2048),
                        )
                    } else {
                        picture::working_size(info.width, info.height, area, model.size_multiple)
                    };
                    request.width = work_w;
                    request.height = work_h;
                    let fps = request.fps.unwrap_or(info.fps).clamp(1, 60);
                    let raw_frames = if let Some(f) = request.video_frames.filter(|&f| f > 0) {
                        f
                    } else if let Some(secs) = request.duration_secs.filter(|&s| s > 0) {
                        secs.saturating_mul(fps).saturating_add(1)
                    } else {
                        defaults.default_frames
                    };
                    let frames = diffusion::align_video_frames(
                        raw_frames.clamp(5, 1441),
                        defaults.frame_step,
                    );
                    request.fps = Some(fps);
                    request.video_frames = Some(frames);
                    request.duration_secs = Some(
                        ((f64::from(frames.saturating_sub(1)) / f64::from(fps)).round() as u32)
                            .max(1),
                    );
                }
                _ => {}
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
            EditMode::Instruct if request.width > 0 && request.height > 0 => {
                request.width =
                    diffusion::align(request.width, model.size_multiple).clamp(64, 4096);
                request.height =
                    diffusion::align(request.height, model.size_multiple).clamp(64, 4096);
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
            let inside_masks = path
                .canonicalize()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .zip(masks.canonicalize().ok())
                .is_some_and(|(parent, root)| parent == root);
            if !inside_masks || !path.is_file() {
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

    /// Controlla una richiesta destinata a un servizio cloud (OpenAI o Google).
    fn checked_cloud_image_request(&self, request: &ImageRequest) -> Result<ImageRequest> {
        let mut request = request.clone();
        let provider_id = request
            .provider_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::msg("Scegli un servizio cloud."))?
            .to_string();
        let provider = self.provider(&provider_id)?;
        let service = cloud_images::detect_service(&provider).ok_or_else(|| {
            Error::msg("Questo provider non è ancora supportato per la creazione di immagini.")
        })?;
        if secrets::api_key(&provider.id)?.is_none() {
            return Err(Error::msg(
                "Inserisci prima la chiave API di questo provider.",
            ));
        }
        match (service, request.mode) {
            (_, EditMode::Upscale) => {
                return Err(Error::msg(
                    "L'ingrandimento ×2 o ×4 è disponibile solo in locale.",
                ));
            }
            (_, EditMode::UpscaleVideo) => {
                return Err(Error::msg(
                    "L'ingrandimento dei video è disponibile solo in locale (con Real-ESRGAN).",
                ));
            }
            (CloudMediaService::Google, EditMode::Inpaint | EditMode::Outpaint) => {
                return Err(Error::msg(
                    "Google Gemini modifica solo a parole: per rifare una zona o allargare la tela usa un modello locale o OpenAI.",
                ));
            }
            _ => {}
        }
        request.provider_id = Some(provider.id.clone());
        request.model = request.model.trim().to_string();
        let is_video = request.mode.is_video();
        if request.model.is_empty() {
            request.model = self
                .cloud_media_providers()
                .into_iter()
                .find(|p| p.id == provider.id)
                .and_then(|p| {
                    let list = if is_video { p.video_models } else { p.models };
                    list.into_iter().next()
                })
                .map(|m| m.id)
                .ok_or_else(|| {
                    if is_video {
                        Error::msg("Scegli un modello cloud per i video.")
                    } else {
                        Error::msg("Scegli un modello cloud per le immagini.")
                    }
                })?;
        }
        request.prompt = request.prompt.trim().to_string();
        let needs_prompt = matches!(
            request.mode,
            EditMode::Create
                | EditMode::Instruct
                | EditMode::Inpaint
                | EditMode::CreateVideo
                | EditMode::EditVideo
                | EditMode::ExtendVideo
        );
        if needs_prompt && request.prompt.is_empty() {
            return Err(Error::msg(match request.mode {
                EditMode::Create | EditMode::CreateVideo => "Scrivi che cosa creare.",
                EditMode::Instruct => "Scrivi che cosa cambiare.",
                EditMode::EditVideo => "Scrivi come cambiare stile o contenuto del video.",
                EditMode::ExtendVideo => "Scrivi come continuare il video.",
                _ => "Scrivi che cosa mettere nella zona dipinta.",
            }));
        }
        request.count = if is_video {
            1
        } else {
            request.count.clamp(1, cloud_images::MAX_CLOUD_IMAGES)
        };
        // I parametri solo locali non si usano nel cloud (Google Veo accetta
        // però `negativePrompt`).
        if !(is_video && service == CloudMediaService::Google) {
            request.negative_prompt.clear();
        }
        request.seed = None;
        request.steps = None;
        request.cfg = None;
        request.strength = None;
        request.loras.clear();
        request.memory = MemoryMode::Auto;
        request.cloud_format = request
            .cloud_format
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        request.cloud_quality = request
            .cloud_quality
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if is_video {
            request.source_image = None;
            request.mask_png = None;
            request.mask_file = None;
            request.duration_secs = request.duration_secs.map(|s| s.clamp(1, 60));
            request.cloud_video_id = request
                .cloud_video_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if request.mode.is_video_edit() {
                let source = request
                    .source_video
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| Error::msg("Scegli il video da modificare."))?;
                let info = video::probe_video(Path::new(&source))?;
                request.source_video = Some(source);
                request.init_image = None;
                request.end_image = None;
                request.width = info.width;
                request.height = info.height;
                request.fps = Some(info.fps);
                return Ok(request);
            }
            if let Some(path) = &request.init_image {
                check_input_file(path, "L'immagine di partenza non esiste più.")?;
            }
            if let Some(path) = &request.end_image {
                if service == CloudMediaService::OpenAi {
                    return Err(Error::msg(
                        "OpenAI Sora non supporta l'ultimo fotogramma: toglilo oppure usa Google Veo o un modello locale.",
                    ));
                }
                check_input_file(path, "L'ultimo fotogramma scelto non esiste più.")?;
            }
            return Ok(request);
        }

        if request.mode == EditMode::Create {
            request.source_image = None;
            request.mask_png = None;
            request.mask_file = None;
            request.end_image = None;
            if let Some(path) = &request.init_image {
                check_input_file(path, "L'immagine di partenza non esiste più.")?;
            }
            return Ok(request);
        }

        // "Modifica" nel cloud: controlla l'immagine sorgente e l'eventuale maschera.
        request.init_image = None;
        let source = request
            .source_image
            .clone()
            .ok_or_else(|| Error::msg("Scegli l'immagine da modificare."))?;
        check_input_file(&source, "L'immagine da modificare non esiste più.")?;
        let header = read_head(&source)?;
        let (source_w, source_h) = picture::size_of(&header)?;
        request.width = source_w;
        request.height = source_h;
        if request.mode == EditMode::Outpaint {
            let e = request.expand;
            if e.is_empty() {
                return Err(Error::msg("Scegli di quanto allargare almeno un lato."));
            }
            let limit_w = source_w.saturating_mul(4);
            let limit_h = source_h.saturating_mul(4);
            if e.left + e.right > limit_w || e.top + e.bottom > limit_h {
                return Err(Error::msg(
                    "Si può allargare al massimo di 4 volte la misura dell'immagine per lato.",
                ));
            }
            request.width = source_w + e.left + e.right;
            request.height = source_h + e.top + e.bottom;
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
            let inside_masks = path
                .canonicalize()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .zip(masks.canonicalize().ok())
                .is_some_and(|(parent, root)| parent == root);
            if !inside_masks || !path.is_file() {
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

    /// Svolge un lavoro locale: aspetta il turno, controlla la memoria, lavora.
    /// Con `save_to_gallery == false` (API locale) non salva nella galleria e
    /// restituisce i byte PNG generati.
    async fn run_image_job(
        &self,
        id: u64,
        cancel: Arc<Cancel>,
        save_to_gallery: bool,
    ) -> Result<Vec<Vec<u8>>> {
        let _turn = tokio::select! {
            turn = self.media.queue.lock() => turn,
            _ = cancel.cancelled() => return Ok(Vec::new()),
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
            self.run_upscale(id, &model, &request, &installed, &settings, &cancel)
                .await?;
            return Ok(Vec::new());
        }
        if request.mode == EditMode::UpscaleVideo {
            self.run_video_upscale(id, &model, &request, &installed, &settings, &cancel)
                .await?;
            return Ok(Vec::new());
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
        let result = match request.mode {
            EditMode::CreateVideo => self
                .generate_video(id, &model, &request, config, vae_tiling, &settings, &cancel)
                .await
                .map(|()| Vec::new()),
            EditMode::EditVideo => self
                .run_video_edit(id, &model, &request, config, vae_tiling, &settings, &cancel)
                .await
                .map(|()| Vec::new()),
            EditMode::ExtendVideo => self
                .run_video_extend(id, &model, &request, config, vae_tiling, &settings, &cancel)
                .await
                .map(|()| Vec::new()),
            _ => {
                self.generate_images(
                    id,
                    &model,
                    &request,
                    config,
                    vae_tiling,
                    &settings,
                    &cancel,
                    save_to_gallery,
                )
                .await
            }
        };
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
        let need = if request.mode == EditMode::CreateVideo {
            let frames = request
                .video_frames
                .or_else(|| model.video.map(|v| v.default_frames))
                .unwrap_or(49);
            diffusion::video_memory_need(model, request.width, request.height, frames)
        } else if matches!(request.mode, EditMode::EditVideo | EditMode::ExtendVideo) {
            // I video lunghi si lavorano a pezzi sovrapposti: basta che nella
            // VRAM entri almeno un pezzo (minimo 5–17 fotogrammi).
            let step = model.video.map_or(4, |v| v.frame_step.max(1));
            let min_chunk = request.video_frames.unwrap_or(17).min(17).max(step + 1);
            let aligned = diffusion::align_video_frames(min_chunk, step);
            diffusion::video_memory_need(model, request.width, request.height, aligned)
        } else {
            diffusion::memory_need(model, request.width, request.height)
        };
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
        save_to_gallery: bool,
    ) -> Result<Vec<Vec<u8>>> {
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
                _ = cancel.cancelled() => return Ok(Vec::new()),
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
                    return Ok(Vec::new());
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
                    let need = if request.mode == EditMode::CreateVideo {
                        let frames = request
                            .video_frames
                            .or_else(|| model.video.map(|v| v.default_frames))
                            .unwrap_or(49);
                        diffusion::video_memory_need(model, request.width, request.height, frames)
                    } else {
                        diffusion::memory_need(model, request.width, request.height)
                    };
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
            "cancelled" => return Ok(Vec::new()),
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
        self.record_media_timing(
            model,
            request,
            steps,
            sampling_secs,
            (!fresh).then_some(total_secs),
        );
        if save_to_gallery {
            self.save_images(id, model, request, Some(seed), steps, cfg, settings, images)
                .await?;
            Ok(Vec::new())
        } else {
            Ok(images)
        }
    }

    /// Crea un video in locale tramite `sd-server /sdcpp/v1/vid_gen`, decodifica
    /// i fotogrammi dall'AVI MJPEG e li codifica in MP4 H.264 (o sequenza PNG di
    /// riserva se manca il codificatore di sistema).
    #[allow(clippy::too_many_arguments)]
    async fn generate_video(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        config: ServerConfig,
        vae_tiling: bool,
        settings: &MediaSettings,
        cancel: &Cancel,
    ) -> Result<()> {
        struct VideoFramePair {
            init: Option<Vec<u8>>,
            end: Option<Vec<u8>>,
        }
        let init_path = request.init_image.clone();
        let end_path = request.end_image.clone();
        let frames = tokio::task::spawn_blocking(move || -> Result<VideoFramePair> {
            let read = |path: Option<String>, msg: &str| -> Result<Option<Vec<u8>>> {
                let Some(path) = path else {
                    return Ok(None);
                };
                let bytes = std::fs::read(&path)?;
                if !picture::is_png(&bytes) && !picture::is_jpeg(&bytes) {
                    return Err(Error::msg(msg.to_string()));
                }
                Ok(Some(bytes))
            };
            Ok(VideoFramePair {
                init: read(
                    init_path,
                    "L'immagine di partenza deve essere un PNG o un JPEG.",
                )?,
                end: read(
                    end_path,
                    "L'ultimo fotogramma deve essere un PNG o un JPEG.",
                )?,
            })
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        let (init_bytes, end_bytes) = (frames.init, frames.end);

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
        let defaults = model.video.expect("controllato");
        let fps = request.fps.unwrap_or(defaults.fps);
        let video_frames = request.video_frames.unwrap_or(defaults.default_frames);

        let mut server = self.media.server.lock().await;
        let same_model = self
            .media
            .server_model
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(model.id.as_str());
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
        let body = diffusion::video_body(&diffusion::VideoRequest {
            model,
            prompt: &request.prompt,
            negative_prompt: &request.negative_prompt,
            width: request.width,
            height: request.height,
            video_frames,
            fps,
            seed,
            steps,
            cfg,
            vae_tiling,
            init_image: init_bytes
                .as_deref()
                .map(|bytes| (bytes, request.strength.unwrap_or(0.85))),
            end_image: end_bytes.as_deref(),
            control_frames: Vec::new(),
            vace_strength: None,
            loras: &loras,
        });
        let remote = running.submit_video(&self.http, &body).await?;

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
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let crashed = !dead.alive();
                    dead.stop().await;
                    if !crashed {
                        return Err(Error::msg(format!("{e}\n{}", sd_log_tail(&log))));
                    }
                    let need = diffusion::video_memory_need(
                        model,
                        request.width,
                        request.height,
                        video_frames,
                    );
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
                    "sd-server non ha creato il video: {}\n{}",
                    if error.message.is_empty() {
                        error.code
                    } else {
                        error.message
                    },
                    sd_log_tail(&log)
                )));
            }
        }
        let avi_bytes = job.video_bytes()?;
        self.update_media_job(id, |job| job.info.stage = "encoding".into());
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
        self.save_local_video(id, model, request, seed, steps, cfg, fps, avi_bytes)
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

    /// Decodifica l'AVI MJPEG di `sd-server`, codifica l'MP4 H.264 (o salva la
    /// sequenza di PNG se manca il codificatore di sistema), genera la
    /// miniatura dal primo fotogramma e aggiunge la voce in galleria.
    #[allow(clippy::too_many_arguments)]
    async fn save_local_video(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        seed: i64,
        steps: u32,
        cfg: f32,
        fps: u32,
        avi_bytes: Vec<u8>,
    ) -> Result<()> {
        let frames = tokio::task::spawn_blocking(move || -> Result<Vec<Rgba>> {
            video::read_avi_frames(&avi_bytes)
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        self.save_local_video_frames(id, model, request, Some(seed), steps, cfg, fps, frames)
            .await
    }

    /// Codifica una sequenza di fotogrammi RGBA in MP4 H.264 (o sequenza PNG di
    /// riserva), crea la miniatura dal primo fotogramma e aggiunge la voce in galleria.
    #[allow(clippy::too_many_arguments)]
    async fn save_local_video_frames(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        seed: Option<i64>,
        steps: u32,
        cfg: f32,
        fps: u32,
        frames: Vec<Rgba>,
    ) -> Result<()> {
        if frames.is_empty() {
            return Err(Error::msg("Nessun fotogramma da salvare nel video."));
        }
        let dir = self.media_output_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(self.media_thumbs_dir())?;
        let stamp = jiff::Timestamp::now()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        let suffix = seed.map_or_else(|| "edit".to_string(), |s| s.to_string());
        let base = format!("{stamp}-{suffix}");
        let mp4_path = unique_video_path(&dir, &base);
        let part_path = mp4_path.with_file_name(format!(
            "{}.part",
            mp4_path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let fallback_dir = unique_dir_path(&dir, &format!("{base}-frames"));

        struct EncodedVideo {
            path: PathBuf,
            width: u32,
            height: u32,
            frame_count: u32,
            thumb_png: Vec<u8>,
            notice: Option<String>,
        }
        let encoded = tokio::task::spawn_blocking(move || -> Result<EncodedVideo> {
            let width = frames[0].width;
            let height = frames[0].height;
            let frame_count = frames.len() as u32;
            let first_png = picture::encode_png(&frames[0])?;
            let thumb_png = diffusion::thumbnail(&first_png, THUMB_SIDE)?;
            match video::encode_mp4(&part_path, &frames, fps) {
                Ok(()) => {
                    if let Err(e) = std::fs::rename(&part_path, &mp4_path) {
                        let _ = std::fs::remove_file(&part_path);
                        return Err(e.into());
                    }
                    Ok(EncodedVideo {
                        path: mp4_path,
                        width,
                        height,
                        frame_count,
                        thumb_png,
                        notice: None,
                    })
                }
                Err(video::EncodeError::Unavailable(notice)) => {
                    let _ = std::fs::remove_file(&part_path);
                    video::save_png_sequence(&fallback_dir, &frames)?;
                    Ok(EncodedVideo {
                        path: fallback_dir,
                        width,
                        height,
                        frame_count,
                        thumb_png,
                        notice: Some(notice),
                    })
                }
                Err(video::EncodeError::Other(e)) => {
                    let _ = std::fs::remove_file(&part_path);
                    Err(e)
                }
            }
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        let EncodedVideo {
            path: final_path,
            width,
            height,
            frame_count,
            thumb_png,
            notice,
        } = encoded;

        let mut saved = request.clone();
        saved.seed = seed;
        saved.count = 1;
        saved.width = width;
        saved.height = height;
        saved.steps = (steps > 0).then_some(steps);
        saved.cfg = (steps > 0).then_some(cfg);
        saved.fps = Some(fps);
        saved.video_frames = Some(frame_count);
        saved.duration_secs = Some(
            ((f64::from(frame_count.saturating_sub(1)) / f64::from(fps.max(1))).round() as u32)
                .max(1),
        );
        saved.memory = MemoryMode::Auto;
        let request_json = serde_json::to_value(&saved)?;
        let path_text = final_path.to_string_lossy().into_owned();
        let item = self.store().add_media_item(&NewMediaItem {
            kind: "video",
            path: &path_text,
            prompt: &request.prompt,
            negative_prompt: &request.negative_prompt,
            model_id: &model.id,
            model_name: &model.display_name,
            origin: "local",
            seed,
            width,
            height,
            request: &request_json,
        })?;
        let thumb_path = self.media_thumbs_dir().join(format!("{item}.png"));
        let _ = std::fs::write(thumb_path, thumb_png);
        self.update_media_job(id, |job| {
            job.info.results.push(item);
            if let Some(msg) = notice {
                job.info.notice = Some(msg);
            }
        });
        Ok(())
    }

    /// Ingrandisce un video fotogramma per fotogramma con Real-ESRGAN (`sd-cli -M upscale`)
    /// e ricodifica il risultato in MP4 H.264 (ADR 0040, fase 5).
    async fn run_video_upscale(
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
        let source = PathBuf::from(request.source_video.as_deref().unwrap_or_default());
        let models_dir = diffusion::models_dir(&self.data_dir);
        let weights = model
            .slots
            .first()
            .map(|s| models_dir.join(&s.file_id))
            .ok_or_else(|| Error::msg("Modello di immagini sconosciuto."))?;

        self.update_media_job(id, |job| job.info.stage = "decoding_video".into());
        let src_for_read = source.clone();
        let decoded = tokio::task::spawn_blocking(move || video::read_video_frames(&src_for_read))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        if cancel.is_cancelled() {
            return Ok(());
        }
        let scale = if request.scale == 2 { 2 } else { 4 };
        let out_w = decoded.width * scale;
        let out_h = decoded.height * scale;
        let total_frames = decoded.frames.len() as u32;
        let memory = tokio::task::spawn_blocking(sysmon::snapshot)
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let single_big = u64::from(decoded.width) * 4 * u64::from(decoded.height) * 4 * 12;
        let frames_ram = u64::from(out_w) * u64::from(out_h) * 4 * u64::from(total_frames);
        let ram_need = single_big.max(frames_ram);
        if ram_need > memory.ram_available_bytes {
            return Err(Error::msg(format!(
                "Per ingrandire questo video servono circa {} GB di RAM libera e ce ne sono {} GB: chiudi qualche programma o scegli ×2.",
                gib(ram_need),
                gib(memory.ram_available_bytes)
            )));
        }
        let need = diffusion::memory_need(model, decoded.width, decoded.height).gpu_bytes;
        if memory.gpu.as_ref().is_some_and(|g| g.free_bytes < need)
            && let Some(server) = self.media.server.lock().await.take()
        {
            server.stop().await;
        }
        let tmp = self.data_dir.join("tmp").join("stable-diffusion");
        std::fs::create_dir_all(&tmp)?;
        let in_png = tmp.join(format!("vupscale-in-{id}.png"));
        let out_png = tmp.join(format!("vupscale-out-{id}.png"));
        let _clean_in = RemoveOnDrop(in_png.clone());
        let _clean_out = RemoveOnDrop(out_png.clone());
        let log = log::dir(&self.data_dir).join(SD_CLI_LOG);
        let device = settings.device.as_deref();

        self.update_media_job(id, |job| {
            job.info.stage = "upscaling".into();
            job.info.step = 0;
            job.info.steps = total_frames;
        });

        let mut upscaled_frames = Vec::with_capacity(decoded.frames.len());
        for (idx, frame) in decoded.frames.into_iter().enumerate() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let in_path = in_png.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                let png = picture::encode_png(&frame)?;
                std::fs::write(&in_path, png)?;
                Ok(())
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
            let _ = std::fs::remove_file(&out_png);

            let finished = diffusion::upscale(
                &cli,
                &weights,
                &in_png,
                &out_png,
                device,
                &log,
                cancel,
                |_, _| {},
            )
            .await?;
            if !finished || cancel.is_cancelled() {
                return Ok(());
            }
            let out_path = out_png.clone();
            let (result_frame, preview_png) =
                tokio::task::spawn_blocking(move || -> Result<(Rgba, Option<Vec<u8>>)> {
                    let bytes = std::fs::read(&out_path)?;
                    let big = picture::decode(&bytes)?;
                    let final_frame = if scale == 2 {
                        picture::resize(&big, big.width / 2, big.height / 2)
                    } else {
                        big
                    };
                    let preview = if idx == 0 || idx % 8 == 0 {
                        let png = picture::encode_png(&final_frame)?;
                        diffusion::thumbnail(&png, THUMB_SIDE).ok()
                    } else {
                        None
                    };
                    Ok((final_frame, preview))
                })
                .await
                .map_err(|e| Error::msg(e.to_string()))??;
            upscaled_frames.push(result_frame);
            self.update_media_job(id, |job| {
                job.info.step = (idx + 1) as u32;
                job.info.steps = total_frames;
                job.info.progress_percent =
                    Some((((idx + 1) as u64 * 100) / u64::from(total_frames.max(1))) as u32);
                if let Some(prev) = preview_png {
                    job.preview = Some(prev);
                    job.info.preview_rev += 1;
                }
            });
        }

        self.update_media_job(id, |job| {
            job.info.stage = "encoding".into();
            job.info.progress_percent = Some(100);
        });
        self.save_local_video_frames(
            id,
            model,
            request,
            None,
            0,
            0.0,
            decoded.fps,
            upscaled_frames,
        )
        .await
    }

    /// Avvia (se serve) `sd-server`, invia un singolo passaggio `/sdcpp/v1/vid_gen`,
    /// ne segue avanzamento e anteprima e restituisce i fotogrammi decodificati
    /// dall'AVI MJPEG (`Ok(None)` se interrotto).
    #[allow(clippy::too_many_arguments)]
    async fn run_sd_video_pass(
        &self,
        id: u64,
        model: &ModelSpec,
        config: &ServerConfig,
        width: u32,
        height: u32,
        video_frames: u32,
        body: &serde_json::Value,
        pass_index: u32,
        pass_total: u32,
        cancel: &Cancel,
    ) -> Result<Option<(Vec<Rgba>, f64, bool)>> {
        let mut server = self.media.server.lock().await;
        let same_model = self
            .media
            .server_model
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(model.id.as_str());
        let fresh = !same_model
            || server
                .as_mut()
                .is_none_or(|s| s.config != *config || !s.alive());
        if fresh {
            if let Some(old) = server.take() {
                old.stop().await;
            }
            self.update_media_job(id, |job| job.info.stage = "starting".into());
            let log = log::dir(&self.data_dir).join(SD_LOG);
            let tmp = self.data_dir.join("tmp").join("stable-diffusion");
            let started = tokio::select! {
                started = SdServer::start(&self.http, config.clone(), &tmp, &log) => started?,
                _ = cancel.cancelled() => return Ok(None),
            };
            *server = Some(started);
            *self
                .media
                .server_model
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(model.id.clone());
        }
        let running = server.as_ref().expect("appena avviato");
        let remote = running.submit_video(&self.http, body).await?;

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
                        stuck.stop().await;
                    }
                    return Ok(None);
                }
            }
            let job = match running.job(&self.http, &remote).await {
                Ok(job) => job,
                Err(e) => {
                    let log = log::dir(&self.data_dir).join(SD_LOG);
                    let Some(mut dead) = server.take() else {
                        return Err(e);
                    };
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let crashed = !dead.alive();
                    dead.stop().await;
                    if !crashed {
                        return Err(Error::msg(format!("{e}\n{}", sd_log_tail(&log))));
                    }
                    let need = diffusion::video_memory_need(model, width, height, video_frames);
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
                entry.info.image = pass_index;
                if pass_total > 1 {
                    entry.info.request.count = pass_total;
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
            "cancelled" => return Ok(None),
            _ => {
                let error = job.error.unwrap_or_default();
                let log = log::dir(&self.data_dir).join(SD_LOG);
                return Err(Error::msg(format!(
                    "sd-server non ha creato il video: {}\n{}",
                    if error.message.is_empty() {
                        error.code
                    } else {
                        error.message
                    },
                    sd_log_tail(&log)
                )));
            }
        }
        let avi_bytes = job.video_bytes()?;
        let frames = tokio::task::spawn_blocking(move || video::read_avi_frames(&avi_bytes))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        Ok(Some((frames, sampling_secs, fresh)))
    }

    /// Stima il budget VRAM disponibile per calcolare la durata massima di ogni
    /// pezzo di video in base all'hardware corrente (ADR 0040).
    async fn video_vram_budget(&self, model: &ModelSpec, config: &ServerConfig) -> Option<u64> {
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
            if reusable { model.download_bytes() } else { 0 }
        };
        let others = !self.loaded_models().is_empty();
        let memory = tokio::task::spawn_blocking(sysmon::snapshot).await.ok()?;
        let gpu = memory.gpu?;
        let reserve = if others {
            local::pool::vram_reserve(gpu.total_bytes)
        } else {
            0
        };
        Some((gpu.free_bytes + resident).saturating_sub(reserve))
    }

    /// Modifica stile o contenuto di un video con Wan 2.1 VACE: calcola in base
    /// alla VRAM quanti fotogrammi lavorano in un colpo, spezza i video lunghi
    /// in pezzi sovrapposti e li fonde dolcemente alla fine (ADR 0040, fase 5).
    #[allow(clippy::too_many_arguments)]
    async fn run_video_edit(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        config: ServerConfig,
        vae_tiling: bool,
        settings: &MediaSettings,
        cancel: &Cancel,
    ) -> Result<()> {
        let source = PathBuf::from(request.source_video.as_deref().unwrap_or_default());
        self.update_media_job(id, |job| job.info.stage = "decoding_video".into());
        let decoded = tokio::task::spawn_blocking(move || video::read_video_frames(&source))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        if cancel.is_cancelled() {
            return Ok(());
        }

        let work_w = request.width;
        let work_h = request.height;
        let fps = request.fps.unwrap_or(decoded.fps).clamp(1, 60);
        let resized: Vec<Rgba> = tokio::task::spawn_blocking(move || {
            decoded
                .frames
                .into_iter()
                .map(|f| {
                    if f.width == work_w && f.height == work_h {
                        f
                    } else {
                        picture::resize(&f, work_w, work_h)
                    }
                })
                .collect()
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))?;

        let defaults = model.video.expect("controllato");
        let step = defaults.frame_step.max(1);
        let budget = self.video_vram_budget(model, &config).await;
        let chunk_cap =
            video::max_frames_for_memory(model, work_w, work_h, budget, config.offload) as usize;
        let overlap = if chunk_cap >= 17 { 5 } else { 1 };
        let chunks = video::plan_video_chunks(resized.len(), chunk_cap, overlap, step as usize);
        if chunks.is_empty() {
            return Err(Error::msg("Il video scelto non contiene fotogrammi."));
        }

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
        let vace_strength = request.strength.unwrap_or(0.85).clamp(0.05, 1.0);
        let total_chunks = chunks.len() as u32;

        let mut generated_chunks: Vec<Vec<Rgba>> = Vec::with_capacity(chunks.len());
        let mut overlaps: Vec<usize> = Vec::with_capacity(chunks.len());
        let mut total_sampling_secs = 0.0f64;

        for (idx, chunk) in chunks.iter().enumerate() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let slice = resized[chunk.start..chunk.end].to_vec();
            let raw_len = slice.len() as u32;
            let aligned_len = diffusion::align_video_frames(raw_len, step);
            let mut padded = slice;
            while (padded.len() as u32) < aligned_len {
                if let Some(last) = padded.last().cloned() {
                    padded.push(last);
                } else {
                    break;
                }
            }
            let control_pngs: Vec<Vec<u8>> =
                tokio::task::spawn_blocking(move || -> Result<Vec<Vec<u8>>> {
                    padded.iter().map(picture::encode_png).collect()
                })
                .await
                .map_err(|e| Error::msg(e.to_string()))??;
            let control_refs: Vec<&[u8]> = control_pngs.iter().map(Vec::as_slice).collect();
            // Il pezzo successivo aggancia il primo fotogramma dall'ultimo del
            // pezzo precedente, per continuità visiva.
            let prev_anchor_png = if idx > 0 {
                generated_chunks
                    .last()
                    .and_then(|prev| {
                        let anchor_at = prev.len().saturating_sub(chunk.overlap_prev.max(1));
                        prev.get(anchor_at)
                    })
                    .map(picture::encode_png)
                    .transpose()?
            } else {
                None
            };
            let body = diffusion::video_body(&diffusion::VideoRequest {
                model,
                prompt: &request.prompt,
                negative_prompt: &request.negative_prompt,
                width: work_w,
                height: work_h,
                video_frames: aligned_len,
                fps,
                seed,
                steps,
                cfg,
                vae_tiling,
                init_image: prev_anchor_png.as_deref().map(|b| (b, 0.85)),
                end_image: None,
                control_frames: control_refs,
                vace_strength: Some(vace_strength),
                loras: &loras,
            });
            let Some((mut out_frames, sampling_secs, _fresh)) = self
                .run_sd_video_pass(
                    id,
                    model,
                    &config,
                    work_w,
                    work_h,
                    aligned_len,
                    &body,
                    (idx + 1) as u32,
                    total_chunks,
                    cancel,
                )
                .await?
            else {
                return Ok(());
            };
            total_sampling_secs += sampling_secs;
            out_frames.truncate(raw_len as usize);
            generated_chunks.push(out_frames);
            overlaps.push(chunk.overlap_prev);
        }

        self.update_media_job(id, |job| job.info.stage = "encoding".into());
        let stitched = video::stitch_chunks(&generated_chunks, &overlaps);
        self.save_local_video_frames(id, model, request, Some(seed), steps, cfg, fps, stitched)
            .await?;
        if total_chunks == 1 {
            self.record_media_timing(model, request, steps, total_sampling_secs, None);
        }
        Ok(())
    }

    /// Continua un video in locale partendo dall'ultimo fotogramma; se la durata
    /// richiesta supera ciò che entra nella VRAM, genera più segmenti in catena
    /// (ciascuno dall'ultimo fotogramma del precedente) e li unisce al video
    /// originale senza un tetto fisso (ADR 0040, fase 5).
    #[allow(clippy::too_many_arguments)]
    async fn run_video_extend(
        &self,
        id: u64,
        model: &ModelSpec,
        request: &ImageRequest,
        config: ServerConfig,
        vae_tiling: bool,
        settings: &MediaSettings,
        cancel: &Cancel,
    ) -> Result<()> {
        let source = PathBuf::from(request.source_video.as_deref().unwrap_or_default());
        self.update_media_job(id, |job| job.info.stage = "decoding_video".into());
        let decoded = tokio::task::spawn_blocking(move || video::read_video_frames(&source))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        if cancel.is_cancelled() {
            return Ok(());
        }
        if decoded.frames.is_empty() {
            return Err(Error::msg("Il video scelto non contiene fotogrammi."));
        }
        let orig_w = decoded.width;
        let orig_h = decoded.height;
        let fps = request.fps.unwrap_or(decoded.fps).clamp(1, 60);
        let work_w = request.width;
        let work_h = request.height;
        let defaults = model.video.expect("controllato");
        let step = defaults.frame_step.max(1);
        let total_add = request.video_frames.unwrap_or(defaults.default_frames);
        let budget = self.video_vram_budget(model, &config).await;
        let seg_cap = video::max_frames_for_memory(model, work_w, work_h, budget, config.offload)
            .max(step + 1);

        // Calcola i segmenti da generare in catena fino a coprire `total_add` fotogrammi.
        let mut segment_lengths = Vec::new();
        let mut remaining = total_add;
        while remaining > 0 {
            let take = remaining.min(seg_cap);
            let aligned = diffusion::align_video_frames(take.max(step + 1), step).min(seg_cap);
            segment_lengths.push(aligned);
            let net = aligned.saturating_sub(1).max(1);
            remaining = remaining.saturating_sub(net);
        }
        let total_segments = segment_lengths.len() as u32;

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

        let mut all_frames = decoded.frames;
        let mut total_sampling_secs = 0.0f64;

        for (seg_idx, &seg_frames) in segment_lengths.iter().enumerate() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            let last_frame = all_frames.last().expect("almeno un fotogramma").clone();
            let init_png = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                let resized = if last_frame.width == work_w && last_frame.height == work_h {
                    last_frame
                } else {
                    picture::resize(&last_frame, work_w, work_h)
                };
                picture::encode_png(&resized)
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))??;

            let body = diffusion::video_body(&diffusion::VideoRequest {
                model,
                prompt: &request.prompt,
                negative_prompt: &request.negative_prompt,
                width: work_w,
                height: work_h,
                video_frames: seg_frames,
                fps,
                seed: seed.wrapping_add(seg_idx as i64) & 0x7FFF_FFFF,
                steps,
                cfg,
                vae_tiling,
                init_image: Some((&init_png, request.strength.unwrap_or(0.85))),
                end_image: None,
                control_frames: Vec::new(),
                vace_strength: None,
                loras: &loras,
            });
            let Some((new_frames, sampling_secs, _fresh)) = self
                .run_sd_video_pass(
                    id,
                    model,
                    &config,
                    work_w,
                    work_h,
                    seg_frames,
                    &body,
                    (seg_idx + 1) as u32,
                    total_segments,
                    cancel,
                )
                .await?
            else {
                return Ok(());
            };
            total_sampling_secs += sampling_secs;
            let fitted: Vec<Rgba> = tokio::task::spawn_blocking(move || {
                new_frames
                    .into_iter()
                    .map(|f| {
                        if f.width == orig_w && f.height == orig_h {
                            f
                        } else {
                            picture::resize(&f, orig_w, orig_h)
                        }
                    })
                    .collect()
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
            if let Some(first_new) = fitted.first()
                && let Some(prev_last) = all_frames.last_mut()
            {
                *prev_last = video::blend_frames(prev_last, first_new, 0.5);
            }
            if fitted.len() > 1 {
                all_frames.extend_from_slice(&fitted[1..]);
            }
        }

        self.update_media_job(id, |job| job.info.stage = "encoding".into());
        self.save_local_video_frames(id, model, request, Some(seed), steps, cfg, fps, all_frames)
            .await?;
        if total_segments == 1 {
            self.record_media_timing(model, request, steps, total_sampling_secs, None);
        }
        Ok(())
    }

    /// Svolge un lavoro di immagini su un servizio cloud (OpenAI o Google).
    /// Non blocca la coda locale della GPU (ADR 0040).
    async fn run_cloud_image_job(&self, id: u64, cancel: Arc<Cancel>) -> Result<()> {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let (request, model_name) = {
            let jobs = self.media.jobs.lock().unwrap_or_else(|e| e.into_inner());
            jobs.iter()
                .find(|j| j.info.id == id)
                .map(|j| (j.info.request.clone(), j.info.model_name.clone()))
                .ok_or_else(|| Error::msg("Lavoro tolto."))?
        };
        let provider_id = request
            .provider_id
            .as_deref()
            .ok_or_else(|| Error::msg("Scegli un servizio cloud."))?;
        let provider = self.provider(provider_id)?;
        let service = cloud_images::detect_service(&provider).ok_or_else(|| {
            Error::msg("Questo provider non è ancora supportato per la creazione di immagini.")
        })?;
        let api_key = secrets::api_key(&provider.id)?
            .ok_or_else(|| Error::msg("Inserisci prima la chiave API di questo provider."))?;
        if request.mode.is_video() {
            return self
                .run_cloud_video_job(
                    id,
                    &request,
                    &model_name,
                    &provider,
                    service,
                    &api_key,
                    &cancel,
                )
                .await;
        }
        let settings = self.media_settings();

        let has_image = request.init_image.is_some() || request.source_image.is_some();
        self.update_media_job(id, |job| {
            job.info.phase = JobPhase::Running;
            job.info.stage = if has_image { "uploading" } else { "cloud" }.into();
            job.started = Some(std::time::Instant::now());
        });

        let req_for_inputs = request.clone();
        let prepared = tokio::task::spawn_blocking(move || prepare_cloud_inputs(&req_for_inputs))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        if cancel.is_cancelled() {
            return Ok(());
        }

        let prompt = if request.mode == EditMode::Outpaint && request.prompt.is_empty() {
            "Seamlessly extend the image into the transparent border areas matching the existing scene, lighting, and style."
        } else {
            &request.prompt
        };
        let format = if matches!(request.mode, EditMode::Inpaint | EditMode::Outpaint) {
            None
        } else {
            request.cloud_format.as_deref()
        };

        self.update_media_job(id, |job| {
            job.info.stage = "cloud".into();
        });

        let mut images = cloud_images::generate(
            &self.cloud_http,
            service,
            provider.base(),
            &api_key,
            cloud_images::CloudImageCall {
                model: &request.model,
                prompt,
                count: request.count,
                format,
                quality: request.cloud_quality.as_deref(),
                image_png: prepared.image_png,
                mask_rgba_png: prepared.mask_rgba_png,
            },
            &cancel,
            |image_index| {
                self.update_media_job(id, |job| {
                    job.info.image = image_index;
                });
            },
        )
        .await?;

        if cancel.is_cancelled() || images.is_empty() {
            return Ok(());
        }

        // Zona e tela allargata: la parte rifatta torna nell'immagine originale
        // alla sua misura, con il bordo sfumato come per i modelli locali.
        if let Some(paste) = prepared.paste {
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

        self.save_cloud_images(id, &request, &model_name, &provider.name, &settings, images)
            .await
    }

    /// Crea o modifica un video su un servizio cloud (OpenAI Sora o Google Veo)
    /// senza occupare la coda locale della GPU (ADR 0040, fasi 4 e 5).
    #[allow(clippy::too_many_arguments)]
    async fn run_cloud_video_job(
        &self,
        id: u64,
        request: &ImageRequest,
        model_name: &str,
        provider: &Provider,
        service: CloudMediaService,
        api_key: &str,
        cancel: &Cancel,
    ) -> Result<()> {
        let has_image = request.init_image.is_some()
            || request.end_image.is_some()
            || request.source_video.is_some();
        self.update_media_job(id, |job| {
            job.info.phase = JobPhase::Running;
            job.info.stage = if request.source_video.is_some() {
                "decoding_video"
            } else if has_image {
                "uploading"
            } else {
                "cloud"
            }
            .into();
            job.started = Some(std::time::Instant::now());
        });

        struct CloudVideoInputs {
            init: Option<Vec<u8>>,
            end: Option<Vec<u8>>,
            source_frames: Option<(Vec<Rgba>, u32)>,
        }
        let mode = request.mode;
        let source_video = request.source_video.clone();
        let init_path = request.init_image.clone();
        let end_path = request.end_image.clone();
        let remix_id = (mode == EditMode::EditVideo && service == CloudMediaService::OpenAi)
            .then_some(request.cloud_video_id.as_deref())
            .flatten();
        let use_remix = remix_id.is_some();

        let inputs = tokio::task::spawn_blocking(move || -> Result<CloudVideoInputs> {
            if let Some(src) = source_video {
                if use_remix {
                    // Remix nativo OpenAI: non serve estrarre i fotogrammi dal disco.
                    return Ok(CloudVideoInputs {
                        init: None,
                        end: None,
                        source_frames: None,
                    });
                }
                let decoded = video::read_video_frames(Path::new(&src))?;
                if decoded.frames.is_empty() {
                    return Err(Error::msg("Il video scelto non contiene fotogrammi."));
                }
                return match mode {
                    EditMode::ExtendVideo => {
                        let last_png =
                            picture::encode_png(decoded.frames.last().expect("non vuoto"))?;
                        Ok(CloudVideoInputs {
                            init: Some(last_png),
                            end: None,
                            source_frames: Some((decoded.frames, decoded.fps)),
                        })
                    }
                    EditMode::EditVideo => {
                        let first_png = picture::encode_png(&decoded.frames[0])?;
                        let end_png =
                            if service == CloudMediaService::Google && decoded.frames.len() > 1 {
                                Some(picture::encode_png(
                                    decoded.frames.last().expect("non vuoto"),
                                )?)
                            } else {
                                None
                            };
                        Ok(CloudVideoInputs {
                            init: Some(first_png),
                            end: end_png,
                            source_frames: None,
                        })
                    }
                    _ => Ok(CloudVideoInputs {
                        init: None,
                        end: None,
                        source_frames: None,
                    }),
                };
            }
            let to_png = |path: Option<String>, msg: &str| -> Result<Option<Vec<u8>>> {
                let Some(path) = path else {
                    return Ok(None);
                };
                let bytes = std::fs::read(&path)?;
                if picture::is_png(&bytes) {
                    return Ok(Some(bytes));
                }
                if picture::is_jpeg(&bytes) {
                    let decoded = picture::decode(&bytes)?;
                    return Ok(Some(picture::encode_png(&decoded)?));
                }
                Err(Error::msg(msg.to_string()))
            };
            Ok(CloudVideoInputs {
                init: to_png(
                    init_path,
                    "L'immagine di partenza deve essere un PNG o un JPEG.",
                )?,
                end: to_png(
                    end_path,
                    "L'ultimo fotogramma deve essere un PNG o un JPEG.",
                )?,
                source_frames: None,
            })
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        let CloudVideoInputs {
            init: init_png,
            end: end_png,
            source_frames,
        } = inputs;

        if cancel.is_cancelled() {
            return Ok(());
        }
        let thumb_source = init_png.clone();
        let output = cloud_videos::generate(
            &self.cloud_http,
            service,
            provider.base(),
            api_key,
            cloud_videos::CloudVideoCall {
                model: &request.model,
                prompt: &request.prompt,
                negative_prompt: (!request.negative_prompt.is_empty())
                    .then_some(request.negative_prompt.as_str()),
                duration_secs: request.duration_secs,
                format: request.cloud_format.as_deref(),
                quality: request.cloud_quality.as_deref(),
                init_image_png: init_png,
                end_image_png: end_png,
                remix_video_id: remix_id,
            },
            cancel,
            |progress| {
                self.update_media_job(id, |job| {
                    job.info.stage = progress.stage.into();
                    job.info.progress_percent = progress.percent;
                });
            },
        )
        .await?;

        let Some(output) = output else {
            return Ok(());
        };
        if cancel.is_cancelled() {
            return Ok(());
        }

        // Per "Continua" nel cloud uniamo il video originale con il seguito ricevuto.
        if mode == EditMode::ExtendVideo
            && let Some((mut orig_frames, orig_fps)) = source_frames
        {
            self.update_media_job(id, |job| job.info.stage = "encoding".into());
            let tmp = self.data_dir.join("tmp").join("stable-diffusion");
            std::fs::create_dir_all(&tmp)?;
            let tmp_cloud = tmp.join(format!("cloud-ext-{id}.mp4"));
            let _clean = RemoveOnDrop(tmp_cloud.clone());
            let cloud_mp4 = output.mp4.clone();
            let stitched_path = tmp.join(format!("cloud-ext-out-{id}.mp4"));
            let _clean_out = RemoveOnDrop(stitched_path.clone());
            let stitched_res = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                std::fs::write(&tmp_cloud, &cloud_mp4)?;
                let cont = video::read_video_frames(&tmp_cloud)?;
                let orig_w = orig_frames[0].width;
                let orig_h = orig_frames[0].height;
                let fitted: Vec<Rgba> = cont
                    .frames
                    .into_iter()
                    .map(|f| {
                        if f.width == orig_w && f.height == orig_h {
                            f
                        } else {
                            picture::resize(&f, orig_w, orig_h)
                        }
                    })
                    .collect();
                if let Some(first_new) = fitted.first()
                    && let Some(prev_last) = orig_frames.last_mut()
                {
                    *prev_last = video::blend_frames(prev_last, first_new, 0.5);
                }
                if fitted.len() > 1 {
                    orig_frames.extend_from_slice(&fitted[1..]);
                }
                video::encode_mp4(&stitched_path, &orig_frames, orig_fps).map_err(|e| match e {
                    video::EncodeError::Unavailable(m) => Error::msg(m),
                    video::EncodeError::Other(e) => e,
                })?;
                Ok(std::fs::read(&stitched_path)?)
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
            if let Ok(full_mp4) = stitched_res {
                return self
                    .save_cloud_video(
                        id,
                        request,
                        model_name,
                        &provider.name,
                        full_mp4,
                        output.remote_id,
                        thumb_source,
                        None,
                    )
                    .await;
            }
            return self
                .save_cloud_video(
                    id,
                    request,
                    model_name,
                    &provider.name,
                    output.mp4,
                    output.remote_id,
                    thumb_source,
                    Some(
                        "Il seguito dal cloud è stato salvato da solo perché il PC non ha potuto unire i due MP4."
                            .into(),
                    ),
                )
                .await;
        }

        self.save_cloud_video(
            id,
            request,
            model_name,
            &provider.name,
            output.mp4,
            output.remote_id,
            thumb_source,
            None,
        )
        .await
    }

    /// Scrive un MP4 arrivato dal cloud (`.mp4.part` → `.mp4`), l'eventuale
    /// miniatura dal fotogramma iniziale e la voce in galleria.
    #[allow(clippy::too_many_arguments)]
    async fn save_cloud_video(
        &self,
        id: u64,
        request: &ImageRequest,
        model_name: &str,
        origin: &str,
        mp4: Vec<u8>,
        remote_id: Option<String>,
        thumb_source: Option<Vec<u8>>,
        notice: Option<String>,
    ) -> Result<()> {
        let dir = self.media_output_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(self.media_thumbs_dir())?;
        let stamp = jiff::Timestamp::now()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        let (width, height) =
            video::mp4_dimensions(&mp4).unwrap_or((request.width, request.height));
        let path = unique_video_path(&dir, &format!("{stamp}-cloud"));
        let part = path.with_file_name(format!(
            "{}.part",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        {
            let (temp, target) = (part.clone(), path.clone());
            tokio::task::spawn_blocking(move || -> Result<()> {
                std::fs::write(&temp, &mp4)?;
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
        saved.count = 1;
        saved.width = width;
        saved.height = height;
        if remote_id.is_some() {
            saved.cloud_video_id = remote_id;
        }
        let request_json = serde_json::to_value(&saved)?;
        let path_text = path.to_string_lossy().into_owned();
        let item = self.store().add_media_item(&NewMediaItem {
            kind: "video",
            path: &path_text,
            prompt: &request.prompt,
            negative_prompt: &request.negative_prompt,
            model_id: &request.model,
            model_name,
            origin,
            seed: None,
            width,
            height,
            request: &request_json,
        })?;
        if let Some(png) = thumb_source {
            let thumb_path = self.media_thumbs_dir().join(format!("{item}.png"));
            tokio::task::spawn_blocking(move || {
                if let Ok(thumb) = diffusion::thumbnail(&png, THUMB_SIDE) {
                    let _ = std::fs::write(thumb_path, thumb);
                }
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        }
        self.update_media_job(id, |job| {
            job.info.results.push(item);
            if let Some(msg) = notice {
                job.info.notice = Some(msg);
            }
        });
        Ok(())
    }

    /// Scrive le immagini arrivate da un servizio cloud (`.part` → `.png`), le
    /// miniature e le voci della galleria con l'origine del servizio.
    async fn save_cloud_images(
        &self,
        id: u64,
        request: &ImageRequest,
        model_name: &str,
        origin: &str,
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
        for png in images {
            let (width, height) =
                diffusion::png_size(&png).unwrap_or((request.width, request.height));
            let bytes = if settings.png_metadata {
                let text =
                    media::png_cloud_parameters(&request.prompt, width, height, model_name, origin);
                diffusion::png_with_text(&png, "parameters", &text)?
            } else {
                png.clone()
            };
            let path = unique_path(&dir, &format!("{stamp}-cloud"));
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
            saved.count = 1;
            saved.width = width;
            saved.height = height;
            let request_json = serde_json::to_value(&saved)?;
            let path_text = path.to_string_lossy().into_owned();
            let item = self.store().add_media_item(&NewMediaItem {
                kind: "image",
                path: &path_text,
                prompt: &request.prompt,
                negative_prompt: "",
                model_id: &request.model,
                model_name,
                origin,
                seed: None,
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
        let factor = if request.mode == EditMode::CreateVideo {
            f64::from(request.video_frames.unwrap_or(16)) / 16.0
        } else {
            f64::from(request.count)
        };
        let work = f64::from(request.width) * f64::from(request.height) / 1_000_000.0 * factor;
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

    /// Verifica che il percorso registrato in galleria stia davvero dentro la
    /// cartella dei risultati (`media/` o quella scelta nelle impostazioni),
    /// impedendo che un archivio SQLite manomesso o ripristinato punti a file arbitrari.
    fn is_allowed_media_item_path(&self, path: &Path) -> bool {
        let Ok(canon) = path.canonicalize() else {
            return false;
        };
        let allowed_roots = [self.media_output_dir(), self.data_dir.join("media")];
        allowed_roots
            .iter()
            .filter_map(|r| r.canonicalize().ok())
            .any(|root| canon.starts_with(&root) && canon != root)
    }

    /// Il file (o la cartella di sequenza PNG) di una voce della galleria, se c'è ancora.
    pub fn media_item_file(&self, id: i64) -> Result<PathBuf> {
        let item = self.store().media_item(id)?;
        let path = PathBuf::from(item.path);
        if !path.exists() {
            return Err(Error::msg("Il file non c'è più."));
        }
        if !self.is_allowed_media_item_path(&path) {
            return Err(Error::msg(
                "Il percorso del file non appartiene alla cartella della galleria.",
            ));
        }
        Ok(path)
    }

    /// Il contenuto intero di una voce della galleria (PNG o MP4).
    pub fn media_item_bytes(&self, id: i64) -> Result<Vec<u8>> {
        let path = self.media_item_file(id)?;
        if path.is_dir() {
            return Ok(Vec::new());
        }
        Ok(std::fs::read(path)?)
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

    /// Metadati di un video scelto dall'utente per Video → Modifica (dimensioni,
    /// fps, durata e fotogrammi, senza decodificare l'intero video quando possibile).
    pub fn media_source_video_info(&self, path: &str) -> Result<video::VideoInfo> {
        video::probe_video(Path::new(path))
    }

    /// I byte di un video MP4 scelto dall'utente, per l'anteprima nella scheda
    /// Video → Modifica (solo file MP4/MOV entro il limite; per cartelle PNG
    /// restituisce un vettore vuoto).
    pub fn media_source_video(&self, path: &str) -> Result<Vec<u8>> {
        let p = Path::new(path);
        if p.is_dir() {
            return Ok(Vec::new());
        }
        let meta =
            std::fs::metadata(p).map_err(|_| Error::msg("Il video scelto non esiste più."))?;
        if meta.len() > video::MAX_INPUT_VIDEO_BYTES {
            return Err(Error::msg(
                "Il file video è più grande di 512 MB: usa una clip più corta.",
            ));
        }
        let bytes = std::fs::read(p)?;
        // Solo file MP4/MOV riproducibili dal tag `<video>`.
        if video::mp4_dimensions(&bytes).is_none() {
            return Ok(Vec::new());
        }
        Ok(bytes)
    }

    /// La miniatura (rifatta dall'immagine se manca; per i video senza miniatura
    /// restituisce un vettore vuoto).
    pub fn media_item_thumbnail(&self, id: i64) -> Result<Vec<u8>> {
        let thumb = self.media_thumbs_dir().join(format!("{id}.png"));
        if let Ok(bytes) = std::fs::read(&thumb) {
            return Ok(bytes);
        }
        let item = self.store().media_item(id)?;
        if item.kind == "video" {
            let first = Path::new(&item.path).join("frame-0001.png");
            if let Ok(frame) = std::fs::read(first) {
                let bytes = diffusion::thumbnail(&frame, THUMB_SIDE)?;
                if std::fs::create_dir_all(self.media_thumbs_dir()).is_ok() {
                    let _ = std::fs::write(&thumb, &bytes);
                }
                return Ok(bytes);
            }
            return Ok(Vec::new());
        }
        let image = self.media_item_bytes(id)?;
        let bytes = diffusion::thumbnail(&image, THUMB_SIDE)?;
        if std::fs::create_dir_all(self.media_thumbs_dir()).is_ok() {
            let _ = std::fs::write(&thumb, &bytes);
        }
        Ok(bytes)
    }

    /// Toglie una voce dalla galleria e cancella il suo file (o cartella di
    /// sequenza PNG) e la miniatura.
    pub fn delete_media_item(&self, id: i64) -> Result<()> {
        let item = self.store().media_item(id)?;
        let path = Path::new(&item.path);
        if path.exists() && self.is_allowed_media_item_path(path) {
            if path.is_file() {
                std::fs::remove_file(path)?;
            } else if path.is_dir() && path.join("frame-0001.png").is_file() {
                std::fs::remove_dir_all(path)?;
            }
        }
        let _ = std::fs::remove_file(self.media_thumbs_dir().join(format!("{id}.png")));
        self.store().delete_media_item(id)
    }

    // ── Strumenti per i modelli (`create_image`, `edit_image`, ADR 0040) ──

    /// Il modello che gli strumenti `create_image` e `edit_image` useranno
    /// secondo le impostazioni della pagina Immagini e video. Di base è locale
    /// (GE-3); usa il cloud solo se l'utente lo ha scelto lì e la chiave c'è.
    pub(crate) fn media_tool_target(&self, edit: bool) -> Option<MediaToolTarget> {
        let settings = self.media_settings();
        if let Some(provider_id) = settings.tool_provider_id.as_deref() {
            let provider = self.provider(provider_id).ok()?;
            let service = cloud_images::detect_service(&provider)?;
            secrets::api_key(&provider.id).ok().flatten()?;
            let model = settings
                .tool_cloud_model
                .clone()
                .filter(|m| !m.trim().is_empty())
                .or_else(|| {
                    self.cloud_media_providers()
                        .into_iter()
                        .find(|p| p.id == provider.id)
                        .and_then(|p| p.models.into_iter().next().map(|m| m.id))
                })?;
            return Some(MediaToolTarget::Cloud {
                provider_id: provider.id,
                provider_name: provider.name,
                service,
                model,
            });
        }
        diffusion::find(&self.data_dir, settings.variant)?;
        let pick_ready = |preferred: Option<&str>, wanted: ModelUse| -> Option<ModelSpec> {
            preferred
                .and_then(|id| self.media_model(id))
                .filter(|m| m.can(wanted) && self.media_model_ready(m))
                .or_else(|| {
                    self.all_media_models()
                        .into_iter()
                        .find(|m| m.can(wanted) && self.media_model_ready(m))
                })
        };
        if edit {
            if let Some(model) = pick_ready(settings.edit_model.as_deref(), ModelUse::EditImage) {
                return Some(MediaToolTarget::Local {
                    model_id: model.id,
                    mode: EditMode::Instruct,
                    base_side: model.base_side,
                    size_multiple: model.size_multiple,
                });
            }
            // Senza un modello di modifica dedicato si può comunque modificare
            // con un modello di creazione (immagine di partenza + forza).
            let model = pick_ready(settings.model.as_deref(), ModelUse::CreateImage)?;
            return Some(MediaToolTarget::Local {
                model_id: model.id,
                mode: EditMode::Create,
                base_side: model.base_side,
                size_multiple: model.size_multiple,
            });
        }
        let model = pick_ready(settings.model.as_deref(), ModelUse::CreateImage)?;
        Some(MediaToolTarget::Local {
            model_id: model.id,
            mode: EditMode::Create,
            base_side: model.base_side,
            size_multiple: model.size_multiple,
        })
    }

    /// Gli strumenti `create_image` e `edit_image` da offrire in chat, negli
    /// agenti e nel companion quando almeno un modello è pronto.
    pub(crate) fn media_tool_defs(&self) -> Vec<tools::ToolDef> {
        tools::image_tool_defs(
            self.media_tool_target(false).is_some(),
            self.media_tool_target(true).is_some(),
        )
    }

    /// `true` se lo strumento scelto manda la richiesta a un servizio cloud
    /// (in quel caso chiede sempre conferma, ADR 0040).
    pub(crate) fn media_tool_is_cloud(&self, edit: bool) -> bool {
        matches!(
            self.media_tool_target(edit),
            Some(MediaToolTarget::Cloud { .. })
        )
    }

    /// Descrizione per la richiesta di conferma e per il registro delle azioni.
    pub(crate) fn media_tool_summary(&self, call: &tools::ToolCall) -> String {
        let edit = call.name == tools::EDIT_IMAGE;
        let get = |key: &str| {
            call.arguments
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?")
        };
        let prompt = tools::preview_text(get("prompt"), 120);
        match (edit, self.media_tool_target(edit)) {
            (false, Some(MediaToolTarget::Cloud { provider_name, .. })) => {
                if call
                    .arguments
                    .get("init_image")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
                {
                    format!(
                        "Creare un'immagine con {provider_name} (invia immagine e descrizione al cloud): {prompt}"
                    )
                } else {
                    format!(
                        "Creare un'immagine con {provider_name} (invia la descrizione al cloud): {prompt}"
                    )
                }
            }
            (true, Some(MediaToolTarget::Cloud { provider_name, .. })) => format!(
                "Modificare l'immagine {} con {provider_name} (invia immagine e descrizione al cloud): {prompt}",
                get("image")
            ),
            _ => tools::summary(call),
        }
    }

    /// Controlla una chiamata a `create_image` o `edit_image` prima di chiedere
    /// conferma all'utente: una chiamata non valida fallisce subito.
    pub(crate) fn precheck_media_tool(
        &self,
        conversation_id: i64,
        call: &tools::ToolCall,
        tool_settings: &tools::ToolSettings,
        folders: &[PathBuf],
    ) -> Option<tools::ToolOutput> {
        if !call.arguments.is_object() {
            return Some(tools::ToolOutput::error(
                "I parametri della chiamata non sono un oggetto JSON valido: riprova.",
            ));
        }
        let edit = call.name == tools::EDIT_IMAGE;
        if self.media_tool_target(edit).is_none() {
            return Some(tools::ToolOutput::error(format!(
                "Lo strumento \"{}\" non è disponibile: installa stable-diffusion.cpp e un \
                 modello di immagini (oppure scegli un servizio cloud) nella pagina Immagini e video.",
                call.name
            )));
        }
        let prompt = call
            .arguments
            .get("prompt")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if prompt.is_empty() {
            return Some(tools::ToolOutput::error(
                "Manca il parametro \"prompt\" (descrizione dell'immagine).",
            ));
        }
        if let Some(fmt) = call
            .arguments
            .get("format")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Err(e) = parse_image_format(fmt)
        {
            return Some(tools::ToolOutput::error(e.to_string()));
        }
        if edit {
            let image = call
                .arguments
                .get("image")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if image.is_empty() {
                return Some(tools::ToolOutput::error(
                    "Manca il parametro \"image\" (id di galleria come \"media:12\", immagine allegata o percorso in una cartella concessa).",
                ));
            }
            if let Err(e) =
                self.find_tool_image(conversation_id, image, tool_settings, folders, false)
            {
                return Some(tools::ToolOutput::error(e.to_string()));
            }
        } else if let Some(init) = call
            .arguments
            .get("init_image")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Err(e) =
                self.find_tool_image(conversation_id, init, tool_settings, folders, false)
        {
            return Some(tools::ToolOutput::error(e.to_string()));
        }
        None
    }

    /// Esegue `create_image` o `edit_image` passando dalla stessa coda della
    /// pagina Immagini e video; salva il risultato in galleria e restituisce
    /// l'id della voce perché compaia anche in chat.
    pub(crate) async fn run_media_tool(
        &self,
        conversation_id: i64,
        call: &tools::ToolCall,
        tool_settings: &tools::ToolSettings,
        folders: &[PathBuf],
        run_cancel: Arc<tokio::sync::Notify>,
    ) -> Option<tools::ToolOutput> {
        let edit = call.name == tools::EDIT_IMAGE;
        let mut temp_files = TempFiles::default();
        let built = (|| -> Result<(ImageRequest, bool)> {
            let target = self.media_tool_target(edit).ok_or_else(|| {
                Error::msg(
                    "Nessun modello di immagini pronto: configuralo nella pagina Immagini e video.",
                )
            })?;
            let args = &call.arguments;
            let get = |key: &str| {
                args.get(key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            let prompt =
                get("prompt").ok_or_else(|| Error::msg("Manca il parametro \"prompt\"."))?;
            let negative_prompt = get("negative_prompt").unwrap_or_default();
            let format = match get("format") {
                Some(spec) => Some(parse_image_format(&spec)?),
                None => None,
            };
            let strength = args
                .get("strength")
                .and_then(serde_json::Value::as_f64)
                .map(|v| (v as f32).clamp(0.1, 1.0));
            let image_path = if edit {
                let spec =
                    get("image").ok_or_else(|| Error::msg("Manca il parametro \"image\"."))?;
                let resolved =
                    self.find_tool_image(conversation_id, &spec, tool_settings, folders, true)?;
                if let Some(tmp) = resolved.temp_file {
                    temp_files.push(tmp);
                }
                Some(resolved.path.to_string_lossy().into_owned())
            } else if let Some(spec) = get("init_image") {
                let resolved =
                    self.find_tool_image(conversation_id, &spec, tool_settings, folders, true)?;
                if let Some(tmp) = resolved.temp_file {
                    temp_files.push(tmp);
                }
                Some(resolved.path.to_string_lossy().into_owned())
            } else {
                None
            };

            let request = match target {
                MediaToolTarget::Cloud {
                    provider_id,
                    service,
                    model,
                    ..
                } => {
                    let cloud_format = format.and_then(|f| f.to_cloud_format(service));
                    ImageRequest {
                        model,
                        prompt,
                        count: 1,
                        mode: if edit {
                            EditMode::Instruct
                        } else {
                            EditMode::Create
                        },
                        init_image: if edit { None } else { image_path.clone() },
                        source_image: if edit { image_path } else { None },
                        provider_id: Some(provider_id),
                        cloud_format,
                        ..Default::default()
                    }
                }
                MediaToolTarget::Local {
                    model_id,
                    mode,
                    base_side,
                    size_multiple,
                    ..
                } => {
                    let (width, height) = format
                        .map(|f| f.to_local_size(base_side, size_multiple))
                        .unwrap_or((0, 0));
                    let use_source = mode == EditMode::Instruct;
                    let has_image = image_path.is_some();
                    ImageRequest {
                        model: model_id,
                        prompt,
                        negative_prompt,
                        width,
                        height,
                        count: 1,
                        mode,
                        init_image: if use_source { None } else { image_path.clone() },
                        source_image: if use_source { image_path } else { None },
                        strength: if !use_source && has_image {
                            Some(strength.unwrap_or(0.65))
                        } else {
                            strength
                        },
                        memory: MemoryMode::Auto,
                        ..Default::default()
                    }
                }
            };
            let is_cloud = request.is_cloud();
            Ok((request, is_cloud))
        })();

        let (request, is_cloud) = match built {
            Ok(pair) => pair,
            Err(e) => return Some(tools::ToolOutput::error(e.to_string())),
        };
        let (id, cancel) = match self.enqueue_media_job(&request) {
            Ok(pair) => pair,
            Err(e) => return Some(tools::ToolOutput::error(e.to_string())),
        };
        struct ToolJobGuard {
            bridge: tokio::task::JoinHandle<()>,
            cancel: Arc<Cancel>,
            finished: bool,
        }
        impl Drop for ToolJobGuard {
            fn drop(&mut self) {
                self.bridge.abort();
                if !self.finished {
                    self.cancel.cancel();
                }
            }
        }
        let bridge = {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                run_cancel.notified().await;
                cancel.cancel();
            })
        };
        let mut guard = ToolJobGuard {
            bridge,
            cancel: cancel.clone(),
            finished: false,
        };
        let result = if is_cloud {
            self.run_cloud_image_job(id, cancel.clone()).await
        } else {
            self.run_image_job(id, cancel.clone(), true)
                .await
                .map(|_| ())
        };
        guard.finished = true;
        drop(guard);
        self.finish_media_job(id, is_cloud, &cancel, &result);
        drop(temp_files);

        if cancel.is_cancelled() {
            return None;
        }
        if let Err(e) = result {
            return Some(tools::ToolOutput::error(e.to_string()));
        }
        let media_ids = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
            .map(|j| j.info.results.clone())
            .unwrap_or_default();
        if media_ids.is_empty() {
            return Some(tools::ToolOutput::error("Nessuna immagine è stata creata."));
        }
        let first = media_ids[0];
        let summary = match self.store().media_item(first) {
            Ok(item) if edit => format!(
                "Modificata l'immagine media:{} ({}×{}, modello: {}). L'immagine è già visibile in chat e salvata in galleria.",
                item.id, item.width, item.height, item.model_name
            ),
            Ok(item) => format!(
                "Creata l'immagine media:{} ({}×{}, modello: {}). L'immagine è già visibile in chat e salvata in galleria.",
                item.id, item.width, item.height, item.model_name
            ),
            Err(_) => format!(
                "Immagine salvata in galleria (media:{first}). L'immagine è già visibile in chat."
            ),
        };
        Some(tools::ToolOutput::ok_with_media(summary, media_ids))
    }

    /// Risolve il riferimento a un'immagine per `create_image`/`edit_image`:
    /// `media:<id>` (galleria), `latest`/`ultima` (ultima immagine della chat),
    /// un percorso dentro le cartelle concesse, o un allegato della conversazione.
    fn find_tool_image(
        &self,
        conversation_id: i64,
        spec: &str,
        tool_settings: &tools::ToolSettings,
        folders: &[PathBuf],
        materialize: bool,
    ) -> Result<ResolvedToolImage> {
        let trimmed = spec.trim();
        // 1. Voce della galleria: `media:12` oppure `12`.
        let media_id = trimmed
            .strip_prefix("media:")
            .or_else(|| trimmed.strip_prefix("MEDIA:"))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .or_else(|| trimmed.parse::<i64>().ok());
        if let Some(id) = media_id {
            let item = self.store().media_item(id)?;
            if item.kind != "image" {
                return Err(Error::msg(format!(
                    "media:{id} è un video, non un'immagine."
                )));
            }
            let path = self.media_item_file(id)?;
            return Ok(ResolvedToolImage {
                path,
                temp_file: None,
            });
        }
        // 2. `latest` / `ultima`: l'ultima immagine creata o allegata in questa conversazione.
        if trimmed.eq_ignore_ascii_case("latest") || trimmed.eq_ignore_ascii_case("ultima") {
            let messages = self.store().messages(conversation_id)?;
            for msg in messages.iter().rev() {
                if let Some(&id) = msg.media_ids.last()
                    && let Ok(item) = self.store().media_item(id)
                    && item.kind == "image"
                    && let Ok(path) = self.media_item_file(id)
                {
                    return Ok(ResolvedToolImage {
                        path,
                        temp_file: None,
                    });
                }
                if let Some(att) = msg
                    .attachment_data
                    .iter()
                    .rev()
                    .find(|a| a.kind == AttachmentKind::Image)
                {
                    return self.materialize_attachment_image(att, materialize);
                }
            }
            return Err(Error::msg(
                "Non c'è nessuna immagine recente in questa conversazione.",
            ));
        }
        // 3. Percorso dentro una cartella concessa (solo se gli strumenti sui file sono attivi).
        if tool_settings.files
            && !folders.is_empty()
            && let Ok(path) = tools::files::resolve(trimmed, folders)
            && path.is_file()
        {
            let head = read_head(&path.to_string_lossy())?;
            picture::size_of(&head)?;
            return Ok(ResolvedToolImage {
                path,
                temp_file: None,
            });
        }
        // 4. Immagine allegata in questa conversazione, trovata per nome.
        let messages = self.store().messages(conversation_id)?;
        for msg in messages.iter().rev() {
            if let Some(att) =
                msg.attachment_data.iter().rev().find(|a| {
                    a.kind == AttachmentKind::Image && a.name.eq_ignore_ascii_case(trimmed)
                })
            {
                return self.materialize_attachment_image(att, materialize);
            }
        }
        // Se il percorso sembrava un file fuori dalle cartelle concesse, diamo un messaggio chiaro.
        if tool_settings.files
            && !folders.is_empty()
            && let Err(e) = tools::files::resolve(trimmed, folders)
        {
            return Err(Error::msg(e.to_string()));
        }
        Err(Error::msg(format!(
            "Immagine \"{trimmed}\" non trovata: usa un id di galleria (media:<id>), \"latest\", \
             il nome di un'immagine allegata in chat o un file dentro le cartelle concesse."
        )))
    }

    fn materialize_attachment_image(
        &self,
        attachment: &Attachment,
        materialize: bool,
    ) -> Result<ResolvedToolImage> {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(attachment.data.trim())
            .map_err(|_| Error::msg("L'immagine allegata non è leggibile."))?;
        let png_bytes = if picture::is_png(&bytes) || picture::is_jpeg(&bytes) {
            picture::size_of(&bytes)?;
            bytes
        } else {
            return Err(Error::msg(
                "L'immagine allegata deve essere in formato PNG o JPEG.",
            ));
        };
        if !materialize {
            return Ok(ResolvedToolImage {
                path: PathBuf::new(),
                temp_file: None,
            });
        }
        let ext = if picture::is_png(&png_bytes) {
            "png"
        } else {
            "jpg"
        };
        let path = self.write_temp_media_file(TOOL_TMP_PREFIX, ext, &png_bytes)?;
        Ok(ResolvedToolImage {
            path: path.clone(),
            temp_file: Some(path),
        })
    }

    fn write_temp_media_file(&self, prefix: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
        let dir = self.data_dir.join("tmp");
        std::fs::create_dir_all(&dir)?;
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let seq = self.media.next_id.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{prefix}{unique}-{seq}.{ext}"));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    // ── API locale (`POST /v1/images/generations`, `/v1/images/edits`) ────

    /// I modelli locali di immagini pronti, per `GET /api/media/models`.
    pub fn api_media_models(&self) -> Vec<ApiMediaModel> {
        self.all_media_models()
            .into_iter()
            .filter(|m| {
                self.media_model_ready(m)
                    && (m.can(ModelUse::CreateImage)
                        || m.can(ModelUse::EditImage)
                        || m.can(ModelUse::Inpaint))
            })
            .map(|m| ApiMediaModel {
                id: m.id,
                name: m.display_name,
                uses: m.uses,
                base_side: m.base_side,
            })
            .collect()
    }

    /// Classifica il campo `model` di `/v1/images/*` (ADR 0040): solo modelli
    /// locali, mai servizi cloud.
    pub fn classify_api_media_model(&self, model: Option<&str>) -> ApiMediaModelKind {
        let name = model.unwrap_or("").trim();
        if name.is_empty() || name.eq_ignore_ascii_case("auto") {
            return ApiMediaModelKind::Auto;
        }
        // Riconosce un modello locale per id (senza distinzione tra maiuscole e minuscole).
        if let Some(found) = self
            .all_media_models()
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(name))
        {
            return ApiMediaModelKind::Local(found.id);
        }
        // Un nome con `/` (`openai/...`), oppure l'id di un modello cloud noto:
        // l'API locale usa solo modelli locali.
        if name.contains('/') || self.is_known_cloud_media_model(name) {
            return ApiMediaModelKind::Cloud;
        }
        ApiMediaModelKind::Unknown
    }

    fn is_known_cloud_media_model(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("gpt-image")
            || lower.starts_with("dall-e")
            || lower.starts_with("imagen-")
            || lower.starts_with("gemini-")
            || lower.starts_with("sora-")
            || lower.starts_with("veo-")
        {
            return true;
        }
        self.cloud_media_providers().iter().any(|p| {
            p.id.eq_ignore_ascii_case(name)
                || p.models.iter().any(|m| m.id.eq_ignore_ascii_case(name))
                || p.video_models
                    .iter()
                    .any(|m| m.id.eq_ignore_ascii_case(name))
        })
    }

    /// `POST /v1/images/generations`: crea una o più immagini solo con un
    /// modello locale, passando dalla coda condivisa e senza salvarle in galleria.
    #[allow(clippy::too_many_arguments)]
    pub async fn api_generate_images(
        self: &Arc<Self>,
        model: Option<&str>,
        prompt: &str,
        count: u32,
        size: Option<(u32, u32)>,
        seed: Option<i64>,
        negative_prompt: Option<&str>,
    ) -> Result<Vec<Vec<u8>>> {
        let model_id = match self.classify_api_media_model(model) {
            ApiMediaModelKind::Auto => String::new(),
            ApiMediaModelKind::Local(id) => id,
            ApiMediaModelKind::Cloud => {
                return Err(Error::msg(
                    "Dall'API locale si usano solo i modelli locali: i servizi cloud non sono disponibili via API.",
                ));
            }
            ApiMediaModelKind::Unknown => {
                return Err(Error::msg(format!(
                    "Modello di immagini sconosciuto: \"{}\". Usa \"auto\" oppure un id da GET /api/media/models.",
                    model.unwrap_or("")
                )));
            }
        };
        let settings = self.media_settings();
        if diffusion::find(&self.data_dir, settings.variant).is_none() {
            return Err(Error::msg(
                "stable-diffusion.cpp non è installato: installalo dalla pagina Immagini e video.",
            ));
        }
        let (width, height) = size.unwrap_or((0, 0));
        let request = ImageRequest {
            model: model_id,
            prompt: prompt.to_string(),
            negative_prompt: negative_prompt.unwrap_or("").to_string(),
            width,
            height,
            count,
            seed,
            mode: EditMode::Create,
            memory: MemoryMode::Auto,
            ..Default::default()
        };
        self.run_api_local_image_job(request, TempFiles::default())
            .await
    }

    /// `POST /v1/images/edits`: modifica un'immagine (a parole, con maschera
    /// OpenAI trasparente, oppure come immagine di partenza) solo con un
    /// modello locale, passando dalla coda condivisa e senza salvarla in galleria.
    #[allow(clippy::too_many_arguments)]
    pub async fn api_edit_images(
        self: &Arc<Self>,
        model: Option<&str>,
        prompt: &str,
        image_bytes: Vec<u8>,
        mask_bytes: Option<Vec<u8>>,
        count: u32,
        size: Option<(u32, u32)>,
    ) -> Result<Vec<Vec<u8>>> {
        let model_id = match self.classify_api_media_model(model) {
            ApiMediaModelKind::Auto => String::new(),
            ApiMediaModelKind::Local(id) => id,
            ApiMediaModelKind::Cloud => {
                return Err(Error::msg(
                    "Dall'API locale si usano solo i modelli locali: i servizi cloud non sono disponibili via API.",
                ));
            }
            ApiMediaModelKind::Unknown => {
                return Err(Error::msg(format!(
                    "Modello di immagini sconosciuto: \"{}\". Usa \"auto\" oppure un id da GET /api/media/models.",
                    model.unwrap_or("")
                )));
            }
        };
        let settings = self.media_settings();
        if diffusion::find(&self.data_dir, settings.variant).is_none() {
            return Err(Error::msg(
                "stable-diffusion.cpp non è installato: installalo dalla pagina Immagini e video.",
            ));
        }
        let (img_w, img_h) = picture::size_of(&image_bytes)?;
        let ext = if picture::is_png(&image_bytes) {
            "png"
        } else {
            "jpg"
        };
        let mut temp_files = TempFiles::default();
        let image_path = self.write_temp_media_file(API_TMP_PREFIX, ext, &image_bytes)?;
        temp_files.push(image_path.clone());
        let image_str = image_path.to_string_lossy().into_owned();

        let (mode, mask_png) = if let Some(raw_mask) = mask_bytes {
            let (mask, mw, mh) = picture::mask_from_openai_png(&raw_mask)?;
            if (mw, mh) != (img_w, img_h) {
                return Err(Error::msg(
                    "La maschera deve avere la stessa misura dell'immagine.",
                ));
            }
            use base64::Engine;
            let encoded = picture::encode_mask(&mask, mw, mh)?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(encoded);
            (EditMode::Inpaint, Some(b64))
        } else {
            let use_instruct = if !model_id.is_empty() {
                self.media_model(&model_id)
                    .is_some_and(|m| m.can(ModelUse::EditImage))
            } else {
                settings
                    .edit_model
                    .as_deref()
                    .and_then(|id| self.media_model(id))
                    .is_some_and(|m| m.can(ModelUse::EditImage) && self.media_model_ready(&m))
                    || self
                        .all_media_models()
                        .iter()
                        .any(|m| m.can(ModelUse::EditImage) && self.media_model_ready(m))
            };
            if use_instruct {
                (EditMode::Instruct, None)
            } else {
                (EditMode::Create, None)
            }
        };

        let (width, height) = size.unwrap_or((0, 0));
        let request = match mode {
            EditMode::Inpaint => ImageRequest {
                model: model_id,
                prompt: prompt.to_string(),
                count,
                mode: EditMode::Inpaint,
                source_image: Some(image_str),
                mask_png,
                memory: MemoryMode::Auto,
                ..Default::default()
            },
            EditMode::Instruct => ImageRequest {
                model: model_id,
                prompt: prompt.to_string(),
                width,
                height,
                count,
                mode: EditMode::Instruct,
                source_image: Some(image_str),
                memory: MemoryMode::Auto,
                ..Default::default()
            },
            _ => ImageRequest {
                model: model_id,
                prompt: prompt.to_string(),
                width,
                height,
                count,
                mode: EditMode::Create,
                init_image: Some(image_str),
                strength: Some(0.65),
                memory: MemoryMode::Auto,
                ..Default::default()
            },
        };
        self.run_api_local_image_job(request, temp_files).await
    }

    async fn run_api_local_image_job(
        self: &Arc<Self>,
        request: ImageRequest,
        mut temp_files: TempFiles,
    ) -> Result<Vec<Vec<u8>>> {
        let (id, cancel) = self.enqueue_media_job(&request)?;
        // Se `checked_image_request` ha salvato una maschera temporanea per
        // questa richiesta dell'API, la cancelliamo appena il lavoro finisce.
        let mask_to_clean = self
            .media
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
            .and_then(|j| j.info.request.mask_file.clone())
            .map(PathBuf::from);
        if let Some(mask_path) = mask_to_clean {
            temp_files.push(mask_path);
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let core = self.clone();
        tokio::spawn(async move {
            let _temp_files = temp_files;
            let result = core.run_image_job(id, cancel.clone(), false).await;
            let status = result
                .as_ref()
                .map(|_| ())
                .map_err(|e| Error::msg(e.to_string()));
            core.finish_media_job(id, false, &cancel, &status);
            core.dismiss_media_job(id);
            let outcome = match result {
                Ok(_) if cancel.is_cancelled() => Err(Error::msg("Lavoro interrotto.")),
                other => other,
            };
            let _ = tx.send(outcome);
        });
        MediaWaitGuard::new(self, id).wait(rx).await
    }
}

/// Dove lavorano gli strumenti `create_image` / `edit_image`.
pub(crate) enum MediaToolTarget {
    Local {
        model_id: String,
        mode: EditMode,
        base_side: u32,
        size_multiple: u32,
    },
    Cloud {
        provider_id: String,
        provider_name: String,
        service: CloudMediaService,
        model: String,
    },
}

/// Classificazione del campo `model` di `POST /v1/images/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiMediaModelKind {
    Auto,
    Local(String),
    Cloud,
    Unknown,
}

struct ResolvedToolImage {
    path: PathBuf,
    temp_file: Option<PathBuf>,
}

/// Cancella i file temporanei all'uscita (anche in caso di errore o interruzione).
#[derive(Default)]
struct TempFiles(Vec<PathBuf>);

impl TempFiles {
    fn push(&mut self, path: PathBuf) {
        self.0.push(path);
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Aspetta un lavoro dell'API; se il client chiude, lo interrompe nella coda.
struct MediaWaitGuard<'a> {
    core: &'a Core,
    id: u64,
    done: bool,
}

impl<'a> MediaWaitGuard<'a> {
    fn new(core: &'a Core, id: u64) -> Self {
        Self {
            core,
            id,
            done: false,
        }
    }

    async fn wait(
        mut self,
        rx: tokio::sync::oneshot::Receiver<Result<Vec<Vec<u8>>>>,
    ) -> Result<Vec<Vec<u8>>> {
        let result = rx
            .await
            .unwrap_or_else(|_| Err(Error::msg("Il lavoro di generazione si è fermato.")));
        self.done = true;
        result
    }
}

impl Drop for MediaWaitGuard<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.core.cancel_media_job(self.id);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageFormat {
    Auto,
    Square,
    Portrait,
    Landscape,
    Ratio(u32, u32),
    Exact(u32, u32),
}

impl ImageFormat {
    fn to_local_size(self, base_side: u32, multiple: u32) -> (u32, u32) {
        let area = f64::from(base_side) * f64::from(base_side);
        match self {
            Self::Auto => (0, 0),
            Self::Square => (
                diffusion::align(base_side, multiple).clamp(64, 4096),
                diffusion::align(base_side, multiple).clamp(64, 4096),
            ),
            Self::Portrait => picture::working_size(3, 4, area, multiple),
            Self::Landscape => picture::working_size(4, 3, area, multiple),
            Self::Ratio(rw, rh) => picture::working_size(rw, rh, area, multiple),
            Self::Exact(w, h) => (
                diffusion::align(w, multiple).clamp(64, 4096),
                diffusion::align(h, multiple).clamp(64, 4096),
            ),
        }
    }

    fn to_cloud_format(self, service: CloudMediaService) -> Option<String> {
        match (service, self) {
            (_, Self::Auto) => None,
            (CloudMediaService::OpenAi, Self::Square) => Some("1024x1024".into()),
            (CloudMediaService::OpenAi, Self::Portrait) => Some("1024x1536".into()),
            (CloudMediaService::OpenAi, Self::Landscape) => Some("1536x1024".into()),
            (CloudMediaService::OpenAi, Self::Ratio(rw, rh)) => Some(if rw > rh {
                "1536x1024".into()
            } else if rh > rw {
                "1024x1536".into()
            } else {
                "1024x1024".into()
            }),
            (CloudMediaService::OpenAi, Self::Exact(w, h)) => Some(format!("{w}x{h}")),
            (CloudMediaService::Google, Self::Square) => Some("1:1".into()),
            (CloudMediaService::Google, Self::Portrait) => Some("3:4".into()),
            (CloudMediaService::Google, Self::Landscape) => Some("4:3".into()),
            (CloudMediaService::Google, Self::Ratio(rw, rh)) => Some(format!("{rw}:{rh}")),
            (CloudMediaService::Google, Self::Exact(w, h)) => Some(if w > h {
                if w * 10 >= h * 16 {
                    "16:9".into()
                } else {
                    "4:3".into()
                }
            } else if h > w {
                if h * 10 >= w * 16 {
                    "9:16".into()
                } else {
                    "3:4".into()
                }
            } else {
                "1:1".into()
            }),
        }
    }
}

fn parse_image_format(spec: &str) -> Result<ImageFormat> {
    let s = spec.trim().to_ascii_lowercase();
    match s.as_str() {
        "" | "auto" => return Ok(ImageFormat::Auto),
        "square" | "quadrato" => return Ok(ImageFormat::Square),
        "portrait" | "verticale" => return Ok(ImageFormat::Portrait),
        "landscape" | "orizzontale" => return Ok(ImageFormat::Landscape),
        _ => {}
    }
    if let Some((a, b)) = s.split_once(':')
        && let (Ok(rw), Ok(rh)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>())
        && rw > 0
        && rh > 0
        && rw <= 64
        && rh <= 64
    {
        return Ok(ImageFormat::Ratio(rw, rh));
    }
    if let Some((w, h)) = parse_dimensions(&s) {
        return Ok(ImageFormat::Exact(w, h));
    }
    Err(Error::msg(format!(
        "Formato \"{spec}\" non valido: usa \"square\", \"portrait\", \"landscape\", una proporzione (es. \"16:9\") oppure \"LxA\" tra 64 e 4096."
    )))
}

/// Legge `"1024x768"` o `"auto"` per l'API locale (`/v1/images/*`).
pub fn parse_api_size(size: &str) -> Result<Option<(u32, u32)>> {
    let s = size.trim().to_ascii_lowercase();
    if s.is_empty() || s == "auto" {
        return Ok(None);
    }
    parse_dimensions(&s)
        .map(Some)
        .ok_or_else(|| {
            Error::msg(format!(
                "size \"{size}\" non valido: usa \"LxA\" tra 64 e 4096 (per esempio \"1024x1024\") oppure \"auto\"."
            ))
        })
}

fn parse_dimensions(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('x').or_else(|| s.split_once('×'))?;
    let w = a.trim().parse::<u32>().ok()?;
    let h = b.trim().parse::<u32>().ok()?;
    if (64..=4096).contains(&w) && (64..=4096).contains(&h) {
        Some((w, h))
    } else {
        None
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
        .or_else(|| slots.clone().find(|(slot, _)| *slot == "model"))
        .or_else(|| slots.find(|(slot, _)| *slot == "upscale_model"))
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
        video: None,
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
                } else if let Some(custom) = user.extra_files.get(&entry.slot)
                    && let Some((_, comp)) = base.slots.iter().find(|(s, _)| *s == entry.slot)
                {
                    entry.file_id = format!("{}/{}", comp.category, custom.file);
                    entry.size = custom.size;
                }
            }
            spec.id = user.id.clone();
            spec.display_name = user.name.clone();
            Some(spec)
        }
    }
}

/// Toglie il modello dalle scelte per uso, se c'era.
fn forget_model_choice(settings: &mut MediaSettings, id: &str) {
    for slot in [
        &mut settings.model,
        &mut settings.edit_model,
        &mut settings.inpaint_model,
        &mut settings.upscale_model,
        &mut settings.video_model,
        &mut settings.video_edit_model,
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
        EditMode::Upscale
        | EditMode::CreateVideo
        | EditMode::UpscaleVideo
        | EditMode::EditVideo
        | EditMode::ExtendVideo => {}
    }
    Ok(inputs)
}

/// Dati pronti per una chiamata cloud con immagine sorgente o maschera.
struct CloudInputs {
    image_png: Option<Vec<u8>>,
    mask_rgba_png: Option<Vec<u8>>,
    paste: Option<Paste>,
}

fn prepare_cloud_inputs(request: &ImageRequest) -> Result<CloudInputs> {
    let read_png = |path: &str| -> Result<Vec<u8>> {
        let bytes = std::fs::read(path)?;
        if picture::is_png(&bytes) {
            return Ok(bytes);
        }
        if picture::is_jpeg(&bytes) {
            let decoded = picture::decode(&bytes)?;
            return picture::encode_png(&decoded);
        }
        Err(Error::msg("L'immagine deve essere un PNG o un JPEG."))
    };
    let mut out = CloudInputs {
        image_png: None,
        mask_rgba_png: None,
        paste: None,
    };
    match request.mode {
        EditMode::Create => {
            if let Some(path) = &request.init_image {
                out.image_png = Some(read_png(path).map_err(|e| {
                    if e.to_string().starts_with("L'immagine deve") {
                        Error::msg("L'immagine di partenza deve essere un PNG o un JPEG.")
                    } else {
                        e
                    }
                })?);
            }
        }
        EditMode::Instruct => {
            let source = request.source_image.as_deref().unwrap_or_default();
            out.image_png = Some(read_png(source)?);
        }
        EditMode::Inpaint => {
            let source = request.source_image.as_deref().unwrap_or_default();
            let original = picture::decode(&std::fs::read(source)?)?;
            let mask_path = request.mask_file.as_deref().unwrap_or_default();
            let (mask, mw, mh) = picture::mask_from_png(&std::fs::read(mask_path)?)?;
            if (mw, mh) != (original.width, original.height) {
                return Err(Error::msg(
                    "La maschera non ha la misura dell'immagine: dipingila di nuovo.",
                ));
            }
            let (model_mask, soft) = zone_masks(&mask, original.width, original.height);
            out.image_png = Some(picture::encode_png(&original)?);
            out.mask_rgba_png = Some(picture::encode_alpha_mask(
                &model_mask,
                original.width,
                original.height,
            )?);
            out.paste = Some(Paste {
                original,
                mask: soft,
            });
        }
        EditMode::Outpaint => {
            let source = request.source_image.as_deref().unwrap_or_default();
            let original = picture::decode(&std::fs::read(source)?)?;
            let e = request.expand;
            let (padded, mask) = picture::pad(&original, e.left, e.top, e.right, e.bottom);
            let (model_mask, soft) = zone_masks(&mask, padded.width, padded.height);
            out.image_png = Some(picture::encode_png(&padded)?);
            out.mask_rgba_png = Some(picture::encode_alpha_mask(
                &model_mask,
                padded.width,
                padded.height,
            )?);
            out.paste = Some(Paste {
                original: padded,
                mask: soft,
            });
        }
        EditMode::Upscale
        | EditMode::CreateVideo
        | EditMode::UpscaleVideo
        | EditMode::EditVideo
        | EditMode::ExtendVideo => {}
    }
    Ok(out)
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

/// Un nome libero per un video: `<base>.mp4`, poi `<base>-2.mp4`…
fn unique_video_path(dir: &Path, base: &str) -> PathBuf {
    let mut path = dir.join(format!("{base}.mp4"));
    let mut n = 2;
    while path.exists() || path.with_extension("mp4.part").exists() {
        path = dir.join(format!("{base}-{n}.mp4"));
        n += 1;
    }
    path
}

/// Una cartella libera per la sequenza PNG di riserva: `<base>`, poi `<base>-2`…
fn unique_dir_path(dir: &Path, base: &str) -> PathBuf {
    let mut path = dir.join(base);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base}-{n}"));
        n += 1;
    }
    path
}

/// Un file `.part` lasciato dall'app: `AAAAMMGG-HHMMSS-<seme>[-n].(png|mp4).part`,
/// `…-x<scala>[-n].png.part` per le immagini ingrandite, oppure
/// `…-cloud[-n].(png|mp4).part` per i file creati nel cloud.
fn is_media_part(name: &str) -> bool {
    let Some(stem) = name
        .strip_suffix(".png.part")
        .or_else(|| name.strip_suffix(".mp4.part"))
    else {
        return false;
    };
    let bytes = stem.as_bytes();
    let rest = stem.get(16..).unwrap_or_default();
    if !(bytes.len() > 16
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'-'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'-')
    {
        return false;
    }
    if let Some(after_cloud) = rest.strip_prefix("cloud") {
        return after_cloud.is_empty()
            || after_cloud
                .strip_prefix('-')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    }
    let rest = rest.strip_prefix('x').unwrap_or(rest);
    rest.starts_with(|c: char| c.is_ascii_digit())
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
        assert!(is_media_part("20261203-191500-cloud.png.part"));
        assert!(is_media_part("20261203-191500-cloud-2.png.part"));
        assert!(!is_media_part("20261203-191500-cloud-.png.part"));
        assert!(is_media_part("20261213-191500-42.mp4.part"));
        assert!(is_media_part("20261213-191500-cloud.mp4.part"));
        assert!(!is_media_part("clip.mp4.part"));
    }

    #[tokio::test]
    async fn cloud_stato_e_controlli_richieste() {
        let dir = std::env::temp_dir().join(format!("media-cloud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Arc::new(Core::new(&dir).unwrap());
        let providers = vec![
            Provider {
                id: "openai-test".into(),
                name: "OpenAI".into(),
                kind: providers::ProviderKind::OpenaiCompatible,
                base_url: "https://api.openai.com/v1".into(),
                models: Vec::new(),
            },
            Provider {
                id: "google-test".into(),
                name: "Google AI Studio".into(),
                kind: providers::ProviderKind::OpenaiCompatible,
                base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
                models: vec![providers::CloudModel {
                    id: "models/gemini-2.5-flash-image".into(),
                    name: "Gemini 2.5 Flash Image".into(),
                    context_length: None,
                    max_output_tokens: None,
                    input_price: None,
                    output_price: None,
                }],
            },
            Provider {
                id: "other-test".into(),
                name: "Altro".into(),
                kind: providers::ProviderKind::OpenaiCompatible,
                base_url: "https://openrouter.ai/api/v1".into(),
                models: Vec::new(),
            },
        ];
        core.store_providers(&providers).unwrap();
        {
            let mut keys = secrets::TEST_KEYS.lock().unwrap();
            keys.push(("openai-test".into(), "sk-test".into()));
            keys.push(("google-test".into(), "AIza-test".into()));
        }

        let status = core.media_status().await;
        // Solo OpenAI e Google compaiono tra i provider cloud per le immagini.
        assert_eq!(status.cloud_providers.len(), 2);
        assert_eq!(status.cloud_providers[0].service, CloudMediaService::Google);
        assert!(status.cloud_providers[0].has_key);
        assert_eq!(status.cloud_providers[1].service, CloudMediaService::OpenAi);

        // Creazione cloud valida.
        let req = core
            .checked_image_request(&ImageRequest {
                provider_id: Some("openai-test".into()),
                model: "gpt-image-2.5-flare".into(),
                prompt: "un bosco d'autunno".into(),
                count: 20,
                cloud_format: Some("1024x1024".into()),
                cloud_quality: Some("medium".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(req.count, cloud_images::MAX_CLOUD_IMAGES);
        assert!(req.seed.is_none());

        // Upscale non ammesso nel cloud.
        let err = core
            .checked_image_request(&ImageRequest {
                provider_id: Some("openai-test".into()),
                mode: EditMode::Upscale,
                ..Default::default()
            })
            .unwrap_err()
            .to_string();
        assert!(err.contains("locale"), "{err}");

        // Inpaint non ammesso con Google Gemini.
        let err = core
            .checked_image_request(&ImageRequest {
                provider_id: Some("google-test".into()),
                mode: EditMode::Inpaint,
                prompt: "un fiore".into(),
                ..Default::default()
            })
            .unwrap_err()
            .to_string();
        assert!(err.contains("Google Gemini"), "{err}");

        {
            let mut keys = secrets::TEST_KEYS.lock().unwrap();
            keys.retain(|(id, _)| id != "openai-test" && id != "google-test");
        }
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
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
                video: m.video,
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
            info("wan22-ti2v-5b-q4_k_m", Fit::Gpu),
            info("wan22-t2v-a14b-q4_k_m", Fit::Offload),
        ];
        assert_eq!(recommended_model(&models), Some("z-image-turbo-q8_0"));
        assert_eq!(
            recommended_for(&models, ModelUse::CreateVideo),
            Some("wan22-ti2v-5b-q4_k_m")
        );
        let big_gpu = vec![
            info("wan22-ti2v-5b-q8_0", Fit::Gpu),
            info("wan22-t2v-a14b-q4_k_m", Fit::Gpu),
        ];
        assert_eq!(
            recommended_for(&big_gpu, ModelUse::CreateVideo),
            Some("wan22-t2v-a14b-q4_k_m")
        );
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

    #[tokio::test]
    async fn salvataggio_e_eliminazione_video_in_galleria() {
        let dir = std::env::temp_dir().join(format!("media-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Arc::new(Core::new(&dir).unwrap());
        let model = diffusion::catalog_model("wan22-ti2v-5b-q4_k_m")
            .unwrap()
            .spec();
        let req = ImageRequest {
            model: model.id.clone(),
            prompt: "onde al tramonto".into(),
            width: 128,
            height: 96,
            count: 1,
            mode: EditMode::CreateVideo,
            fps: Some(24),
            video_frames: Some(5),
            duration_secs: Some(1),
            ..Default::default()
        };
        // Costruisce un finto AVI con 2 fotogrammi PNG (come `sd-server`).
        let mk_png = |r, g, b| {
            picture::encode_png(&Rgba {
                width: 128,
                height: 96,
                pixels: [r, g, b, 255].repeat(128 * 96),
            })
            .unwrap()
        };
        let f1 = mk_png(220, 40, 40);
        let f2 = mk_png(40, 80, 220);
        let mut movi = b"movi".to_vec();
        for f in [&f1, &f2] {
            movi.extend_from_slice(b"00dc");
            movi.extend_from_slice(&(f.len() as u32).to_le_bytes());
            movi.extend_from_slice(f);
            if f.len() & 1 == 1 {
                movi.push(0);
            }
        }
        let mut avi_body = b"AVI LIST".to_vec();
        avi_body.extend_from_slice(&(movi.len() as u32).to_le_bytes());
        avi_body.extend_from_slice(&movi);
        let mut avi = b"RIFF".to_vec();
        avi.extend_from_slice(&(avi_body.len() as u32).to_le_bytes());
        avi.extend_from_slice(&avi_body);

        // Registra il lavoro finto per ricevere il risultato.
        core.media.jobs.lock().unwrap().push(MediaJob {
            info: MediaJobInfo {
                id: 99,
                phase: JobPhase::Running,
                request: req.clone(),
                model_name: model.display_name.clone(),
                origin: "local".into(),
                stage: "encoding".into(),
                image: 0,
                step: 0,
                steps: 0,
                elapsed_secs: 0.0,
                estimate_secs: None,
                error: None,
                memory_choice: None,
                results: Vec::new(),
                preview_rev: 0,
                offload: false,
                freed_gpu: false,
                notice: None,
                progress_percent: None,
            },
            cancel: Arc::new(Cancel::default()),
            preview: None,
            started: None,
        });

        core.save_local_video(99, &model, &req, 42, 20, 5.0, 24, avi)
            .await
            .unwrap();
        let items = core.media_items().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "video");
        assert_eq!((items[0].width, items[0].height), (128, 96));
        assert!(items[0].exists);
        let thumb = core.media_item_thumbnail(items[0].id).unwrap();
        assert!(picture::is_png(&thumb));
        core.delete_media_item(items[0].id).unwrap();
        assert!(core.media_items().unwrap().is_empty());
        assert!(!Path::new(&items[0].path).exists());
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn modifica_video_controlli_locali_e_cloud() {
        let (core, dir) = core_with_models(
            "video-edit-checks",
            &[
                "realesrgan-x4plus",
                "wan21-vace-1.3b-q4_k_m",
                "wan22-ti2v-5b-q4_k_m",
            ],
        );
        // Crea una sequenza di PNG (valida come video sorgente su tutte le piattaforme).
        let seq_dir = dir.join("clip-src");
        let frames = vec![
            Rgba {
                width: 320,
                height: 180,
                pixels: [200, 40, 40, 255].repeat(320 * 180),
            };
            17
        ];
        video::save_png_sequence(&seq_dir, &frames).unwrap();
        let src = seq_dir.to_string_lossy().into_owned();

        // Probe metadati video sorgente.
        let info = core.media_source_video_info(&src).unwrap();
        assert_eq!((info.width, info.height, info.frame_count), (320, 180, 17));

        // 1. Ingrandisci video ×2 con Real-ESRGAN.
        let up = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::UpscaleVideo,
                source_video: Some(src.clone()),
                scale: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(up.model, "realesrgan-x4plus");
        assert_eq!((up.width, up.height, up.scale), (640, 360, 2));
        assert_eq!(up.video_frames, Some(17));

        // 2. Cambia stile con Wan 2.1 VACE: richiede prompt e imposta vace_strength.
        assert!(
            core.checked_image_request(&ImageRequest {
                mode: EditMode::EditVideo,
                source_video: Some(src.clone()),
                ..Default::default()
            })
            .is_err()
        );
        let styled = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::EditVideo,
                source_video: Some(src.clone()),
                prompt: "in stile acquerello".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(styled.model, "wan21-vace-1.3b-q4_k_m");
        assert_eq!(styled.video_frames, Some(17));
        assert_eq!(styled.strength, Some(0.85));

        // 3. Continua video con Wan 2.2 TI2V 5B (o VACE): allinea i fotogrammi a 4n+1.
        let ext = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::ExtendVideo,
                source_video: Some(src.clone()),
                prompt: "la telecamera avanza lentamente".into(),
                duration_secs: Some(3),
                ..Default::default()
            })
            .unwrap();
        assert!(ext.model == "wan22-ti2v-5b-q4_k_m" || ext.model == "wan21-vace-1.3b-q4_k_m");
        let ext_frames = ext.video_frames.unwrap();
        assert!(ext_frames >= 5 && (ext_frames - 1).is_multiple_of(4));

        // 4. Consigliato per EditVideo presente nello stato.
        let status = core.media_status().await;
        assert!(status.recommended_by_use.contains_key("editVideo"));

        // 5. Nel cloud l'ingrandimento video è rifiutato con messaggio chiaro.
        let openai = Provider {
            id: "openai-vedit".into(),
            name: "OpenAI".into(),
            kind: providers::ProviderKind::OpenaiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            models: Vec::new(),
        };
        core.store_providers(&[openai]).unwrap();
        {
            let mut keys = secrets::TEST_KEYS.lock().unwrap();
            keys.push(("openai-vedit".into(), "sk-test".into()));
        }
        let err = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::UpscaleVideo,
                provider_id: Some("openai-vedit".into()),
                source_video: Some(src.clone()),
                scale: 2,
                ..Default::default()
            })
            .unwrap_err();
        assert!(err.to_string().contains("solo in locale"));

        // 6. Modifica stile e Continua nel cloud passano i controlli.
        let cloud_edit = core
            .checked_image_request(&ImageRequest {
                mode: EditMode::EditVideo,
                provider_id: Some("openai-vedit".into()),
                source_video: Some(src.clone()),
                prompt: "notturno con neon".into(),
                cloud_video_id: Some("vid_abc".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(cloud_edit.cloud_video_id.as_deref(), Some("vid_abc"));
        assert_eq!(cloud_edit.model, "sora-2");

        secrets::TEST_KEYS
            .lock()
            .unwrap()
            .retain(|(id, _)| id != "openai-vedit");
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn strumenti_immagini_target_controlli_e_api_locale() {
        let (core, dir) = core_with_models("phase6-tools", &["z-image-turbo-q4_k"]);
        let conv = core.create_conversation().unwrap();
        let granted = dir.join("concessa");
        std::fs::create_dir_all(&granted).unwrap();
        let outside = dir.join("fuori.png");
        let inside_img = png_file(&granted, "foto.png", 64, 64);
        let _ = std::fs::copy(&inside_img, &outside).unwrap();

        // Senza stable-diffusion.cpp installato né cloud scelto, gli strumenti non si offrono.
        assert!(core.media_tool_defs().is_empty());

        // Con un eseguibile finto di sd-server, gli strumenti locali sono offerti.
        let exe_dir = dir.join("bin/stable-diffusion.cpp/b1-vulkan");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe_name = if cfg!(windows) {
            "sd-server.exe"
        } else {
            "sd-server"
        };
        std::fs::write(exe_dir.join(exe_name), b"").unwrap();
        let defs = core.media_tool_defs();
        assert_eq!(defs.len(), 2);
        assert!(!core.media_tool_is_cloud(false));
        assert!(!core.media_tool_is_cloud(true));

        // API locale: elenca il modello pronto e rifiuta i nomi cloud.
        let api_models = core.api_media_models();
        assert_eq!(api_models.len(), 1);
        assert_eq!(api_models[0].id, "z-image-turbo-q4_k");
        assert_eq!(core.classify_api_media_model(None), ApiMediaModelKind::Auto);
        assert_eq!(
            core.classify_api_media_model(Some("auto")),
            ApiMediaModelKind::Auto
        );
        assert_eq!(
            core.classify_api_media_model(Some("z-image-turbo-q4_k")),
            ApiMediaModelKind::Local("z-image-turbo-q4_k".into())
        );
        assert_eq!(
            core.classify_api_media_model(Some("openai/gpt-image-1")),
            ApiMediaModelKind::Cloud
        );
        assert_eq!(
            core.classify_api_media_model(Some("dall-e-3")),
            ApiMediaModelKind::Cloud
        );
        assert_eq!(
            core.classify_api_media_model(Some("inesistente")),
            ApiMediaModelKind::Unknown
        );

        // Formati e dimensioni API.
        assert_eq!(parse_api_size("auto").unwrap(), None);
        assert_eq!(parse_api_size("1024x768").unwrap(), Some((1024, 768)));
        assert!(parse_api_size("32x32").is_err());
        assert_eq!(
            parse_image_format("portrait")
                .unwrap()
                .to_cloud_format(CloudMediaService::OpenAi),
            Some("1024x1536".into())
        );
        assert_eq!(
            parse_image_format("landscape")
                .unwrap()
                .to_cloud_format(CloudMediaService::Google),
            Some("4:3".into())
        );

        // Precheck: prompt mancante, formato invalido, percorso fuori dalle cartelle concesse.
        let settings = ToolSettings::default();
        let folders = vec![granted.clone()];
        let empty_prompt = ToolCall {
            id: "1".into(),
            name: tools::CREATE_IMAGE.into(),
            arguments: serde_json::json!({ "prompt": "   " }),
        };
        assert!(
            core.precheck_media_tool(conv.id, &empty_prompt, &settings, &folders)
                .is_some()
        );
        let bad_fmt = ToolCall {
            id: "2".into(),
            name: tools::CREATE_IMAGE.into(),
            arguments: serde_json::json!({ "prompt": "un pino", "format": "enorme" }),
        };
        assert!(
            core.precheck_media_tool(conv.id, &bad_fmt, &settings, &folders)
                .is_some()
        );
        let outside_call = ToolCall {
            id: "3".into(),
            name: tools::EDIT_IMAGE.into(),
            arguments: serde_json::json!({ "image": "../fuori.png", "prompt": "notte" }),
        };
        assert!(
            core.precheck_media_tool(conv.id, &outside_call, &settings, &folders)
                .is_some()
        );
        // File dentro la cartella concessa passa il precheck.
        let inside_call = ToolCall {
            id: "4".into(),
            name: tools::EDIT_IMAGE.into(),
            arguments: serde_json::json!({ "image": "foto.png", "prompt": "notte" }),
        };
        assert!(
            core.precheck_media_tool(conv.id, &inside_call, &settings, &folders)
                .is_none()
        );
        // Anche una voce della galleria (`media:<id>`) e `latest` passano il precheck.
        let gal_id = core
            .store()
            .add_media_item(&NewMediaItem {
                kind: "image",
                path: &inside_img,
                prompt: "pino",
                negative_prompt: "",
                model_id: "z-image-turbo-q4_k",
                model_name: "Z-Image Turbo Q4_K",
                origin: "local",
                seed: Some(1),
                width: 64,
                height: 64,
                request: &serde_json::json!({}),
            })
            .unwrap();
        let gallery_call = ToolCall {
            id: "5".into(),
            name: tools::EDIT_IMAGE.into(),
            arguments: serde_json::json!({ "image": format!("media:{gal_id}"), "prompt": "pioggia" }),
        };
        assert!(
            core.precheck_media_tool(conv.id, &gallery_call, &settings, &[])
                .is_none()
        );

        // Con un provider cloud scelto nelle impostazioni, gli strumenti diventano cloud
        // e la richiesta di conferma lo segnala chiaramente.
        let openai = Provider {
            id: "openai-tool-test".into(),
            name: "OpenAI".into(),
            kind: providers::ProviderKind::OpenaiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            models: Vec::new(),
        };
        core.store_providers(&[openai]).unwrap();
        {
            let mut keys = secrets::TEST_KEYS.lock().unwrap();
            keys.push(("openai-tool-test".into(), "sk-test".into()));
        }
        let mut ms = core.media_settings();
        ms.tool_provider_id = Some("openai-tool-test".into());
        ms.tool_cloud_model = Some("gpt-image-1".into());
        core.set_media_settings(&ms).unwrap();
        assert!(core.media_tool_is_cloud(false));
        assert!(core.media_tool_is_cloud(true));
        let create_call = ToolCall {
            id: "6".into(),
            name: tools::CREATE_IMAGE.into(),
            arguments: serde_json::json!({ "prompt": "un pino alpino" }),
        };
        let summary = core.media_tool_summary(&create_call);
        assert!(summary.contains("OpenAI") && summary.contains("al cloud"));

        secrets::TEST_KEYS
            .lock()
            .unwrap()
            .retain(|(id, _)| id != "openai-tool-test");
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn strumento_create_image_cloud_chiede_sempre_conferma_e_salva_in_chat_e_galleria() {
        use base64::Engine;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        // Server HTTP finto che risponde sia alle immagini OpenAI sia a /chat/completions.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let png = picture::encode_png(&Rgba {
            width: 8,
            height: 8,
            pixels: vec![120; 8 * 8 * 4],
        })
        .unwrap();
        let png_b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        let server = tokio::spawn(async move {
            let mut chat_round = 0usize;
            for _ in 0..4 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 65536];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                if first_line.contains("/images/generations") {
                    let body = serde_json::json!({
                        "data": [{ "b64_json": png_b64 }]
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else {
                    chat_round += 1;
                    let sse = if chat_round == 1 {
                        let chunk = serde_json::json!({
                            "choices": [{
                                "delta": {
                                    "tool_calls": [{
                                        "index": 0,
                                        "id": "call_img_1",
                                        "type": "function",
                                        "function": {
                                            "name": "create_image",
                                            "arguments": "{\"prompt\":\"un pino nella neve\",\"format\":\"square\"}"
                                        }
                                    }]
                                },
                                "finish_reason": null
                            }]
                        });
                        format!(
                            "data: {chunk}\n\ndata: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n"
                        )
                    } else {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Ecco il tuo pino!\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                        sse.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                }
            }
        });

        let dir = std::env::temp_dir().join(format!("media-tool-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Arc::new(Core::new(&dir).unwrap());
        let provider = Provider {
            id: "openai-e2e".into(),
            name: "OpenAI".into(),
            kind: providers::ProviderKind::OpenaiCompatible,
            base_url: format!("http://{addr}/v1"),
            models: vec![providers::CloudModel {
                id: "gpt-mock".into(),
                name: "GPT Mock".into(),
                context_length: None,
                max_output_tokens: None,
                input_price: None,
                output_price: None,
            }],
        };
        core.store_providers(&[provider]).unwrap();
        {
            let mut keys = secrets::TEST_KEYS.lock().unwrap();
            keys.push(("openai-e2e".into(), "sk-test".into()));
        }
        let mut ms = core.media_settings();
        ms.tool_provider_id = Some("openai-e2e".into());
        ms.tool_cloud_model = Some("gpt-image-1".into());
        core.set_media_settings(&ms).unwrap();

        let conv = core.create_conversation().unwrap();
        // Anche con PermissionLevel::All, un modello immagini cloud DEVE chiedere conferma (ADR 0040).
        core.set_conversation_tools(
            conv.id,
            &ToolSettings {
                permission: PermissionLevel::All,
                ..Default::default()
            },
        )
        .unwrap();

        let mut asked = Vec::new();
        let mut media_events = Vec::new();
        let core_answer = core.clone();
        let model = ModelRef::Cloud {
            provider_id: "openai-e2e".into(),
            model: "gpt-mock".into(),
        };
        let outcome = core
            .send_message(
                conv.id,
                "Disegnami un pino nella neve",
                &[],
                &local::SamplingParams::default(),
                "",
                &model,
                |event| match event {
                    ChatEvent::ToolRequest { id, summary, .. } => {
                        asked.push(summary);
                        // Rispondiamo "Always" per verificare che non alzi/memorizzi il cloud.
                        core_answer.answer_tool_request(&id, Approval::Always);
                    }
                    ChatEvent::Media { id } => media_events.push(id),
                    _ => {}
                },
            )
            .await
            .unwrap();

        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains("OpenAI") && asked[0].contains("al cloud"));
        assert_eq!(media_events.len(), 1);
        assert_eq!(
            outcome
                .assistant_message
                .as_ref()
                .map(|m| m.content.as_str()),
            Some("Ecco il tuo pino!")
        );

        // L'immagine è in galleria e collegata al messaggio `tool` in chat.
        let gallery = core.media_items().unwrap();
        assert_eq!(gallery.len(), 1);
        assert_eq!(gallery[0].id, media_events[0]);
        assert_eq!(gallery[0].width, 8);
        assert_eq!(gallery[0].height, 8);

        let msgs = core.messages(conv.id).unwrap();
        let tool_msg = msgs.iter().find(|m| m.role == "tool").unwrap();
        assert_eq!(tool_msg.tool_name.as_deref(), Some("create_image"));
        assert!(!tool_msg.is_error);
        assert_eq!(tool_msg.media_ids, vec![gallery[0].id]);

        server.abort();
        secrets::TEST_KEYS
            .lock()
            .unwrap()
            .retain(|(id, _)| id != "openai-e2e");
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
