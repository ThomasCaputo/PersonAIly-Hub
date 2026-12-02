//! Voce in chat (ADR 0032): dettatura con Whisper, lettura delle risposte con
//! le voci di Windows o con sherpa-onnx e le voci Piper.

use std::sync::atomic::Ordering;

use crate::audio::{self, SAMPLE_RATE};
use crate::transcription::Cancel;
use crate::voice::devices::{self, NOTICE_MIC_DENIED, Recorder};
use crate::voice::speech_text::{self, SpeechLanguage};
use crate::voice::{
    self, DictationEngine, DictationModelInfo, PIPER_VOICES, PiperVoiceInfo, Session, SynthJob,
    SynthVoice, VoiceDownload, VoiceEngine, VoiceEvent, VoiceRef, VoiceSettings, VoiceStatus, lock,
    sherpa, windows_tts,
};
use crate::whisper::{self, InferenceOptions, WhisperServer};
use crate::*;

const SETTING_VOICE: &str = "voice";
/// Una registrazione più corta di così è un tocco del pulsante, non una frase.
const MIN_RECORDING_SECS: f32 = 0.3;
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
            if voice.engine == VoiceEngine::Piper && voice::piper_voice(&voice.id).is_none() {
                return Err(Error::msg("Voce Piper sconosciuta."));
            }
        }
        self.store()
            .set_setting(SETTING_VOICE, &serde_json::to_string(settings)?)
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
                    && voice::dictation_files(&self.data_dir).is_some(),
                // Occupato vuol dire che si sta caricando o sta trascrivendo.
                loaded: self
                    .voice
                    .recognizer
                    .try_lock()
                    .map(|slot| slot.is_some())
                    .unwrap_or(true),
            },
            recording: lock(&self.voice.recorder).is_some(),
            speaking: lock(&self.voice.session).as_ref().map(|s| s.key.clone()),
        }
    }

    // ── Download ────────────────────────────────────────────────────────

    /// Scarica una voce Piper o il modello della dettatura (ADR 0035).
    pub async fn download_voice(&self, id: &str) -> Result<()> {
        if id == voice::DICTATION_MODEL_ID {
            self.download_dictation_model().await
        } else {
            self.download_piper_voice(id).await
        }
    }

    /// Cancella una voce Piper o il modello della dettatura.
    pub async fn remove_voice(&self, id: &str) -> Result<()> {
        if id == voice::DICTATION_MODEL_ID {
            self.remove_dictation_model().await
        } else {
            self.remove_piper_voice(id).await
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
        if voice::dictation_files(&self.data_dir).is_none() {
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

    /// Cancella una voce Piper scaricata. Se la si sta usando, la lettura si ferma.
    pub async fn remove_piper_voice(&self, id: &str) -> Result<()> {
        voice::piper_voice(id).ok_or_else(|| Error::msg("Voce Piper sconosciuta."))?;
        let _guard = self.voice.installing.try_lock().map_err(|_| {
            Error::msg("Un download della voce è in corso: riprova quando finisce.")
        })?;
        self.stop_speaking();
        // Il thread che parla chiude la voce prima che se ne tolgano i file.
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
        let dir = voice::voices_dir(&self.data_dir).join(id);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    // ── Premi e parla ───────────────────────────────────────────────────

    /// Accende il microfono. Ferma la lettura in corso e intanto prepara
    /// Whisper, così la trascrizione parte appena si lascia il pulsante.
    pub async fn start_dictation(self: &Arc<Self>) -> Result<()> {
        if self.stop_speaking() {
            self.voice_event(VoiceEvent::Speaking { key: None });
        }
        if lock(&self.voice.recorder).is_some() {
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
            tokio::task::spawn_blocking(move || {
                if let Err(e) = recognize(&slot, &data_dir, None) {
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
        self.voice_settings().dictation == DictationEngine::Fast
            && voice::sherpa_installed(&self.data_dir)
            && voice::dictation_files(&self.data_dir).is_some()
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
            let samples = chunk.samples.clone();
            let result =
                tokio::task::spawn_blocking(move || recognize(&slot, &data_dir, Some(&samples)))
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
        Err(Error::msg(match language {
            SpeechLanguage::It => {
                "Non c'è una voce italiana per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce italiana in Windows (Impostazioni → Ora e lingua → Voce)."
            }
            SpeechLanguage::En => {
                "Non c'è una voce inglese per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce inglese in Windows (Impostazioni → Ora e lingua → Voce)."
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
                Ok(SynthVoice::Piper {
                    lib_dir: voice::sherpa_lib_dir(&self.data_dir),
                    files,
                    noise: piper.noise,
                })
            }
        }
    }
}

/// Trascrive `samples` (mono, 16 kHz) con il modello della dettatura,
/// caricandolo se serve; con `None` lo carica soltanto. Blocca: va chiamata
/// fuori dal ciclo asincrono.
fn recognize(
    slot: &std::sync::Mutex<Option<(sherpa::Recognizer, std::time::Instant)>>,
    data_dir: &Path,
    samples: Option<&[f32]>,
) -> Result<String> {
    let mut slot = lock(slot);
    let files = voice::dictation_files(data_dir).ok_or_else(|| {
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
