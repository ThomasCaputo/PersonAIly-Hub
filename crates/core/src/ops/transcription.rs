//! Trascrizione dei file audio con whisper.cpp (ADR 0031): motore, modelli,
//! impostazioni e coda dei lavori.

use std::sync::atomic::Ordering;

use crate::audio;
use crate::hub::HubPart;
use crate::transcription::{
    CHUNK_SECS, Cancel, Device, IDLE, Job, JobInfo, JobPhase, ServerInfo, TranscriptionActivity,
    TranscriptionSettings, TranscriptionStatus, WhisperInstall, WhisperModelInfo,
    WhisperVariantInfo, valid_language,
};
use crate::whisper::{self, InferenceOptions, ServerConfig, WhisperServer, WhisperVariant};
use crate::*;

/// Le impostazioni della trascrizione nell'archivio.
const SETTING_TRANSCRIPTION: &str = "transcription";
/// Il registro di `whisper-server`.
pub(crate) const WHISPER_LOG: &str = "whisper-server.log";
/// Quanti lavori conclusi si tengono, al massimo, se l'utente non li toglie.
const MAX_FINISHED_JOBS: usize = 50;
/// L'errore di un modello che non entra nella VRAM: l'interfaccia offre la CPU.
pub(crate) const NOTICE_NO_VRAM: &str = "Il modello di trascrizione non entra nella VRAM libera";
/// La cartella dei file temporanei nella cartella dati.
const TMP_DIR: &str = "tmp";
/// L'inizio del nome dei pezzi WAV dati a `parakeet-cli`.
const PARAKEET_TMP_PREFIX: &str = "parakeet-";

impl Core {
    // ── Impostazioni ────────────────────────────────────────────────────

    pub fn transcription_settings(&self) -> TranscriptionSettings {
        self.store()
            .setting(SETTING_TRANSCRIPTION)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn set_transcription_settings(&self, settings: &TranscriptionSettings) -> Result<()> {
        let mut settings = settings.clone();
        if let Some(language) = &settings.language
            && !valid_language(language)
        {
            return Err(Error::msg("Codice di lingua non valido."));
        }
        // Solo modelli che esistono: un percorso inventato non si salva.
        for model in [
            &settings.model,
            &settings.chat_model,
            &settings.translate_model,
        ]
        .into_iter()
        .flatten()
        {
            if !Path::new(model).is_file() {
                return Err(Error::msg(
                    "Il file del modello di trascrizione non esiste.",
                ));
            }
        }
        if let Some(model) = &settings.translate_model
            && !whisper::translates(model)
        {
            return Err(Error::msg(
                "Questo modello non sa tradurre: per la traduzione scegline uno che traduce (large-v3, medium o small).",
            ));
        }
        let mut seen = std::collections::HashSet::new();
        settings.extra_models.retain(|m| seen.insert(m.clone()));
        self.store()
            .set_setting(SETTING_TRANSCRIPTION, &serde_json::to_string(&settings)?)
    }

    // ── Motore ──────────────────────────────────────────────────────────

    /// C'è una GPU NVIDIA? Si misura una volta sola (avvia `nvidia-smi`).
    async fn has_nvidia(&self) -> bool {
        if let Some(&known) = self.transcription.has_nvidia.get() {
            return known;
        }
        let found =
            tokio::task::spawn_blocking(|| sysmon::snapshot().gpu.is_some_and(|g| g.is_nvidia()))
                .await
                .unwrap_or(false);
        *self.transcription.has_nvidia.get_or_init(|| found)
    }

    /// Tutto ciò che mostra la pagina Trascrizione.
    pub async fn transcription_status(&self) -> TranscriptionStatus {
        let has_nvidia = self.has_nvidia().await;
        let settings = self.transcription_settings();
        let data_dir = self.data_dir.clone();
        let extra = settings.extra_models.clone();
        let extra_engines = settings.extra_engines.clone();
        let (engines, models) = tokio::task::spawn_blocking(move || {
            (
                whisper::installed(&data_dir),
                whisper_models(&data_dir, &extra, &extra_engines),
            )
        })
        .await
        .unwrap_or_default();
        let active = whisper::find(&self.data_dir, settings.variant).map(|e| e.dir_name);
        TranscriptionStatus {
            build: whisper::WHISPER_CPP_BUILD,
            recommended: if has_nvidia && !WhisperVariant::Cuda.files().is_empty() {
                WhisperVariant::Cuda
            } else {
                WhisperVariant::Cpu
            },
            variants: WhisperVariant::ALL
                .into_iter()
                .filter(|variant| !variant.files().is_empty())
                .map(|variant| WhisperVariantInfo {
                    variant,
                    download_bytes: variant.download_bytes(),
                })
                .collect(),
            engines,
            active,
            vad_ready: whisper::models_dir(&self.data_dir)
                .join(whisper::VAD_MODEL.file)
                .is_file(),
            recommended_model: whisper::recommended_model(),
            settings,
            models,
            has_nvidia,
        }
    }

    /// Scarica e installa una variante di whisper.cpp, che diventa quella in uso.
    /// Avanzamento ed esito restano anche in [`Core::transcription_activity`].
    pub async fn install_whisper(
        &self,
        variant: WhisperVariant,
        mut on_progress: impl FnMut(install::Progress),
    ) -> Result<()> {
        let _guard = self
            .transcription
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un'installazione è già in corso."))?;
        self.set_whisper_install(Some(WhisperInstall {
            variant,
            progress: None,
            running: true,
            error: None,
        }));
        let result = self
            .install_whisper_inner(variant, |progress| {
                self.update_whisper_install(|state| state.progress = Some(progress));
                on_progress(progress);
            })
            .await;
        if let Err(e) = &result {
            log::error(format!(
                "installazione di whisper.cpp {variant:?} non riuscita: {e}"
            ));
        }
        self.update_whisper_install(|state| {
            state.running = false;
            state.error = result.as_ref().err().map(|e| e.to_string());
        });
        result
    }

    async fn install_whisper_inner(
        &self,
        variant: WhisperVariant,
        on_progress: impl FnMut(install::Progress),
    ) -> Result<()> {
        let files = variant.files();
        if files.is_empty() {
            return Err(Error::msg(
                "Questa variante di whisper.cpp non è disponibile per questo sistema.",
            ));
        }
        let bin_dir = whisper::bin_dir(&self.data_dir);
        let target = bin_dir.join(variant.dir_name());
        // Il server acceso userebbe i file che si stanno sostituendo; finché
        // si installa, i lavori nuovi aspettano il loro turno.
        let _turn = self
            .whisper_idle(|config| config.exe.starts_with(&target))
            .await?;
        std::fs::create_dir_all(&bin_dir)?;
        install::install_archives(
            &self.cloud_http,
            &bin_dir,
            &variant.dir_name(),
            &WhisperVariant::release_url(),
            files,
            on_progress,
        )
        .await?;
        let mut settings = self.transcription_settings();
        settings.variant = Some(variant);
        self.set_transcription_settings(&settings)
    }

    fn set_whisper_install(&self, state: Option<WhisperInstall>) {
        *self
            .transcription
            .install
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = state;
    }

    fn update_whisper_install(&self, change: impl FnOnce(&mut WhisperInstall)) {
        if let Some(state) = self
            .transcription
            .install
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            change(state);
        }
    }

    /// Toglie l'esito dell'ultima installazione, se è finita.
    pub fn dismiss_whisper_install(&self) {
        let mut state = self
            .transcription
            .install
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.as_ref().is_some_and(|s| !s.running) {
            *state = None;
        }
    }

    /// Elimina una versione installata di whisper.cpp, se non sta lavorando.
    pub async fn remove_whisper(&self, dir_name: &str) -> Result<()> {
        let engine = whisper::installed(&self.data_dir)
            .into_iter()
            .find(|e| e.dir_name == dir_name)
            .ok_or_else(|| Error::msg("Questa versione di whisper.cpp non è installata."))?;
        let _guard = self
            .transcription
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un'installazione è in corso: riprova quando finisce."))?;
        let _turn = self.whisper_idle(|config| config.exe == engine.exe).await?;
        std::fs::remove_dir_all(whisper::bin_dir(&self.data_dir).join(&engine.dir_name))?;
        Ok(())
    }

    /// Prende il turno della coda, così nessuna trascrizione parte, e spegne
    /// il server se `matches` dice che usa ciò che si vuole toccare. Se una
    /// trascrizione è al lavoro (o in coda), rifiuta.
    async fn whisper_idle(
        &self,
        matches: impl Fn(&ServerConfig) -> bool,
    ) -> Result<tokio::sync::MutexGuard<'_, ()>> {
        let busy = || Error::msg("Una trascrizione è in corso: fermala o aspetta che finisca.");
        let turn = self.transcription.queue.try_lock().map_err(|_| busy())?;
        // Con il turno in mano il server non lavora: al più si sta chiudendo.
        let mut server = self.transcription.server.lock().await;
        if server.as_ref().is_some_and(|s| matches(&s.config))
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
        Ok(turn)
    }

    /// Spegne `whisper-server` se non lavora da un po' (dalla manutenzione).
    pub(crate) async fn stop_whisper_if_idle(&self) {
        let idle = self
            .transcription
            .last_use
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed();
        if idle < IDLE {
            return;
        }
        // Occupato vuol dire che sta trascrivendo.
        if let Ok(mut server) = self.transcription.server.try_lock()
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
    }

    /// Cancella i pezzi WAV di Parakeet rimasti sul disco: di solito si
    /// cancellano appena finiti, ma restano se l'app si chiude di colpo a metà
    /// pezzo. Si guarda solo con la coda libera, cioè quando nessun pezzo è al
    /// lavoro (dalla manutenzione, che gira anche appena l'app parte).
    pub(crate) fn clean_transcription_tmp(&self) {
        let Ok(_turn) = self.transcription.queue.try_lock() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(self.data_dir.join(TMP_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(PARAKEET_TMP_PREFIX) && name.ends_with(".wav") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    // ── Modelli ─────────────────────────────────────────────────────────

    /// Scarica un modello del catalogo nella cartella dell'app. Termina a
    /// download concluso; l'avanzamento si legge con [`Core::transcription_activity`].
    pub async fn download_whisper_model(&self, catalog_id: &str) -> Result<()> {
        let model = whisper::catalog_model(catalog_id)
            .ok_or_else(|| Error::msg("Modello di trascrizione sconosciuto."))?;
        let dir = whisper::models_dir(&self.data_dir);
        if dir.join(model.file).exists() {
            return Err(Error::msg(format!(
                "{} è già scaricato.",
                whisper::model_name(model.file)
            )));
        }
        let id = model.id.to_string();
        let cancel = Arc::new(Notify::new());
        {
            let mut all = self
                .transcription
                .downloads
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if all
                .iter()
                .any(|d| d.id == id && d.phase == DownloadPhase::Downloading)
            {
                return Err(Error::msg("Questo file si sta già scaricando."));
            }
            all.retain(|d| d.id != id);
            all.push(DownloadState {
                id: id.clone(),
                repo: model.repo.to_string(),
                file: model.file.to_string(),
                done_bytes: 0,
                total_bytes: model.size,
                phase: DownloadPhase::Downloading,
                error: None,
                unverified: false,
            });
            self.transcription
                .download_cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), cancel.clone());
        }
        std::fs::create_dir_all(&dir)?;
        let part = HubPart {
            path: model.file.to_string(),
            size_bytes: model.size,
            sha256: Some(model.sha256.to_string()),
        };
        let result = hub::download_piece(
            &self.cloud_http,
            model.repo,
            &part,
            &dir,
            model.file,
            cancel,
            |done| self.update_whisper_download(&id, |state| state.done_bytes = done),
        )
        .await;
        self.transcription
            .download_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        self.update_whisper_download(&id, |state| match &result {
            Ok(DownloadEnd::Completed(_)) => state.phase = DownloadPhase::Done,
            Ok(DownloadEnd::Cancelled) => state.phase = DownloadPhase::Cancelled,
            Err(e) => {
                state.phase = DownloadPhase::Failed;
                state.error = Some(e.to_string());
            }
        });
        // Il primo modello scaricato diventa quello in uso; il filtro VAD
        // (885 KB) arriva insieme al primo modello Whisper.
        if model.id == whisper::VAD_MODEL.id {
            return result.map(|_| ());
        }
        if result.is_ok()
            && model.engine == whisper::ModelEngine::Whisper
            && !dir.join(whisper::VAD_MODEL.file).exists()
            && let Err(e) = Box::pin(self.download_whisper_model(whisper::VAD_MODEL.id)).await
        {
            log::error(format!("download del filtro VAD non riuscito: {e}"));
        }
        if let Ok(DownloadEnd::Completed(path)) = &result {
            let mut settings = self.transcription_settings();
            if settings
                .model
                .as_deref()
                .is_none_or(|m| !Path::new(m).is_file())
            {
                settings.model = Some(path.to_string_lossy().into_owned());
                self.set_transcription_settings(&settings)?;
            }
        }
        result.map(|_| ())
    }

    fn update_whisper_download(&self, id: &str, change: impl FnOnce(&mut DownloadState)) {
        if let Some(state) = self
            .transcription
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
            .find(|d| d.id == id)
        {
            change(state);
        }
    }

    /// Interrompe il download di un modello; il file parziale resta per riprendere.
    pub fn cancel_whisper_download(&self, id: &str) {
        if let Some(cancel) = self
            .transcription
            .download_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            cancel.notify_one();
        }
    }

    pub fn dismiss_whisper_download(&self, id: &str) {
        self.transcription
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|d| d.id != id || d.phase == DownloadPhase::Downloading);
    }

    /// Aggiunge un modello già scaricato, scelto dall'utente. Diventa quello in uso.
    pub fn add_whisper_model(&self, path: &str) -> Result<()> {
        self.add_whisper_model_with_engine(path, None)
    }

    /// Aggiunge un modello di trascrizione locale (Whisper `.bin` o Parakeet `.bin`/`.gguf`),
    /// con eventuale scelta esplicita del motore. Diventa quello in uso.
    pub fn add_whisper_model_with_engine(
        &self,
        path: &str,
        engine: Option<whisper::ModelEngine>,
    ) -> Result<()> {
        let file = Path::new(path);
        if !file.is_file() || !whisper::looks_like_transcription_model(file, engine) {
            return Err(Error::msg(
                "Questo file non è un modello di trascrizione supportato (Whisper ggml .bin oppure Parakeet .bin/.gguf).",
            ));
        }
        let mut settings = self.transcription_settings();
        let owned = self.owns_whisper_model(file);
        if !owned && !settings.extra_models.iter().any(|m| m == path) {
            settings.extra_models.push(path.to_string());
        }
        if let Some(eng) = engine {
            settings.extra_engines.insert(path.to_string(), eng);
        }
        settings.model = Some(path.to_string());
        self.set_transcription_settings(&settings)
    }

    /// Il file sta direttamente nella cartella dei modelli dell'app (un
    /// percorso con `..` o grafia diversa su Windows non inganna: si confrontano
    /// i percorsi canonici).
    fn owns_whisper_model(&self, file: &Path) -> bool {
        let models_dir = whisper::models_dir(&self.data_dir);
        match (file.canonicalize(), models_dir.canonicalize()) {
            (Ok(real_file), Ok(real_dir)) => real_file.parent() == Some(real_dir.as_path()),
            _ => file.parent() == Some(models_dir.as_path()),
        }
    }

    /// Toglie un modello: quelli scaricati dall'app si cancellano dal disco,
    /// quelli aggiunti a mano si dimenticano soltanto.
    pub async fn remove_whisper_model(&self, path: &str) -> Result<()> {
        let _turn = self.whisper_idle(|config| config.model == path).await?;
        let mut settings = self.transcription_settings();
        let file = Path::new(path);
        let owned = self.owns_whisper_model(file);
        if owned {
            if !whisper::looks_like_transcription_model(
                file,
                settings.extra_engines.get(path).copied(),
            ) {
                return Err(Error::msg(
                    "Questo file non è un modello di trascrizione supportato (Whisper ggml .bin oppure Parakeet .bin/.gguf).",
                ));
            }
            std::fs::remove_file(file)?;
        } else if !settings.extra_models.iter().any(|m| m == path) {
            return Err(Error::msg(
                "Questo modello non è tra quelli della trascrizione.",
            ));
        }
        settings.extra_models.retain(|m| m != path);
        settings.extra_engines.remove(path);
        for slot in [
            &mut settings.model,
            &mut settings.chat_model,
            &mut settings.translate_model,
        ] {
            if slot.as_deref() == Some(path) {
                *slot = None;
            }
        }
        self.set_transcription_settings(&settings)
    }

    // ── Lavori ──────────────────────────────────────────────────────────

    /// Ciò che si sta facendo: lavori, download, server acceso.
    pub fn transcription_activity(&self) -> TranscriptionActivity {
        let jobs = self
            .transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|j| j.info.clone())
            .collect();
        let server = self.transcription.server.try_lock().ok().and_then(|s| {
            s.as_ref().map(|s| ServerInfo {
                model_name: whisper::model_name(&s.config.model),
                gpu: s.config.gpu,
            })
        });
        // Mentre trascrive il server è occupato (e Parakeet non ha un
        // server): lo si ricava dal lavoro in corso.
        let server = server.or_else(|| running_model(&self.transcription.jobs));
        TranscriptionActivity {
            jobs,
            downloads: self
                .transcription
                .downloads
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            server,
            installing: self.transcription.installing.try_lock().is_err(),
            install: self
                .transcription
                .install
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        }
    }

    /// Mette in coda la trascrizione di un file e restituisce il numero del
    /// lavoro; l'avanzamento si legge con [`Core::transcription_activity`].
    /// Con `force_cpu` lavora sul processore anche se c'è la GPU.
    pub fn start_transcription(
        self: &Arc<Self>,
        path: &str,
        force_cpu: bool,
        attachment: bool,
    ) -> Result<u64> {
        let file = Path::new(path);
        if !file.is_file() {
            return Err(Error::msg("Il file da trascrivere non esiste."));
        }
        if !audio::is_audio(file) {
            return Err(Error::msg(
                "Questo file non è in un formato audio che so leggere (MP3, M4A/AAC, FLAC, OGG Vorbis, WAV).",
            ));
        }
        let id = self.transcription.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(Cancel::default());
        {
            let mut jobs = self
                .transcription
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            // I lavori conclusi più vecchi lasciano il posto ai nuovi.
            let finished = jobs
                .iter()
                .filter(|j| !matches!(j.info.phase, JobPhase::Queued | JobPhase::Running))
                .count();
            if finished >= MAX_FINISHED_JOBS
                && let Some(oldest) = jobs
                    .iter()
                    .position(|j| !matches!(j.info.phase, JobPhase::Queued | JobPhase::Running))
            {
                jobs.remove(oldest);
            }
            jobs.push(Job {
                info: JobInfo {
                    id,
                    path: path.to_string(),
                    file_name: file
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    phase: JobPhase::Queued,
                    done_secs: 0.0,
                    total_secs: None,
                    chunk: 0,
                    chunks: None,
                    gpu: None,
                    language: None,
                    model_name: None,
                    chars: 0,
                    error: None,
                    retry_on_cpu: false,
                    attachment,
                },
                force_cpu,
                segments: Vec::new(),
                cancel: cancel.clone(),
                started: None,
            });
        }
        let core = self.clone();
        tokio::spawn(async move {
            let result = core.run_transcription(id, cancel.clone()).await;
            core.update_job(id, |job| {
                job.info.phase = match &result {
                    Ok(()) if cancel.is_cancelled() => JobPhase::Cancelled,
                    Ok(()) => JobPhase::Done,
                    Err(e) => {
                        job.info.retry_on_cpu = e.to_string().starts_with(NOTICE_NO_VRAM);
                        job.info.error = Some(e.to_string());
                        JobPhase::Failed
                    }
                };
                if job.info.phase == JobPhase::Cancelled {
                    // Un lavoro fermato non tiene il testo a metà in memoria.
                    job.segments = Vec::new();
                }
                if let Some(started) = job.started {
                    log::info(format!(
                        "trascrizione {:?} di {:.0} s di audio in {:.0} s",
                        job.info.phase,
                        job.info.done_secs,
                        started.elapsed().as_secs_f64()
                    ));
                }
            });
            *core
                .transcription
                .last_use
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
        });
        Ok(id)
    }

    fn update_job(&self, id: u64, change: impl FnOnce(&mut Job)) {
        if let Some(job) = self
            .transcription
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
    pub fn cancel_transcription(&self, id: u64) {
        if let Some(job) = self
            .transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
        {
            job.cancel.cancel();
        }
    }

    /// Toglie un lavoro dall'elenco, fermandolo se serve, e ne libera il testo.
    pub fn dismiss_transcription(&self, id: u64) {
        self.cancel_transcription(id);
        self.transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|j| j.info.id != id);
    }

    /// Il testo di un lavoro concluso: `srt` = sottotitoli con i tempi.
    pub fn transcription_text(&self, id: u64, srt: bool) -> Result<String> {
        let jobs = self
            .transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let job = jobs
            .iter()
            .find(|j| j.info.id == id && j.info.phase == JobPhase::Done)
            .ok_or_else(|| Error::msg("Questa trascrizione non è disponibile."))?;
        Ok(if srt {
            whisper::srt(&job.segments)
        } else {
            whisper::plain_text(&job.segments)
        })
    }

    /// Salva il testo di un lavoro concluso nel file scelto dall'utente
    /// (`.srt` = sottotitoli con i tempi). Il file è sempre intero.
    pub fn save_transcription(&self, id: u64, destination: &Path) -> Result<()> {
        let srt = destination
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("srt"));
        let text = self.transcription_text(id, srt)?;
        std::fs::write(destination, text)?;
        Ok(())
    }

    /// L'allegato di testo di una trascrizione finita, per la chat: si
    /// chiama come il file audio, con "(trascrizione)".
    pub(crate) fn transcription_attachment(&self, id: u64) -> Result<Attachment> {
        let text = self.transcription_text(id, false)?;
        let name = self
            .transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|j| j.info.id == id)
            .map(|j| format!("{} (trascrizione)", j.info.file_name))
            .unwrap_or_else(|| "audio (trascrizione)".into());
        if text.trim().is_empty() {
            return Err(Error::msg(format!("{name}: nel file non c'è parlato.")));
        }
        Ok(attachments::from_text(name, text))
    }

    /// Svolge un lavoro: aspetta il suo turno, legge il file a pezzi in un
    /// thread a parte e li trascrive uno alla volta (il pezzo seguente si
    /// prepara mentre il server lavora sul precedente).
    async fn run_transcription(&self, id: u64, cancel: Arc<Cancel>) -> Result<()> {
        // Gli audio allegati in chat passano davanti ai file della pagina
        // Trascrizione, perché bloccano l'invio (ADR 0035): un file che trova
        // un allegato in attesa gli lascia il turno e si rimette in coda. Chi
        // si rimette in coda torna dietro gli altri nello stesso ordine.
        let _turn = loop {
            let turn = tokio::select! {
                turn = self.transcription.queue.lock() => turn,
                _ = cancel.cancelled() => return Ok(()),
            };
            if !self.attachment_waiting(id) {
                break turn;
            }
            drop(turn);
            tokio::task::yield_now().await;
        };
        let (path, force_cpu, attachment) = {
            let jobs = self
                .transcription
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let job = jobs
                .iter()
                .find(|j| j.info.id == id)
                .ok_or_else(|| Error::msg("Lavoro tolto."))?;
            (job.info.path.clone(), job.force_cpu, job.info.attachment)
        };
        let settings = self.transcription_settings();
        let config = self
            .whisper_config(&settings, force_cpu, attachment)
            .await?;
        self.update_job(id, |job| {
            job.info.phase = JobPhase::Running;
            job.info.gpu = Some(config.gpu);
            job.info.model_name = Some(whisper::model_name(&config.model));
            job.started = Some(std::time::Instant::now());
        });

        let (sender, mut receiver) = tokio::sync::mpsc::channel::<audio::Chunk>(1);
        let reader_cancel = cancel.clone();
        let reader = {
            let path = PathBuf::from(&path);
            let core_jobs = self.transcription_progress_sink(id);
            tokio::task::spawn_blocking(move || {
                audio::read_chunks(
                    &path,
                    CHUNK_SECS,
                    || reader_cancel.is_cancelled(),
                    core_jobs,
                    |chunk| sender.blocking_send(chunk).is_ok(),
                )
            })
        };

        let mut options = InferenceOptions {
            language: settings.language.clone(),
            translate: settings.translate,
            prompt: String::new(),
        };
        let mut chars = 0usize;
        while let Some(chunk) = receiver.recv().await {
            if cancel.is_cancelled() {
                break;
            }
            let end = chunk.start_secs + chunk.duration_secs();
            if !chunk.is_silent() {
                let offset = chunk.start_secs;
                // Al server va il WAV: i campioni non servono più e liberano
                // la memoria mentre il pezzo si trascrive.
                let wav = chunk.to_wav();
                drop(chunk);
                let inference = self
                    .transcribe_chunk_retrying(id, &config, wav, &options, &cancel)
                    .await?;
                let Some(inference) = inference else { break };
                let text = whisper::plain_text(&inference.segments);
                options.prompt = whisper::tail_prompt(&text);
                chars += text.chars().count();
                self.update_job(id, |job| {
                    if job.info.language.is_none() {
                        job.info.language = inference.language.clone();
                    }
                    job.segments
                        .extend(inference.segments.into_iter().map(|mut s| {
                            s.start += offset;
                            s.end += offset;
                            s
                        }));
                    job.info.chars = chars;
                });
            }
            self.update_job(id, |job| {
                job.info.done_secs = end;
                job.info.chunk += 1;
            });
        }
        // Chiudere il canale fa finire anche la lettura, se è stata interrotta.
        drop(receiver);
        reader
            .await
            .map_err(|e| Error::msg(format!("lettura del file audio interrotta: {e}")))??;
        if !cancel.is_cancelled() {
            self.update_job(id, |job| {
                job.info.total_secs = Some(job.info.done_secs);
                job.info.chunks = Some(job.info.chunk);
            });
        }
        Ok(())
    }

    /// `true` se il lavoro `id` è un file della pagina Trascrizione e un audio
    /// allegato in chat aspetta il suo turno.
    fn attachment_waiting(&self, id: u64) -> bool {
        let jobs = self
            .transcription
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let is_file = jobs.iter().any(|j| j.info.id == id && !j.info.attachment);
        is_file
            && jobs.iter().any(|j| {
                j.info.attachment && j.info.phase == JobPhase::Queued && !j.cancel.is_cancelled()
            })
    }

    /// Trascrive un pezzo e, se va storto, non butta il lavoro fatto fin lì:
    /// riprova una volta così com'è (sulla GPU capita un errore del driver
    /// ogni tanto, visto il 29-11-2026 con `parakeet-cli`: "CUDA error: device
    /// not ready"), poi, se lavorava sulla GPU, rifà il pezzo sul processore.
    /// Il pezzo dopo torna alla configurazione scelta.
    pub(crate) async fn transcribe_chunk_retrying(
        &self,
        id: u64,
        config: &ServerConfig,
        wav: Vec<u8>,
        options: &InferenceOptions,
        cancel: &Cancel,
    ) -> Result<Option<whisper::Inference>> {
        let first = match self
            .transcribe_chunk(config, wav.clone(), options, cancel)
            .await
        {
            Ok(done) => return Ok(done),
            Err(e) => e,
        };
        log::error(format!(
            "trascrizione {id}: pezzo non riuscito, si riprova: {}",
            first.to_string().lines().next().unwrap_or_default()
        ));
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
            _ = cancel.cancelled() => return Ok(None),
        }
        let second = match self
            .transcribe_chunk(config, wav.clone(), options, cancel)
            .await
        {
            Ok(done) => return Ok(done),
            Err(e) => e,
        };
        if !config.gpu {
            return Err(second);
        }
        log::error(format!(
            "trascrizione {id}: il pezzo non riesce sulla GPU, lo si rifà sul processore: {}",
            second.to_string().lines().next().unwrap_or_default()
        ));
        let cpu = ServerConfig {
            gpu: false,
            ..config.clone()
        };
        self.transcribe_chunk(&cpu, wav, options, cancel).await
    }

    /// Chi riceve la durata del file appena la lettura la conosce.
    fn transcription_progress_sink(&self, id: u64) -> impl FnOnce(Option<f64>) + Send + 'static {
        // Il thread di lettura non può prendere in prestito il nucleo: gli si
        // dà solo l'elenco dei lavori.
        let jobs = self.transcription.jobs.clone();
        move |duration| {
            if let Some(job) = jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter_mut()
                .find(|j| j.info.id == id)
            {
                job.info.total_secs = duration;
                job.info.chunks =
                    duration.map(|d| (d / f64::from(CHUNK_SECS)).ceil().max(1.0) as u32);
            }
        }
    }

    /// Trascrive un pezzo, avviando o riavviando il server se serve.
    /// `None` = fermato dall'utente: il server si spegne, perché finirebbe
    /// comunque il pezzo occupando GPU o processore.
    async fn transcribe_chunk(
        &self,
        config: &ServerConfig,
        wav: Vec<u8>,
        options: &InferenceOptions,
        cancel: &Cancel,
    ) -> Result<Option<whisper::Inference>> {
        let mut server = self.transcription.server.lock().await;
        if config.engine == whisper::ModelEngine::Parakeet {
            // Parakeet non usa il server: se è acceso con Whisper, si spegne
            // e lascia libera la memoria.
            if let Some(old) = server.take() {
                old.stop().await;
            }
            drop(server);
            let result = self.parakeet_chunk(config, wav, cancel).await;
            *self
                .transcription
                .last_use
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
            return result;
        }
        if server
            .as_mut()
            .is_none_or(|s| s.config != *config || !s.alive())
        {
            if let Some(old) = server.take() {
                old.stop().await;
            }
            let log = log::dir(&self.data_dir).join(WHISPER_LOG);
            let started = tokio::select! {
                started = WhisperServer::start(&self.http, config.clone(), &log) => started?,
                _ = cancel.cancelled() => return Ok(None),
            };
            *server = Some(started);
        }
        let running = server.as_ref().expect("appena avviato");
        let result = tokio::select! {
            result = running.transcribe(&self.http, wav, options) => Some(result),
            _ = cancel.cancelled() => None,
        };
        *self
            .transcription
            .last_use
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
        match result {
            Some(Ok(inference)) => Ok(Some(inference)),
            Some(Err(e)) => {
                // Un server che non risponde più si riavvia al prossimo pezzo.
                let log = log::dir(&self.data_dir).join(WHISPER_LOG);
                if let Some(old) = server.take() {
                    old.stop().await;
                }
                Err(Error::msg(format!("{e}\n{}", whisper::log_tail(&log, 6))))
            }
            None => {
                if let Some(old) = server.take() {
                    old.stop().await;
                }
                Ok(None)
            }
        }
    }

    /// Un pezzo con `parakeet-cli`, che legge solo file: il WAV sta in un file
    /// temporaneo della cartella dati, cancellato appena finito (anche se si
    /// ferma o va storto).
    async fn parakeet_chunk(
        &self,
        config: &ServerConfig,
        wav: Vec<u8>,
        cancel: &Cancel,
    ) -> Result<Option<whisper::Inference>> {
        let dir = self.data_dir.join(TMP_DIR);
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{PARAKEET_TMP_PREFIX}pezzo.wav"));
        {
            let file = file.clone();
            tokio::task::spawn_blocking(move || std::fs::write(file, wav))
                .await
                .map_err(|e| Error::msg(e.to_string()))??;
        }
        let result = whisper::parakeet_transcribe(config, &file, cancel.cancelled()).await;
        let _ = std::fs::remove_file(&file);
        result
    }

    /// Con quale programma, modello e memoria trascrivere: il modello dipende
    /// dall'uso (file, allegato in chat, traduzione; ADR 0034).
    pub(crate) async fn whisper_config(
        &self,
        settings: &TranscriptionSettings,
        force_cpu: bool,
        attachment: bool,
    ) -> Result<ServerConfig> {
        let installed = whisper::find(&self.data_dir, settings.variant).ok_or_else(|| {
            Error::msg("whisper.cpp non è installato: installalo dalla pagina Trascrizione.")
        })?;
        let downloaded: Vec<String> = whisper_models(
            &self.data_dir,
            &settings.extra_models,
            &settings.extra_engines,
        )
        .into_iter()
        .filter_map(|m| m.path)
        .collect();
        let model = model_for_use(settings, attachment, &downloaded)?;
        let engine = settings
            .extra_engines
            .get(&model)
            .copied()
            .unwrap_or_else(|| whisper::engine_of(&model));
        let exe = match engine {
            whisper::ModelEngine::Whisper => installed.exe,
            whisper::ModelEngine::Parakeet => whisper::parakeet_exe(&installed.exe)
                .ok_or_else(|| {
                    Error::msg(
                        "Questa versione di whisper.cpp non contiene parakeet-cli: reinstallala dalla pagina Trascrizione.",
                    )
                })?,
        };
        let gpu = !force_cpu
            && settings.device == Device::Auto
            && installed.variant == Some(WhisperVariant::Cuda);
        let vad_file = whisper::models_dir(&self.data_dir).join(whisper::VAD_MODEL.file);
        // Senza il file il VAD si salta: la trascrizione va comunque.
        let vad = (settings.vad && engine == whisper::ModelEngine::Whisper && vad_file.is_file())
            .then(|| vad_file.to_string_lossy().into_owned());
        let config = ServerConfig {
            exe,
            model,
            engine,
            gpu,
            vad,
        };
        if gpu {
            self.check_whisper_vram(&config).await?;
        }
        Ok(config)
    }

    /// Il modello sulla GPU è un processo in più accanto ai modelli di chat:
    /// deve entrare nella VRAM libera, con il margine dell'ADR 0029 se ci
    /// sono altri modelli. Se il server è già acceso così, la memoria è sua.
    /// Si chiama con il turno della coda in mano: il server non sta lavorando.
    async fn check_whisper_vram(&self, config: &ServerConfig) -> Result<()> {
        {
            let mut server = self.transcription.server.lock().await;
            if server.as_ref().is_some_and(|s| s.config == *config) {
                return Ok(());
            }
            // Acceso con un altro modello o un'altra memoria si spegnerebbe
            // comunque prima di ripartire: lo si spegne ora, così la VRAM che
            // occupa conta come libera nella misura.
            if let Some(old) = server.take() {
                old.stop().await;
            }
        }
        let need = std::fs::metadata(&config.model)
            .map(|m| whisper::memory_estimate(m.len()))
            .unwrap_or(0);
        let others = !self.loaded_models().is_empty();
        let free = tokio::task::spawn_blocking(move || {
            let mut memory = sysmon::snapshot();
            if others {
                reduce_by_reserve_for_whisper(&mut memory);
            }
            memory.gpu.map(|gpu| gpu.free_bytes)
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))?;
        match free {
            // Senza una misura non si blocca, come per i modelli di chat.
            None => Ok(()),
            Some(free) if need <= free => Ok(()),
            // Inizia con `NOTICE_NO_VRAM`: è così che il lavoro offre la CPU.
            // Il testo resta scritto per intero: la prova delle traduzioni
            // (`i18n.test.ts`) lo cerca così nel codice.
            Some(free) => Err(Error::msg(format!(
                "Il modello di trascrizione non entra nella VRAM libera (servono circa {} GB, liberi {} GB). Trascrivi sul processore (più lento) oppure scarica un modello di chat.",
                gib(need),
                gib(free)
            ))),
        }
    }
}

/// Il modello del lavoro che sta trascrivendo, e dove.
fn running_model(jobs: &std::sync::Mutex<Vec<Job>>) -> Option<ServerInfo> {
    jobs.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|j| j.info.phase == JobPhase::Running)
        .and_then(|j| {
            Some(ServerInfo {
                model_name: j.info.model_name.clone()?,
                gpu: j.info.gpu?,
            })
        })
}

/// Il margine che resta al sistema, come per i modelli di chat (ADR 0029).
fn reduce_by_reserve_for_whisper(memory: &mut MemorySnapshot) {
    if let Some(gpu) = memory.gpu.as_mut() {
        gpu.free_bytes = gpu
            .free_bytes
            .saturating_sub(local::pool::vram_reserve(gpu.total_bytes));
    }
}

/// Il modello di un lavoro: per la traduzione quello scelto (o il migliore
/// scaricato che sa tradurre), per gli allegati in chat il loro (o quello dei
/// file), altrimenti quello dei file. `downloaded` sono i modelli sul disco,
/// nell'ordine del catalogo.
pub(crate) fn model_for_use(
    settings: &TranscriptionSettings,
    attachment: bool,
    downloaded: &[String],
) -> Result<String> {
    let exists = |m: &&String| Path::new(m.as_str()).is_file();
    if settings.translate {
        return settings
            .translate_model
            .as_ref()
            .filter(exists)
            .filter(|m| whisper::translates(m))
            .or_else(|| downloaded.iter().find(|m| whisper::translates(m)))
            .cloned()
            .ok_or_else(|| {
                Error::msg(
                    "Per tradurre serve un modello che sa tradurre (large-v3, medium o small): scaricalo dalla pagina Trascrizione. I modelli turbo e Parakeet non traducono.",
                )
            });
    }
    let chat = if attachment {
        settings.chat_model.as_ref().filter(exists)
    } else {
        None
    };
    chat.or(settings.model.as_ref().filter(exists))
        .cloned()
        .ok_or_else(|| {
            Error::msg("Scegli o scarica un modello di trascrizione dalla pagina Trascrizione.")
        })
}

/// I modelli del catalogo (scaricati o no), quelli trovati nella cartella
/// dell'app e quelli aggiunti a mano.
fn whisper_models(
    data_dir: &Path,
    extra: &[String],
    extra_engines: &std::collections::BTreeMap<String, whisper::ModelEngine>,
) -> Vec<WhisperModelInfo> {
    let dir = whisper::models_dir(data_dir);
    let mut out: Vec<WhisperModelInfo> = whisper::CATALOG
        .iter()
        .map(|m| {
            let path = dir.join(m.file);
            WhisperModelInfo {
                name: whisper::model_name(m.file),
                catalog_id: Some(m.id.to_string()),
                path: path.is_file().then(|| path.to_string_lossy().into_owned()),
                size_bytes: m.size,
                engine: m.engine,
                translates: m.translates,
                owned: true,
                memory_bytes: whisper::memory_estimate(m.size),
            }
        })
        .collect();
    // Il filtro VAD sta nella stessa cartella ma non è un modello da scegliere.
    let known: Vec<&str> = whisper::CATALOG
        .iter()
        .chain(std::iter::once(&whisper::VAD_MODEL))
        .map(|m| m.file)
        .collect();
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "bin" || e == "gguf")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !known.contains(&n))
                && whisper::looks_like_transcription_model(
                    p,
                    extra_engines
                        .get(&p.to_string_lossy().into_owned())
                        .copied(),
                )
        })
        .collect();
    found.sort();
    let others = found
        .into_iter()
        .map(|p| (p, true))
        .chain(extra.iter().map(|p| (PathBuf::from(p), false)));
    for (path, owned) in others {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let text = path.to_string_lossy().into_owned();
        let engine = extra_engines
            .get(&text)
            .copied()
            .unwrap_or_else(|| whisper::engine_of(&text));
        let translates = engine == whisper::ModelEngine::Whisper && whisper::translates(&text);
        out.push(WhisperModelInfo {
            name: whisper::model_name(&text),
            catalog_id: None,
            engine,
            translates,
            path: path.is_file().then_some(text),
            size_bytes: size,
            owned,
            memory_bytes: whisper::memory_estimate(size),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gli_allegati_in_chat_passano_davanti_ai_file() {
        let dir = std::env::temp_dir().join(format!("trascrizione-turni-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Core::new(&dir).unwrap();
        let job = |id: u64, attachment: bool, phase: JobPhase| Job {
            info: JobInfo {
                id,
                path: String::new(),
                file_name: String::new(),
                phase,
                done_secs: 0.0,
                total_secs: None,
                chunk: 0,
                chunks: None,
                gpu: None,
                language: None,
                model_name: None,
                chars: 0,
                error: None,
                retry_on_cpu: false,
                attachment,
            },
            force_cpu: false,
            segments: Vec::new(),
            cancel: Arc::new(Cancel::default()),
            started: None,
        };
        {
            let mut jobs = core.transcription.jobs.lock().unwrap();
            jobs.push(job(1, false, JobPhase::Queued));
            jobs.push(job(2, false, JobPhase::Queued));
        }
        // Solo file: nessuno lascia il turno.
        assert!(!core.attachment_waiting(1));
        core.transcription
            .jobs
            .lock()
            .unwrap()
            .push(job(3, true, JobPhase::Queued));
        // Un allegato in attesa: i file gli lasciano il turno, lui no.
        assert!(core.attachment_waiting(1) && core.attachment_waiting(2));
        assert!(!core.attachment_waiting(3));
        // Fermato, non conta più.
        core.cancel_transcription(3);
        assert!(!core.attachment_waiting(1));
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_modello_per_uso() {
        let dir = std::env::temp_dir().join(format!("trascrizione-usi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, b"lmgg").unwrap();
            path.to_string_lossy().into_owned()
        };
        let turbo = file("ggml-large-v3-turbo.bin");
        let parakeet = file("ggml-parakeet-tdt-0.6b-v3-q8_0.bin");
        let medium = file("ggml-medium.bin");
        let mut settings = TranscriptionSettings {
            model: Some(turbo.clone()),
            ..Default::default()
        };
        // Senza un modello per la chat, gli allegati usano quello dei file.
        assert_eq!(model_for_use(&settings, true, &[]).unwrap(), turbo);
        settings.chat_model = Some(parakeet.clone());
        assert_eq!(model_for_use(&settings, true, &[]).unwrap(), parakeet);
        assert_eq!(model_for_use(&settings, false, &[]).unwrap(), turbo);

        // Per tradurre: turbo e Parakeet non vanno; senza scelta, il primo che traduce.
        settings.translate = true;
        let error = model_for_use(&settings, false, &[turbo.clone(), parakeet.clone()])
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with("Per tradurre serve un modello"),
            "{error}"
        );
        let downloaded = [turbo.clone(), parakeet.clone(), medium.clone()];
        assert_eq!(model_for_use(&settings, true, &downloaded).unwrap(), medium);
        // Una scelta che non traduce (arrivata da impostazioni vecchie) si ignora.
        settings.translate_model = Some(turbo.clone());
        assert_eq!(
            model_for_use(&settings, false, &downloaded).unwrap(),
            medium
        );

        // Impostazioni di prima dell'ADR 0034: il modello unico vale per i file,
        // e il VAD è acceso.
        let old: TranscriptionSettings = serde_json::from_str(&format!(
            "{{\"model\":{}}}",
            serde_json::to_string(&turbo).unwrap()
        ))
        .unwrap();
        assert_eq!(old.model.as_deref(), Some(turbo.as_str()));
        assert!(old.vad && old.chat_model.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
