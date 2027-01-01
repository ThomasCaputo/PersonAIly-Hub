//! Voce in chat (ADR 0032): dettatura con Whisper, lettura delle risposte con
//! le voci di Windows o con sherpa-onnx e le voci Piper.

use std::sync::atomic::Ordering;

use crate::audio::{self, SAMPLE_RATE};
use crate::transcription::Cancel;
use crate::voice::devices::{self, NOTICE_MIC_DENIED, Recorder};
use crate::voice::speech_text::{self, SpeechLanguage};
use crate::voice::{
    self, CloningModelInfo, DictationEngine, DictationModelInfo, PIPER_VOICES, PiperVoiceInfo,
    Session, SynthJob, SynthVoice, UserVoiceModel, VoiceDownload, VoiceEngine, VoiceEvent,
    VoiceRef, VoiceSampleInfo, VoiceSettings, VoiceStatus, lock, sherpa, windows_tts,
};
use crate::whisper::{self, InferenceOptions, WhisperServer};
use crate::*;

const SETTING_VOICE: &str = "voice";
const SETTING_CUSTOM_VOICES: &str = "user_voices";
const SETTING_VOICE_SAMPLES: &str = "voice_samples";
const SETTING_CUSTOM_CLONING_MODEL: &str = "custom_cloning_model";
const SETTING_CUSTOM_DICTATION_MODEL: &str = "custom_dictation_model";
/// Una registrazione più corta di così è un tocco del pulsante, non una frase.
const MIN_RECORDING_SECS: f32 = 0.3;
/// Durata minima (in secondi) di un campione vocale per la clonazione.
const MIN_SAMPLE_SECS: f32 = 1.0;
/// L'identificatore del download di sherpa-onnx tra quelli della voce.
pub const SHERPA_DOWNLOAD_ID: &str = "sherpa-onnx";

impl Core {
    // ── Impostazioni ────────────────────────────────────────────────────

    pub fn voice_settings(&self) -> VoiceSettings {
        self.store()
            .setting(SETTING_VOICE)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn set_voice_settings(&self, settings: &VoiceSettings) -> Result<()> {
        if !(0.5..=2.0).contains(&settings.rate) {
            return Err(Error::msg("La velocità della voce va da 0,5 a 2."));
        }
        if settings.shortcut.chars().count() > 40 {
            return Err(Error::msg("Scorciatoia non valida."));
        }
        for voice in [&settings.voice_it, &settings.voice_en]
            .into_iter()
            .flatten()
        {
            match voice.engine {
                VoiceEngine::Windows => {}
                VoiceEngine::Piper => {
                    if voice::piper_voice(&voice.id).is_none() {
                        return Err(Error::msg("Voce Piper sconosciuta."));
                    }
                }
                VoiceEngine::Custom => {
                    if !self.custom_voices().iter().any(|v| v.id == voice.id) {
                        return Err(Error::msg("Modello vocale personalizzato sconosciuto."));
                    }
                }
                VoiceEngine::Sample => {
                    if !self.voice_samples().iter().any(|v| v.id == voice.id) {
                        return Err(Error::msg("Voce campionata sconosciuta."));
                    }
                }
            }
        }
        self.store()
            .set_setting(SETTING_VOICE, &serde_json::to_string(settings)?)
    }

    pub fn custom_voices(&self) -> Vec<UserVoiceModel> {
        self.store()
            .setting(SETTING_CUSTOM_VOICES)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save_custom_voices(&self, list: &[UserVoiceModel]) -> Result<()> {
        self.store()
            .set_setting(SETTING_CUSTOM_VOICES, &serde_json::to_string(list)?)
    }

    pub fn voice_samples(&self) -> Vec<VoiceSampleInfo> {
        self.store()
            .setting(SETTING_VOICE_SAMPLES)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save_voice_samples(&self, list: &[VoiceSampleInfo]) -> Result<()> {
        self.store()
            .set_setting(SETTING_VOICE_SAMPLES, &serde_json::to_string(list)?)
    }

    pub fn custom_cloning_model(&self) -> Option<String> {
        self.store()
            .setting(SETTING_CUSTOM_CLONING_MODEL)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
    }

    pub fn custom_dictation_model(&self) -> Option<String> {
        self.store()
            .setting(SETTING_CUSTOM_DICTATION_MODEL)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
    }

    /// Per l'interfaccia: livello del microfono e inizio e fine delle letture.
    pub fn voice_events(&self) -> tokio::sync::broadcast::Receiver<VoiceEvent> {
        self.voice.events.subscribe()
    }

    fn voice_event(&self, event: VoiceEvent) {
        // Nessuno in ascolto (app-server senza finestra) non è un errore.
        let _ = self.voice.events.send(event);
    }

    /// Tutto ciò che mostra Impostazioni → Voce.
    pub async fn voice_status(&self) -> VoiceStatus {
        let data_dir = self.data_dir.clone();
        let (system_voices, inputs, outputs) = tokio::task::spawn_blocking(|| {
            windows_tts::init_thread();
            let voices = windows_tts::voices().unwrap_or_else(|e| {
                log::warn(format!("voci di Windows non lette: {e}"));
                Vec::new()
            });
            (voices, devices::list(true), devices::list(false))
        })
        .await
        .unwrap_or_default();
        let custom_dictation = self.custom_dictation_model();
        let custom_cloning = self.custom_cloning_model();
        VoiceStatus {
            settings: self.voice_settings(),
            system_voices,
            piper_voices: PIPER_VOICES
                .iter()
                .map(|v| PiperVoiceInfo {
                    id: v.id,
                    name: v.name,
                    language: v.language,
                    female: v.female,
                    size_bytes: v.size,
                    license: v.license,
                    license_url: v.license_url,
                    commercial: v.commercial,
                    // Senza la libreria della versione in uso la voce non parla:
                    // si mostra da scaricare, e il download prende solo la libreria.
                    installed: voice::sherpa_installed(&data_dir)
                        && voice::piper_files(&data_dir, v.id).is_some(),
                })
                .collect(),
            custom_voices: self.custom_voices(),
            voice_samples: self.voice_samples(),
            cloning_model: CloningModelInfo {
                id: voice::POCKET_MODEL_ID,
                size_bytes: voice::POCKET_MODEL.size,
                license: voice::POCKET_LICENSE,
                license_url: voice::POCKET_LICENSE_URL,
                installed: voice::sherpa_installed(&data_dir)
                    && voice::pocket_files(&data_dir, custom_cloning.as_deref()).is_some(),
                custom_path: custom_cloning,
            },
            sherpa_version: voice::sherpa::SHERPA_ONNX_VERSION,
            sherpa_available: !voice::SHERPA_FILES.is_empty(),
            sherpa_installed: voice::sherpa_installed(&data_dir),
            sherpa_bytes: voice::SHERPA_FILES.iter().map(|f| f.size).sum(),
            inputs,
            outputs,
            downloads: lock(&self.voice.downloads).clone(),
            dictation_model: DictationModelInfo {
                id: voice::DICTATION_MODEL_ID,
                size_bytes: voice::DICTATION_MODEL.size,
                license: voice::DICTATION_LICENSE,
                license_url: voice::DICTATION_LICENSE_URL,
                installed: voice::sherpa_installed(&self.data_dir)
                    && voice::dictation_files(&self.data_dir, custom_dictation.as_deref())
                        .is_some(),
                // Occupato vuol dire che si sta caricando o sta trascrivendo.
                loaded: self
                    .voice
                    .recognizer
                    .try_lock()
                    .map(|slot| slot.is_some())
                    .unwrap_or(true),
                custom_path: custom_dictation,
            },
            recording: lock(&self.voice.recorder).is_some(),
            sampling: lock(&self.voice.sample_recorder).is_some(),
            speaking: lock(&self.voice.session).as_ref().map(|s| s.key.clone()),
        }
    }

    // ── Download ────────────────────────────────────────────────────────

    /// Scarica una voce Piper, il modello della dettatura o Pocket TTS.
    pub async fn download_voice(&self, id: &str) -> Result<()> {
        if id == voice::DICTATION_MODEL_ID {
            self.download_dictation_model().await
        } else if id == voice::POCKET_MODEL_ID {
            self.download_cloning_model().await
        } else {
            self.download_piper_voice(id).await
        }
    }

    /// Cancella una voce Piper, il modello della dettatura o Pocket TTS.
    pub async fn remove_voice(&self, id: &str) -> Result<()> {
        if id == voice::DICTATION_MODEL_ID {
            self.remove_dictation_model().await
        } else if id == voice::POCKET_MODEL_ID {
            self.remove_cloning_model().await
        } else {
            self.remove_piper_voice(id).await
        }
    }

    /// Scarica Pocket TTS (per le voci campionate); se manca, prima sherpa-onnx.
    pub async fn download_cloning_model(&self) -> Result<()> {
        if voice::SHERPA_FILES.is_empty() {
            return Err(Error::msg(
                "Le voci campionate non sono ancora disponibili su questo sistema.",
            ));
        }
        let _guard = self
            .voice
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un download della voce è già in corso."))?;
        self.ensure_sherpa().await?;
        if voice::pocket_files(&self.data_dir, None).is_none() {
            self.voice_download(
                voice::POCKET_MODEL_ID,
                &voice::voices_dir(&self.data_dir),
                voice::POCKET_MODEL_ID,
                voice::PIPER_RELEASE_URL,
                std::slice::from_ref(&voice::POCKET_MODEL),
            )
            .await?;
        }
        Ok(())
    }

    async fn remove_cloning_model(&self) -> Result<()> {
        let _guard = self.voice.installing.try_lock().map_err(|_| {
            Error::msg("Un download della voce è in corso: riprova quando finisce.")
        })?;
        self.unload_synth().await;
        let dir = voice::pocket_dir(&self.data_dir);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    /// Imposta (o toglie con `None`) una cartella locale di Pocket TTS scelta dall'utente.
    pub async fn set_custom_cloning_model(&self, path: Option<&str>) -> Result<()> {
        self.unload_synth().await;
        match path.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => {
                if sherpa::PocketFiles::find(Path::new(p)).is_none() {
                    return Err(Error::msg(
                        "Questa cartella non contiene un modello Pocket TTS (servono lm_flow, lm_main, encoder, decoder, text_conditioner, vocab.json e token_scores.json).",
                    ));
                }
                self.store().set_setting(SETTING_CUSTOM_CLONING_MODEL, p)
            }
            None => self.store().set_setting(SETTING_CUSTOM_CLONING_MODEL, ""),
        }
    }

    /// Imposta (o toglie con `None`) una cartella locale di modello sherpa-onnx per la dettatura.
    pub async fn set_custom_dictation_model(&self, path: Option<&str>) -> Result<()> {
        let slot = self.voice.recognizer.clone();
        tokio::task::spawn_blocking(move || lock(&slot).take())
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        match path.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => {
                if sherpa::AsrFiles::find(Path::new(p)).is_none() {
                    return Err(Error::msg(
                        "Questa cartella non contiene un modello di dettatura sherpa-onnx (servono encoder*.onnx, decoder*.onnx, joiner*.onnx e tokens.txt).",
                    ));
                }
                self.store().set_setting(SETTING_CUSTOM_DICTATION_MODEL, p)
            }
            None => self.store().set_setting(SETTING_CUSTOM_DICTATION_MODEL, ""),
        }
    }

    /// Scarica il modello della dettatura; se manca, prima sherpa-onnx.
    pub async fn download_dictation_model(&self) -> Result<()> {
        if voice::SHERPA_FILES.is_empty() {
            return Err(Error::msg(
                "La dettatura veloce non è ancora disponibile su questo sistema.",
            ));
        }
        let _guard = self
            .voice
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un download della voce è già in corso."))?;
        self.ensure_sherpa().await?;
        if voice::dictation_files(&self.data_dir, None).is_none() {
            self.voice_download(
                voice::DICTATION_MODEL_ID,
                &voice::dictation_dir(&self.data_dir),
                voice::DICTATION_MODEL_ID,
                voice::DICTATION_RELEASE_URL,
                std::slice::from_ref(&voice::DICTATION_MODEL),
            )
            .await?;
        }
        Ok(())
    }

    /// Cancella il modello della dettatura, dopo averlo tolto dalla memoria.
    async fn remove_dictation_model(&self) -> Result<()> {
        let _guard = self.voice.installing.try_lock().map_err(|_| {
            Error::msg("Un download della voce è in corso: riprova quando finisce.")
        })?;
        // Si aspetta che finisca una dettatura in corso, poi si scarica.
        let slot = self.voice.recognizer.clone();
        tokio::task::spawn_blocking(move || lock(&slot).take())
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let dir = voice::dictation_dir(&self.data_dir).join(voice::DICTATION_MODEL_ID);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    /// Installa sherpa-onnx se manca (con il turno dei download già in mano).
    async fn ensure_sherpa(&self) -> Result<()> {
        if voice::sherpa_installed(&self.data_dir) {
            return Ok(());
        }
        let bin_dir = voice::sherpa_bin_dir(&self.data_dir);
        self.voice_download(
            SHERPA_DOWNLOAD_ID,
            &bin_dir,
            voice::sherpa::SHERPA_ONNX_VERSION,
            &voice::sherpa_release_url(),
            voice::SHERPA_FILES,
        )
        .await?;
        // Le versioni precedenti non servono più (circa 8 MB ciascuna).
        if let Ok(entries) = std::fs::read_dir(&bin_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && entry.file_name() != voice::sherpa::SHERPA_ONNX_VERSION {
                    let _ = std::fs::remove_dir_all(&path);
                }
            }
        }
        Ok(())
    }

    /// Scarica una voce Piper; se manca, prima scarica sherpa-onnx. Termina a
    /// download concluso; l'avanzamento si legge in [`Core::voice_status`].
    pub async fn download_piper_voice(&self, id: &str) -> Result<()> {
        let piper = voice::piper_voice(id).ok_or_else(|| Error::msg("Voce Piper sconosciuta."))?;
        if voice::SHERPA_FILES.is_empty() {
            return Err(Error::msg(
                "Le voci Piper non sono ancora disponibili su questo sistema.",
            ));
        }
        let _guard = self
            .voice
            .installing
            .try_lock()
            .map_err(|_| Error::msg("Un download della voce è già in corso."))?;
        self.ensure_sherpa().await?;
        if voice::piper_files(&self.data_dir, id).is_none() {
            let file = local::install::EngineFile {
                name: piper.file,
                size: piper.size,
                sha256: piper.sha256,
            };
            self.voice_download(
                id,
                &voice::voices_dir(&self.data_dir),
                id,
                voice::PIPER_RELEASE_URL,
                std::slice::from_ref(&file),
            )
            .await?;
        }
        Ok(())
    }

    async fn voice_download(
        &self,
        id: &str,
        dir: &Path,
        dir_name: &str,
        base_url: &str,
        files: &[local::install::EngineFile],
    ) -> Result<()> {
        {
            let mut all = lock(&self.voice.downloads);
            all.retain(|d| d.id != id);
            all.push(VoiceDownload {
                id: id.to_string(),
                done_bytes: 0,
                total_bytes: files.iter().map(|f| f.size).sum(),
                running: true,
                error: None,
            });
        }
        std::fs::create_dir_all(dir)?;
        let update = |change: &dyn Fn(&mut VoiceDownload)| {
            if let Some(state) = lock(&self.voice.downloads).iter_mut().find(|d| d.id == id) {
                change(state);
            }
        };
        let result = local::install::install_archives(
            &self.cloud_http,
            dir,
            dir_name,
            base_url,
            files,
            |progress| update(&|state| state.done_bytes = progress.done_bytes),
        )
        .await;
        if let Err(e) = &result {
            log::error(format!("download della voce {id} non riuscito: {e}"));
        }
        update(&|state| {
            state.running = false;
            state.error = result.as_ref().err().map(|e| e.to_string());
        });
        if result.is_ok() {
            // Finito bene non resta nell'elenco: la voce risulta installata.
            lock(&self.voice.downloads).retain(|d| d.id != id);
        }
        result.map(|_| ())
    }

    pub fn dismiss_voice_download(&self, id: &str) {
        lock(&self.voice.downloads).retain(|d| d.id != id || d.running);
    }

    async fn unload_synth(&self) {
        self.stop_speaking();
        let worker = lock(&self.voice.worker).clone();
        if let Some(worker) = worker {
            let (done, wait) = std::sync::mpsc::channel();
            if worker.send(SynthJob::Unload(done)).is_ok() {
                let _ = tokio::task::spawn_blocking(move || {
                    wait.recv_timeout(std::time::Duration::from_secs(10))
                })
                .await;
            }
        }
    }

    /// Cancella una voce Piper scaricata. Se la si sta usando, la lettura si ferma.
    pub async fn remove_piper_voice(&self, id: &str) -> Result<()> {
        voice::piper_voice(id).ok_or_else(|| Error::msg("Voce Piper sconosciuta."))?;
        let _guard = self.voice.installing.try_lock().map_err(|_| {
            Error::msg("Un download della voce è in corso: riprova quando finisce.")
        })?;
        self.unload_synth().await;
        let dir = voice::voices_dir(&self.data_dir).join(id);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    // ── Modelli vocali caricati dall'utente e voci campionate ───────────

    /// Aggiunge un modello vocale locale dell'utente: può essere un file
    /// Piper `.onnx` (con il suo `.onnx.json` accanto, convertito automaticamente)
    /// oppure una cartella sherpa-onnx (Piper/VITS, Kokoro o Matcha).
    pub async fn add_custom_voice_model(
        &self,
        path: &str,
        name: &str,
        language: &str,
        speaker_id: i32,
    ) -> Result<UserVoiceModel> {
        let src = PathBuf::from(path.trim());
        if !src.exists() {
            return Err(Error::msg("Il file o la cartella scelta non esiste."));
        }
        let mut list = self.custom_voices();
        let id = next_voice_id(list.iter().map(|v| v.id.as_str()), "custom-");
        let lang_in = normalize_voice_lang(language);
        let fallback_espeak = voice::any_espeak_data(&self.data_dir);
        let data_dir = self.data_dir.clone();
        let id_clone = id.clone();
        let name_in = name.trim().to_string();

        let created = tokio::task::spawn_blocking(move || -> Result<UserVoiceModel> {
            if src.is_file() {
                let ext = src
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if ext != "onnx" {
                    return Err(Error::msg(
                        "Scegli un file .onnx (Piper) oppure una cartella con un modello TTS per sherpa-onnx.",
                    ));
                }
                let dest = voice::custom_voices_dir(&data_dir).join(&id_clone);
                // Cerca `<file>.onnx.json` o `<stem>.json` accanto al modello.
                let json_beside = PathBuf::from(format!("{}.json", src.display()));
                let json_stem = src.with_extension("json");
                let json_src = if json_beside.is_file() {
                    Some(json_beside)
                } else if json_stem.is_file() {
                    Some(json_stem)
                } else {
                    None
                };
                let (detected_lang, noise) = if let Some(json) = json_src {
                    let info = sherpa::import_piper_onnx(&src, &json, &dest)?;
                    (info.language, info.noise)
                } else {
                    // File già convertito per sherpa-onnx con tokens.txt nella stessa cartella.
                    let tokens = src
                        .parent()
                        .map(|p| p.join("tokens.txt"))
                        .filter(|p| p.is_file())
                        .ok_or_else(|| {
                            Error::msg(
                                "Accanto al file .onnx manca il file .onnx.json (Piper) o tokens.txt (sherpa-onnx).",
                            )
                        })?;
                    if !crate::companion::has_sherpa_metadata(&src) {
                        return Err(Error::msg(
                            "Il file .onnx non ha i metadati di sherpa-onnx e manca il file .onnx.json per aggiungerli.",
                        ));
                    }
                    std::fs::create_dir_all(&dest)?;
                    let fname = src
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("model.onnx");
                    std::fs::copy(&src, dest.join(fname))?;
                    std::fs::copy(&tokens, dest.join("tokens.txt"))?;
                    (None, (0.667, 0.8))
                };
                // Copia eventuale espeak-ng-data se presente accanto al file.
                if let Some(espeak) = src
                    .parent()
                    .map(|p| p.join("espeak-ng-data"))
                    .filter(|p| p.is_dir())
                {
                    copy_dir_all(&espeak, &dest.join("espeak-ng-data"))?;
                }
                let size_bytes = dir_size(&dest);
                let final_name = if name_in.is_empty() {
                    src.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| id_clone.clone())
                } else {
                    name_in
                };
                let final_lang = if lang_in == "auto" {
                    detected_lang
                        .as_deref()
                        .map(normalize_voice_lang)
                        .filter(|l| l != "auto")
                        .unwrap_or_else(|| "multi".into())
                } else {
                    lang_in
                };
                Ok(UserVoiceModel {
                    id: id_clone.clone(),
                    name: final_name,
                    language: final_lang,
                    kind: "piper".into(),
                    speaker_id: speaker_id.max(0),
                    noise,
                    path: id_clone,
                    owned: true,
                    size_bytes,
                })
            } else {
                // Cartella: riconosce Piper/VITS, Kokoro o Matcha (per Pocket TTS c'è il selettore dedicato).
                let found = sherpa::TtsModelFiles::find(&src, fallback_espeak.as_deref())
                    .ok_or_else(|| {
                        Error::msg(
                            "Cartella non riconosciuta come modello vocale sherpa-onnx (Piper/VITS, Kokoro o Matcha). Se manca espeak-ng-data, scarica prima almeno una voce Piper.",
                        )
                    })?;
                if matches!(found, sherpa::TtsModelFiles::Pocket(_)) {
                    return Err(Error::msg(
                        "Questa cartella contiene Pocket TTS (per le voci campionate): caricala dalla sezione «Voci campionate».",
                    ));
                }
                let final_name = if name_in.is_empty() {
                    src.file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| id_clone.clone())
                } else {
                    name_in
                };
                let final_lang = if lang_in == "auto" {
                    "multi".into()
                } else {
                    lang_in
                };
                Ok(UserVoiceModel {
                    id: id_clone,
                    name: final_name,
                    language: final_lang,
                    kind: found.kind_name().into(),
                    speaker_id: speaker_id.max(0),
                    noise: (0.667, 0.8),
                    path: src.to_string_lossy().into_owned(),
                    owned: false,
                    size_bytes: dir_size(&src),
                })
            }
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;

        list.push(created.clone());
        self.save_custom_voices(&list)?;
        Ok(created)
    }

    pub async fn remove_custom_voice_model(&self, id: &str) -> Result<()> {
        let mut list = self.custom_voices();
        let Some(pos) = list.iter().position(|v| v.id == id) else {
            return Err(Error::msg("Modello vocale personalizzato sconosciuto."));
        };
        let model = list.remove(pos);
        self.unload_synth().await;
        if model.owned {
            let dir = voice::custom_voice_dir(&self.data_dir, &model);
            if dir.is_dir() {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
        self.save_custom_voices(&list)?;
        let mut settings = self.voice_settings();
        let mut changed = false;
        for slot in [&mut settings.voice_it, &mut settings.voice_en] {
            if slot
                .as_ref()
                .is_some_and(|v| v.engine == VoiceEngine::Custom && v.id == id)
            {
                *slot = None;
                changed = true;
            }
        }
        if changed {
            let _ = self.set_voice_settings(&settings);
        }
        Ok(())
    }

    /// Importa un file audio (WAV, MP3, M4A, FLAC, OGG, …) come voce campionata.
    pub async fn add_voice_sample_from_file(
        &self,
        path: &str,
        name: &str,
        language: &str,
    ) -> Result<VoiceSampleInfo> {
        let src = PathBuf::from(path.trim());
        if !src.is_file() {
            return Err(Error::msg("Il file audio scelto non esiste."));
        }
        let mut list = self.voice_samples();
        let id = next_voice_id(list.iter().map(|v| v.id.as_str()), "sample-");
        let dest = voice::voice_sample_wav(&self.data_dir, &id);
        let (duration_secs, size_bytes) =
            tokio::task::spawn_blocking(move || import_audio_sample_to(&src, &dest))
                .await
                .map_err(|e| Error::msg(e.to_string()))??;
        let final_name = if name.trim().is_empty() {
            Path::new(path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| id.clone())
        } else {
            name.trim().to_string()
        };
        let lang = match normalize_voice_lang(language).as_str() {
            "it" => "it".to_string(),
            "en" => "en".to_string(),
            _ => "multi".to_string(),
        };
        let info = VoiceSampleInfo {
            id,
            name: final_name,
            language: lang,
            duration_secs,
            size_bytes,
        };
        list.push(info.clone());
        self.save_voice_samples(&list)?;
        Ok(info)
    }

    /// Avvia la registrazione dal microfono per campionare una voce (24 kHz, max 20 s).
    pub async fn start_voice_sample(&self) -> Result<()> {
        if self.stop_speaking() {
            self.voice_event(VoiceEvent::Speaking { key: None });
        }
        if lock(&self.voice.recorder).is_some() || lock(&self.voice.sample_recorder).is_some() {
            return Err(Error::msg("Il microfono è già acceso."));
        }
        let device = self.voice_settings().input_device;
        let level = self.voice.events.clone();
        let limit = self.voice.events.clone();
        let recorder = tokio::task::spawn_blocking(move || {
            Recorder::start_with_rate(
                device,
                voice::SAMPLE_RATE_CLONE,
                voice::SAMPLE_MAX_SECS,
                move |level_now| {
                    let _ = level.send(VoiceEvent::Level { level: level_now });
                },
                move || {
                    let _ = limit.send(VoiceEvent::RecordingLimit);
                },
            )
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        let mut slot = lock(&self.voice.sample_recorder);
        if slot.is_some() {
            drop(slot);
            tokio::task::spawn_blocking(move || recorder.finish());
            return Err(Error::msg("Il microfono è già acceso."));
        }
        *slot = Some(recorder);
        Ok(())
    }

    /// Ferma la registrazione del campione e lo salva come nuova voce campionata.
    pub async fn stop_voice_sample(&self, name: &str, language: &str) -> Result<VoiceSampleInfo> {
        let mut list = self.voice_samples();
        let id = next_voice_id(list.iter().map(|v| v.id.as_str()), "sample-");
        let dest = voice::voice_sample_wav(&self.data_dir, &id);
        let (duration_secs, size_bytes) = self.finish_voice_sample_to(&dest).await?;
        let final_name = if name.trim().is_empty() {
            format!("Voce campionata {}", list.len() + 1)
        } else {
            name.trim().to_string()
        };
        let lang = match normalize_voice_lang(language).as_str() {
            "it" => "it".to_string(),
            "en" => "en".to_string(),
            _ => "multi".to_string(),
        };
        let info = VoiceSampleInfo {
            id,
            name: final_name,
            language: lang,
            duration_secs,
            size_bytes,
        };
        list.push(info.clone());
        self.save_voice_samples(&list)?;
        Ok(info)
    }

    /// Conclude la registrazione di un campione vocale e lo scrive come WAV in `dest`.
    pub(crate) async fn finish_voice_sample_to(&self, dest: &Path) -> Result<(f32, u64)> {
        let recorder = lock(&self.voice.sample_recorder)
            .take()
            .ok_or_else(|| Error::msg("Il microfono non è acceso."))?;
        let samples = tokio::task::spawn_blocking(move || recorder.finish())
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        let dest = dest.to_path_buf();
        tokio::task::spawn_blocking(move || write_voice_sample_wav(&samples, &dest))
            .await
            .map_err(|e| Error::msg(e.to_string()))?
    }

    pub async fn cancel_voice_sample(&self) {
        let recorder = lock(&self.voice.sample_recorder).take();
        if let Some(recorder) = recorder {
            let _ = tokio::task::spawn_blocking(move || recorder.finish()).await;
        }
    }

    pub async fn remove_voice_sample(&self, id: &str) -> Result<()> {
        let mut list = self.voice_samples();
        let Some(pos) = list.iter().position(|v| v.id == id) else {
            return Err(Error::msg("Voce campionata sconosciuta."));
        };
        list.remove(pos);
        self.unload_synth().await;
        let dir = voice::voice_samples_dir(&self.data_dir).join(id);
        if dir.is_dir() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        self.save_voice_samples(&list)?;
        let mut settings = self.voice_settings();
        let mut changed = false;
        for slot in [&mut settings.voice_it, &mut settings.voice_en] {
            if slot
                .as_ref()
                .is_some_and(|v| v.engine == VoiceEngine::Sample && v.id == id)
            {
                *slot = None;
                changed = true;
            }
        }
        if changed {
            let _ = self.set_voice_settings(&settings);
        }
        Ok(())
    }

    /// Riproduce il campione originale di una voce campionata per riascoltarlo.
    pub async fn play_voice_sample(&self, id: &str) -> Result<()> {
        let wav = voice::voice_sample_wav(&self.data_dir, id);
        if !wav.is_file() {
            return Err(Error::msg(
                "Il campione audio della voce non è più presente sul disco.",
            ));
        }
        self.stop_reading();
        let output = self.voice_settings().output_device;
        let queue = self.voice.queue.clone();
        let generation = self.voice.generation.load(Ordering::SeqCst);
        let gen_arc = self.voice.generation.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            let bytes = std::fs::read(&wav)?;
            let (samples, rate) = windows_tts::parse_wav(&bytes)?;
            let player = devices::Player::open(output.as_deref(), queue.clone())?;
            player.play_if(&samples, rate, || {
                gen_arc.load(Ordering::SeqCst) == generation
            });
            let duration_ms = ((samples.len() as u64 * 1000) / u64::from(rate.max(1))).min(25_000);
            let deadline =
                std::time::Instant::now() + std::time::Duration::from_millis(duration_ms + 300);
            while std::time::Instant::now() < deadline
                && gen_arc.load(Ordering::SeqCst) == generation
            {
                if lock(&queue).is_empty() {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Ok(())
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))?
    }

    // ── Premi e parla ───────────────────────────────────────────────────

    /// Accende il microfono. Ferma la lettura in corso e intanto prepara
    /// Whisper, così la trascrizione parte appena si lascia il pulsante.
    pub async fn start_dictation(self: &Arc<Self>) -> Result<()> {
        if self.stop_speaking() {
            self.voice_event(VoiceEvent::Speaking { key: None });
        }
        if lock(&self.voice.recorder).is_some() || lock(&self.voice.sample_recorder).is_some() {
            return Err(Error::msg("Il microfono è già acceso."));
        }
        let device = self.voice_settings().input_device;
        let level = self.voice.events.clone();
        let limit = self.voice.events.clone();
        let recorder = tokio::task::spawn_blocking(move || {
            Recorder::start(
                device,
                move |level_now| {
                    let _ = level.send(VoiceEvent::Level { level: level_now });
                },
                move || {
                    let _ = limit.send(VoiceEvent::RecordingLimit);
                },
            )
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        {
            let mut slot = lock(&self.voice.recorder);
            if slot.is_some() {
                // Due pressioni insieme: la seconda si chiude subito.
                drop(slot);
                tokio::task::spawn_blocking(move || recorder.finish());
                return Err(Error::msg("Il microfono è già acceso."));
            }
            *slot = Some(recorder);
        }
        let core = self.clone();
        if self.fast_dictation() {
            // Il modello si carica mentre si parla (ADR 0035).
            let slot = self.voice.recognizer.clone();
            let data_dir = self.data_dir.clone();
            let custom = self.custom_dictation_model();
            tokio::task::spawn_blocking(move || {
                if let Err(e) = recognize(&slot, &data_dir, custom.as_deref(), None) {
                    log::warn(format!("dettatura non preparata: {e}"));
                }
            });
        } else {
            tokio::spawn(async move { core.warm_dictation().await });
        }
        Ok(())
    }

    /// La dettatura va sulla corsia della voce (ADR 0035): Parakeet in memoria
    /// con sherpa-onnx, se è scelto, scaricato e la lingua è tra le sue.
    fn fast_dictation(&self) -> bool {
        let custom = self.custom_dictation_model();
        self.voice_settings().dictation == DictationEngine::Fast
            && voice::sherpa_installed(&self.data_dir)
            && voice::dictation_files(&self.data_dir, custom.as_deref()).is_some()
            && whisper::parakeet_speaks(self.transcription_settings().language.as_deref())
    }

    /// Scarica dalla memoria il modello della dettatura se non lo si usa da
    /// un po' (dalla manutenzione). Se è al lavoro non lo si aspetta.
    pub(crate) fn unload_dictation_if_idle(&self) {
        if let Ok(mut slot) = self.voice.recognizer.try_lock()
            && slot
                .as_ref()
                .is_some_and(|(_, used)| used.elapsed() >= voice::DICTATION_IDLE)
        {
            *slot = None;
        }
    }

    /// Spegne il microfono senza trascrivere.
    pub async fn cancel_dictation(&self) {
        let recorder = lock(&self.voice.recorder).take();
        if let Some(recorder) = recorder {
            let _ = tokio::task::spawn_blocking(move || recorder.finish()).await;
        }
    }

    /// Spegne il microfono e trascrive ciò che si è detto. L'audio resta
    /// solo in memoria e si butta appena c'è il testo.
    pub async fn stop_dictation(&self) -> Result<String> {
        let recorder = lock(&self.voice.recorder)
            .take()
            .ok_or_else(|| Error::msg("Il microfono non è acceso."))?;
        let samples = tokio::task::spawn_blocking(move || recorder.finish())
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
        if (samples.len() as f32) < MIN_RECORDING_SECS * SAMPLE_RATE as f32 {
            return Err(Error::msg(
                "Troppo breve: tieni premuto il pulsante mentre parli.",
            ));
        }
        // Windows, con il microfono negato alle app desktop, consegna solo zeri.
        if samples.iter().all(|&s| s == 0.0) {
            return Err(Error::msg(NOTICE_MIC_DENIED));
        }
        let chunk = audio::Chunk {
            start_secs: 0.0,
            samples,
        };
        if chunk.is_silent() {
            return Ok(String::new());
        }
        if self.fast_dictation() {
            // Corsia della voce: non passa dalla coda dei file né dal disco.
            let slot = self.voice.recognizer.clone();
            let data_dir = self.data_dir.clone();
            let custom = self.custom_dictation_model();
            let samples = chunk.samples.clone();
            let result = tokio::task::spawn_blocking(move || {
                recognize(&slot, &data_dir, custom.as_deref(), Some(&samples))
            })
            .await
            .map_err(|e| Error::msg(e.to_string()))?;
            match result {
                Ok(text) => return Ok(text),
                // Se il modello non si carica, la dettatura va per la strada di
                // prima invece di fermarsi.
                Err(e) => log::error(format!(
                    "dettatura veloce non riuscita, si usa la trascrizione: {e}"
                )),
            }
        }
        let wav = chunk.to_wav();
        drop(chunk);
        self.transcribe_dictation(wav).await
    }

    async fn transcribe_dictation(&self, wav: Vec<u8>) -> Result<String> {
        let busy = || {
            Error::msg(
                "Si sta trascrivendo un file: la dettatura riprende quando finisce (pagina Trascrizione).",
            )
        };
        // Se Whisper si sta preparando per questa dettatura, si aspetta che
        // finisca e si riprova. Non ci si mette in coda con `lock()`: la coda
        // serve in ordine d'arrivo, e un file arrivato durante la preparazione
        // passerebbe prima, facendo aspettare alla dettatura tutto il file.
        let _turn = loop {
            match self.transcription.queue.try_lock() {
                Ok(turn) => break turn,
                Err(_) if self.voice.warming.load(Ordering::SeqCst) => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(_) => return Err(busy()),
            }
        };
        let mut settings = self.transcription_settings();
        // Si trascrive nella lingua scelta, senza tradurre.
        settings.translate = false;
        let config = self.dictation_config(&settings).await?;
        let options = InferenceOptions {
            language: settings.language.clone(),
            translate: false,
            prompt: String::new(),
        };
        let cancel = Cancel::default();
        let inference = self
            .transcribe_chunk_retrying(0, &config, wav, &options, &cancel)
            .await?;
        Ok(inference
            .map(|i| whisper::plain_text(&i.segments).trim().to_string())
            .unwrap_or_default())
    }

    /// Il modello degli audio allegati in chat; se sulla GPU non c'è posto,
    /// sul processore invece di fermarsi.
    async fn dictation_config(
        &self,
        settings: &transcription::TranscriptionSettings,
    ) -> Result<whisper::ServerConfig> {
        match self.whisper_config(settings, false, true).await {
            Err(e)
                if e.to_string()
                    .starts_with(super::transcription::NOTICE_NO_VRAM) =>
            {
                self.whisper_config(settings, true, true).await
            }
            other => other,
        }
    }

    /// Avvia `whisper-server` mentre si parla, se non è già acceso con il
    /// modello giusto. Con una trascrizione di file in corso non tocca niente.
    async fn warm_dictation(&self) {
        let Ok(turn) = self.transcription.queue.try_lock() else {
            return;
        };
        self.voice.warming.store(true, Ordering::SeqCst);
        let result = async {
            let mut settings = self.transcription_settings();
            settings.translate = false;
            let config = self.dictation_config(&settings).await?;
            if config.engine != whisper::ModelEngine::Whisper {
                return Ok(());
            }
            let mut server = self.transcription.server.lock().await;
            if server
                .as_mut()
                .is_none_or(|s| s.config != config || !s.alive())
            {
                if let Some(old) = server.take() {
                    old.stop().await;
                }
                let log = log::dir(&self.data_dir).join(super::transcription::WHISPER_LOG);
                *server = Some(WhisperServer::start(&self.http, config, &log).await?);
            }
            *self
                .transcription
                .last_use
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = std::time::Instant::now();
            Ok::<(), Error>(())
        }
        .await;
        // Il turno si lascia prima di spegnere il segnale: chi trova la coda
        // occupata e il segnale acceso aspetta, invece di rinunciare.
        drop(turn);
        self.voice.warming.store(false, Ordering::SeqCst);
        if let Err(e) = result {
            // L'errore vero arriverà alla trascrizione, con il suo messaggio.
            log::warn(format!("Whisper non preparato per la dettatura: {e}"));
        }
    }

    // ── Lettura ad alta voce ────────────────────────────────────────────

    /// Legge la risposta `key` mentre arriva: `markdown` è tutto il testo
    /// ricevuto finora, `done` dice che è finito. Una chiave nuova ferma la
    /// lettura di prima. Si dice ogni frase appena è completa.
    pub fn speak(&self, key: &str, markdown: &str, done: bool) -> Result<()> {
        self.speak_with(key, markdown, done, None)
    }

    /// Come [`Core::speak`], ma con una voce e una velocità fisse invece di
    /// quelle scelte per la lingua (la voce di un personaggio del companion).
    pub(crate) fn speak_with(
        &self,
        key: &str,
        markdown: &str,
        done: bool,
        fixed: Option<(SynthVoice, f32)>,
    ) -> Result<()> {
        let mut session = lock(&self.voice.session);
        if session.as_ref().is_none_or(|s| s.key != key) {
            drop(session);
            self.stop_speaking();
            session = lock(&self.voice.session);
            *session = Some(Session {
                key: key.to_string(),
                generation: self.voice.generation.load(Ordering::SeqCst),
                consumed: 0,
                language: None,
                voice: fixed.as_ref().map(|(voice, _)| voice.clone()),
                finished: false,
            });
            self.voice_event(VoiceEvent::Speaking {
                key: Some(key.to_string()),
            });
        }
        let current = session.as_mut().expect("appena creata");
        if current.finished {
            return Ok(());
        }
        let fallback = self.reading_fallback_language();
        if current.language.is_none() {
            let preview = speech_text::to_speech(markdown, fallback);
            if !done && speech_text::word_count(&preview) < speech_text::WORDS_TO_GUESS {
                return Ok(());
            }
            let language = speech_text::guess_language(&preview).unwrap_or(fallback);
            current.language = Some(language);
        }
        let language = current.language.expect("decisa sopra");
        let voice = match &current.voice {
            Some(voice) => voice.clone(),
            None => match self.reading_voice(language) {
                Ok(voice) => {
                    current.voice = Some(voice.clone());
                    voice
                }
                Err(e) => {
                    *session = None;
                    drop(session);
                    self.voice_event(VoiceEvent::Speaking { key: None });
                    return Err(e);
                }
            },
        };
        let text = speech_text::to_speech(markdown, language);
        let (sentences, next) = speech_text::sentences(&text, current.consumed, done);
        current.consumed = next;
        current.finished = done;
        let generation = current.generation;
        drop(session);
        let settings = self.voice_settings();
        let rate = fixed.map_or(settings.rate, |(_, rate)| rate);
        let worker = self.voice.worker()?;
        for text in sentences {
            let _ = worker.send(SynthJob::Say {
                generation,
                text,
                voice: voice.clone(),
                rate,
                output: settings.output_device.clone(),
            });
        }
        if done {
            let _ = worker.send(SynthJob::End { generation });
        }
        Ok(())
    }

    /// Ferma la lettura. `true` se ce n'era una (l'evento lo manda chi chiama).
    pub(crate) fn stop_speaking(&self) -> bool {
        self.voice.stop()
    }

    /// Ferma la lettura in corso, se c'è.
    pub fn stop_reading(&self) {
        if self.stop_speaking() {
            self.voice_event(VoiceEvent::Speaking { key: None });
        }
    }

    /// Fa sentire una voce (Impostazioni → Voce → "Prova").
    pub fn preview_voice(&self, voice: &VoiceRef, text: &str) -> Result<()> {
        let synth = self.resolve_voice(voice)?;
        self.stop_reading();
        let key = "anteprima".to_string();
        let generation = self.voice.generation.load(Ordering::SeqCst);
        *lock(&self.voice.session) = Some(Session {
            key: key.clone(),
            generation,
            consumed: 0,
            language: None,
            voice: Some(synth.clone()),
            finished: true,
        });
        self.voice_event(VoiceEvent::Speaking { key: Some(key) });
        let settings = self.voice_settings();
        let worker = self.voice.worker()?;
        let _ = worker.send(SynthJob::Say {
            generation,
            text: text.chars().take(300).collect(),
            voice: synth,
            rate: settings.rate,
            output: settings.output_device,
        });
        let _ = worker.send(SynthJob::End { generation });
        Ok(())
    }

    /// La lingua di lettura quando il testo non la dice: quella dell'interfaccia.
    pub(crate) fn reading_fallback_language(&self) -> SpeechLanguage {
        self.language()
            .ok()
            .flatten()
            .or_else(sys_locale::get_locale)
            .and_then(|tag| SpeechLanguage::from_code(&tag))
            .unwrap_or(SpeechLanguage::En)
    }

    /// La voce scelta per la lingua o, se non c'è, la prima di Windows in
    /// quella lingua, poi una voce Piper scaricata. Una voce di un'altra lingua
    /// no: leggerebbe l'inglese con la pronuncia italiana (su un Windows in
    /// italiano le voci del sistema sono di solito solo italiane).
    pub(crate) fn reading_voice(&self, language: SpeechLanguage) -> Result<SynthVoice> {
        let settings = self.voice_settings();
        let chosen = match language {
            SpeechLanguage::It => settings.voice_it,
            SpeechLanguage::En => settings.voice_en,
        };
        if let Some(chosen) = chosen {
            return self.resolve_voice(&chosen);
        }
        windows_tts::init_thread();
        let system = windows_tts::voices().unwrap_or_default();
        if let Some(found) = system
            .iter()
            .find(|v| SpeechLanguage::from_code(&v.language) == Some(language))
        {
            return Ok(SynthVoice::Windows(found.id.clone()));
        }
        if let Some(piper) = PIPER_VOICES
            .iter()
            .filter(|v| v.language == language.code())
            .find(|v| voice::piper_files(&self.data_dir, v.id).is_some())
        {
            return self.resolve_voice(&VoiceRef {
                engine: VoiceEngine::Piper,
                id: piper.id.to_string(),
            });
        }
        if voice::sherpa_installed(&self.data_dir) {
            if let Some(custom) = self
                .custom_voices()
                .into_iter()
                .find(|v| v.language == language.code() || v.language == "multi")
                && let Ok(resolved) = self.resolve_voice(&VoiceRef {
                    engine: VoiceEngine::Custom,
                    id: custom.id,
                })
            {
                return Ok(resolved);
            }
            if let Some(sample) = self
                .voice_samples()
                .into_iter()
                .find(|v| v.language == language.code() || v.language == "multi")
                && let Ok(resolved) = self.resolve_voice(&VoiceRef {
                    engine: VoiceEngine::Sample,
                    id: sample.id,
                })
            {
                return Ok(resolved);
            }
        }
        Err(Error::msg(match language {
            #[cfg(windows)]
            SpeechLanguage::It => {
                "Non c'è una voce italiana per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce italiana in Windows (Impostazioni → Ora e lingua → Voce)."
            }
            #[cfg(not(windows))]
            SpeechLanguage::It => {
                "Non c'è una voce italiana per leggere: scaricane o aggiungine una in Impostazioni → Voce."
            }
            #[cfg(windows)]
            SpeechLanguage::En => {
                "Non c'è una voce inglese per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce inglese in Windows (Impostazioni → Ora e lingua → Voce)."
            }
            #[cfg(not(windows))]
            SpeechLanguage::En => {
                "Non c'è una voce inglese per leggere: scaricane o aggiungine una in Impostazioni → Voce."
            }
        }))
    }

    pub(crate) fn resolve_voice(&self, voice: &VoiceRef) -> Result<SynthVoice> {
        match voice.engine {
            VoiceEngine::Windows => Ok(SynthVoice::Windows(voice.id.clone())),
            VoiceEngine::Piper => {
                let piper = voice::piper_voice(&voice.id)
                    .ok_or_else(|| Error::msg("Voce Piper sconosciuta."))?;
                if !voice::sherpa_installed(&self.data_dir) {
                    return Err(Error::msg(
                        "sherpa-onnx non è installato: installalo da Impostazioni → Voce.",
                    ));
                }
                let files = voice::piper_files(&self.data_dir, piper.id).ok_or_else(|| {
                    Error::msg(format!(
                        "La voce {} non è scaricata: scaricala da Impostazioni → Voce.",
                        piper.name
                    ))
                })?;
                Ok(SynthVoice::Sherpa {
                    lib_dir: voice::sherpa_lib_dir(&self.data_dir),
                    files: Box::new(sherpa::TtsModelFiles::Vits(files)),
                    noise: piper.noise,
                    speaker_id: 0,
                    reference_wav: None,
                })
            }
            VoiceEngine::Custom => {
                let model = self
                    .custom_voices()
                    .into_iter()
                    .find(|v| v.id == voice.id)
                    .ok_or_else(|| Error::msg("Modello vocale personalizzato sconosciuto."))?;
                if !voice::sherpa_installed(&self.data_dir) {
                    return Err(Error::msg(
                        "sherpa-onnx non è installato: installalo da Impostazioni → Voce.",
                    ));
                }
                let dir = voice::custom_voice_dir(&self.data_dir, &model);
                let fallback = voice::any_espeak_data(&self.data_dir);
                let files =
                    sherpa::TtsModelFiles::find(&dir, fallback.as_deref()).ok_or_else(|| {
                        Error::msg(format!(
                            "I file del modello vocale «{}» mancano o serve espeak-ng-data (scarica prima almeno una voce Piper in Impostazioni → Voce).",
                            model.name
                        ))
                    })?;
                Ok(SynthVoice::Sherpa {
                    lib_dir: voice::sherpa_lib_dir(&self.data_dir),
                    files: Box::new(files),
                    noise: model.noise,
                    speaker_id: model.speaker_id,
                    reference_wav: None,
                })
            }
            VoiceEngine::Sample => {
                let sample = self
                    .voice_samples()
                    .into_iter()
                    .find(|v| v.id == voice.id)
                    .ok_or_else(|| Error::msg("Voce campionata sconosciuta."))?;
                self.resolve_sample_wav(&voice::voice_sample_wav(&self.data_dir, &sample.id))
            }
        }
    }

    /// Risolve un file WAV di riferimento in `SynthVoice::Sherpa` (Pocket TTS).
    pub(crate) fn resolve_sample_wav(&self, wav: &Path) -> Result<SynthVoice> {
        if !voice::sherpa_installed(&self.data_dir) {
            return Err(Error::msg(
                "sherpa-onnx non è installato: installalo da Impostazioni → Voce.",
            ));
        }
        let custom = self.custom_cloning_model();
        let pocket = voice::pocket_files(&self.data_dir, custom.as_deref()).ok_or_else(|| {
            Error::msg(
                "Per usare una voce campionata scarica o carica Pocket TTS in Impostazioni → Voce.",
            )
        })?;
        if !wav.is_file() {
            return Err(Error::msg(
                "Il campione audio della voce non è più presente sul disco.",
            ));
        }
        Ok(SynthVoice::Sherpa {
            lib_dir: voice::sherpa_lib_dir(&self.data_dir),
            files: Box::new(sherpa::TtsModelFiles::Pocket(pocket)),
            noise: (0.667, 0.8),
            speaker_id: 0,
            reference_wav: Some(wav.to_path_buf()),
        })
    }
}

/// Decodifica un file audio qualunque in mono a 24 kHz e lo salva come campione WAV.
pub(crate) fn import_audio_sample_to(src: &Path, dest_wav: &Path) -> Result<(f32, u64)> {
    let samples = audio::decode_mono(src, voice::SAMPLE_RATE_CLONE, voice::SAMPLE_MAX_SECS)?;
    write_voice_sample_wav(&samples, dest_wav)
}

fn write_voice_sample_wav(samples: &[f32], dest_wav: &Path) -> Result<(f32, u64)> {
    let duration = samples.len() as f32 / voice::SAMPLE_RATE_CLONE as f32;
    if duration < MIN_SAMPLE_SECS {
        return Err(Error::msg(
            "Il campione vocale è troppo corto: registra o scegli almeno 1 secondo di voce.",
        ));
    }
    if samples.iter().all(|&s| s == 0.0) {
        return Err(Error::msg(NOTICE_MIC_DENIED));
    }
    if audio::is_silent_samples(samples) {
        return Err(Error::msg(
            "Non ho sentito voce nel campione: riprova più vicino al microfono o con un file più chiaro.",
        ));
    }
    if let Some(parent) = dest_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let wav = audio::encode_wav_mono(samples, voice::SAMPLE_RATE_CLONE);
    let size = wav.len() as u64;
    std::fs::write(dest_wav, wav)?;
    Ok((duration, size))
}

fn next_voice_id<'a>(existing: impl Iterator<Item = &'a str>, prefix: &str) -> String {
    let used: std::collections::HashSet<&str> = existing.collect();
    let mut n = 1u32;
    loop {
        let candidate = format!("{prefix}{n}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

fn normalize_voice_lang(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "it" | "it-it" | "it_it" | "italian" => "it".into(),
        "en" | "en-us" | "en-gb" | "en_us" | "en_gb" | "english" => "en".into(),
        "auto" | "" => "auto".into(),
        _ => "multi".into(),
    }
}

fn dir_size(path: &Path) -> u64 {
    fn walk(path: &Path, depth: u8) -> u64 {
        if depth > 16 {
            return 0;
        }
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return 0;
        };
        if meta.file_type().is_symlink() {
            return 0;
        }
        if meta.is_file() {
            return meta.len();
        }
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| walk(&e.path(), depth + 1))
            .fold(0u64, u64::saturating_add)
    }
    walk(path, 0)
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fn walk(src: &Path, dst: &Path, depth: u8) -> Result<()> {
        if depth > 16 {
            return Err(Error::msg("Cartella del modello vocale troppo profonda."));
        }
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_symlink() {
                continue;
            }
            let target = dst.join(entry.file_name());
            if ft.is_dir() {
                walk(&entry.path(), &target, depth + 1)?;
            } else if ft.is_file() {
                std::fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }
    walk(src, dst, 0)
}

/// Trascrive `samples` (mono, 16 kHz) con il modello della dettatura,
/// caricandolo se serve; con `None` lo carica soltanto. Blocca: va chiamata
/// fuori dal ciclo asincrono.
fn recognize(
    slot: &std::sync::Mutex<Option<(sherpa::Recognizer, std::time::Instant)>>,
    data_dir: &Path,
    custom_dir: Option<&str>,
    samples: Option<&[f32]>,
) -> Result<String> {
    let mut slot = lock(slot);
    let files = voice::dictation_files(data_dir, custom_dir).ok_or_else(|| {
        Error::msg("Il modello della dettatura non è scaricato: scaricalo da Impostazioni → Voce.")
    })?;
    if slot.as_ref().is_none_or(|(r, _)| r.files != files) {
        *slot = None;
        let library = Arc::new(sherpa::Library::load(&voice::sherpa_lib_dir(data_dir))?);
        // Al massimo 4 thread: un file che intanto si trascrive sul processore
        // e la dettatura non si tolgono tutto a vicenda (ADR 0035).
        let threads = whisper::cpu_threads().min(4) as i32;
        let started = std::time::Instant::now();
        let recognizer = sherpa::Recognizer::load(library, files, threads)?;
        log::info(format!(
            "modello della dettatura caricato in {:.1} s",
            started.elapsed().as_secs_f64()
        ));
        *slot = Some((recognizer, std::time::Instant::now()));
    }
    let (recognizer, used) = slot.as_mut().expect("appena caricato");
    *used = std::time::Instant::now();
    let Some(samples) = samples else {
        return Ok(String::new());
    };
    let started = std::time::Instant::now();
    let text = recognizer.transcribe(samples)?;
    log::info(format!(
        "dettatura di {:.1} s trascritta in {:.2} s",
        samples.len() as f64 / f64::from(SAMPLE_RATE),
        started.elapsed().as_secs_f64()
    ));
    *used = std::time::Instant::now();
    Ok(text)
}
