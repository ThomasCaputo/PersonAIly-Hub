//! Il companion sul desktop (ADR 0033): impostazioni e personaggi.

use std::collections::BTreeMap;

use crate::chat::ChatEvent;
use crate::companion::{
    self, AvatarImages, CompanionInfo, CompanionText, ImageSlot, ImportOutcome, Manifest,
    PackVoice, VoiceSource,
};
use crate::voice::{self, PIPER_VOICES, SynthVoice, sherpa};
use crate::*;

/// La chiave delle letture del companion: la sua finestra riconosce le sue.
pub const COMPANION_SPEECH_KEY: &str = "companion";

const SETTING_COMPANION: &str = "companion";

/// Dove sta il companion: la posizione della sua finestra (in pixel fisici)
/// e lo schermo, per rimetterlo lì al riavvio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionPosition {
    pub x: i32,
    pub y: i32,
    /// Il nome dello schermo; se non c'è più, il companion torna in basso a
    /// destra su quello principale.
    pub monitor: Option<String>,
}

/// Le scelte dell'utente sul companion, salvate nell'archivio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompanionSettings {
    /// Il companion è sul desktop (e ci torna all'avvio dell'app).
    pub enabled: bool,
    /// Il personaggio scelto.
    pub character: String,
    /// Grandezza: 1 = normale.
    pub scale: f32,
    /// Cammina da solo lungo il bordo basso dello schermo.
    pub walk: bool,
    /// Dopo quanti minuti di PC inattivo si addormenta; 0 = mai.
    pub sleep_after_minutes: u32,
    /// Il modello del companion; `None` = il modello locale principale.
    pub model: Option<ModelRef>,
    /// Legge le risposte ad alta voce, con la voce del personaggio.
    pub speak: bool,
    /// Il tasto da tenere premuto per parlargli, ovunque nel sistema.
    pub shortcut: String,
    /// Usa la scorciatoia della chat (Impostazioni → Voce) invece della sua:
    /// vale per il companion solo con la finestra principale non in primo piano.
    pub shortcut_shared: bool,
    /// La sua conversazione, che continua nel tempo (la crea l'app).
    pub conversation_id: Option<i64>,
    /// Scritta dall'app quando la finestra si sposta: l'interfaccia non la cambia.
    pub position: Option<CompanionPosition>,
    /// Personaggio → impronta del carattere che l'utente ha visto.
    pub reviewed: BTreeMap<String, String>,
}

impl Default for CompanionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            character: companion::BUILTIN_ID.into(),
            scale: 1.0,
            walk: true,
            sleep_after_minutes: 5,
            model: None,
            speak: true,
            shortcut: "F10".into(),
            shortcut_shared: false,
            conversation_id: None,
            position: None,
            reviewed: BTreeMap::new(),
        }
    }
}

impl Core {
    fn companions_dir(&self) -> PathBuf {
        self.data_dir.join(companion::COMPANIONS_DIR)
    }

    pub fn companion_settings(&self) -> CompanionSettings {
        self.store()
            .setting(SETTING_COMPANION)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn write_companion_settings(&self, settings: &CompanionSettings) -> Result<()> {
        self.store()
            .set_setting(SETTING_COMPANION, &serde_json::to_string(settings)?)
    }

    /// Salva le scelte dell'interfaccia. Posizione e caratteri visti restano
    /// quelli salvati: li cambiano solo i loro metodi.
    pub fn set_companion_settings(
        &self,
        settings: &CompanionSettings,
    ) -> Result<CompanionSettings> {
        if !(0.5..=2.0).contains(&settings.scale) {
            return Err(Error::msg("La grandezza del companion va da 0,5 a 2."));
        }
        if settings.sleep_after_minutes > 240 {
            return Err(Error::msg("Al massimo 240 minuti prima di dormire."));
        }
        if settings.shortcut.chars().count() > 40 {
            return Err(Error::msg("Scorciatoia non valida."));
        }
        companion::manifest(&self.companions_dir(), &settings.character)?;
        let current = self.companion_settings();
        let saved = CompanionSettings {
            position: current.position,
            reviewed: current.reviewed,
            conversation_id: current.conversation_id,
            ..settings.clone()
        };
        self.write_companion_settings(&saved)?;
        Ok(saved)
    }

    pub fn set_companion_position(&self, position: CompanionPosition) -> Result<()> {
        let mut settings = self.companion_settings();
        settings.position = Some(position);
        self.write_companion_settings(&settings)
    }

    /// Il personaggio scelto, oppure Pino se quello scelto non si legge più.
    pub fn active_companion(&self) -> String {
        let id = self.companion_settings().character;
        if companion::manifest(&self.companions_dir(), &id).is_ok() {
            id
        } else {
            companion::BUILTIN_ID.into()
        }
    }

    pub fn list_companions(&self) -> Vec<CompanionInfo> {
        companion::list(&self.companions_dir(), &self.companion_settings().reviewed)
    }

    pub fn import_companion(&self, source: &Path, replace: bool) -> Result<ImportOutcome> {
        let dir = self.companions_dir();
        std::fs::create_dir_all(&dir)?;
        let outcome = companion::import(&dir, source, replace)?;
        if let Some(info) = &outcome.installed {
            // Un personaggio sostituito va rivisto da capo.
            let mut settings = self.companion_settings();
            settings.reviewed.remove(&info.id);
            self.write_companion_settings(&settings)?;
            log::info(format!("companion importato: {}", info.id));
        }
        Ok(outcome)
    }

    pub fn export_companion(&self, id: &str, dest: &Path) -> Result<()> {
        companion::export(&self.companions_dir(), id, dest)
    }

    /// Copia un personaggio per modificarlo. Il carattere visto resta visto.
    pub fn duplicate_companion(&self, id: &str, copy_suffix: &str) -> Result<String> {
        let dir = self.companions_dir();
        let new = companion::duplicate(&dir, id, copy_suffix)?;
        let list = self.list_companions();
        if list.iter().any(|c| c.id == id && c.personality_reviewed)
            && let Ok(manifest) = companion::manifest(&dir, &new)
        {
            self.mark_reviewed(&new, &manifest)?;
        }
        Ok(new)
    }

    fn mark_reviewed(&self, id: &str, manifest: &Manifest) -> Result<()> {
        let mut settings = self.companion_settings();
        settings.reviewed.insert(
            id.to_string(),
            companion::personality_hash(&manifest.personality),
        );
        self.write_companion_settings(&settings)
    }

    /// L'utente ha letto il carattere di un personaggio importato.
    pub fn review_companion(&self, id: &str) -> Result<()> {
        let manifest = companion::manifest(&self.companions_dir(), id)?;
        self.mark_reviewed(id, &manifest)
    }

    /// Cambia i testi; il carattere scritto dall'utente conta come visto.
    pub fn save_companion_text(&self, id: &str, text: &CompanionText) -> Result<Manifest> {
        let manifest = companion::save_text(&self.companions_dir(), id, text)?;
        self.mark_reviewed(id, &manifest)?;
        Ok(manifest)
    }

    pub fn set_companion_image(
        &self,
        id: &str,
        slot: &ImageSlot,
        image: Option<&Path>,
    ) -> Result<Manifest> {
        companion::set_image(&self.companions_dir(), id, slot, image)
    }

    /// Cancella un personaggio; se era quello scelto torna Pino.
    pub fn delete_companion(&self, id: &str) -> Result<()> {
        companion::delete(&self.companions_dir(), id)?;
        let mut settings = self.companion_settings();
        settings.reviewed.remove(id);
        if settings.character == id {
            settings.character = companion::BUILTIN_ID.into();
        }
        self.write_companion_settings(&settings)?;
        log::info(format!("companion cancellato: {id}"));
        Ok(())
    }

    pub fn companion_preview(&self, id: &str) -> Result<String> {
        companion::preview(&self.companions_dir(), id)
    }

    // ── La conversazione ────────────────────────────────────────────────

    /// La conversazione del companion: sempre la stessa, creata la prima
    /// volta (o di nuovo, se l'utente l'ha cancellata). Quando il contesto è
    /// pieno si riassume (ADR 0030), così ricorda le cose importanti.
    pub fn companion_conversation(&self) -> Result<i64> {
        let mut settings = self.companion_settings();
        if let Some(id) = settings.conversation_id
            && self.store().conversation(id).is_ok()
        {
            return Ok(id);
        }
        let conversation = self.create_conversation()?;
        let name = companion::manifest(&self.companions_dir(), &self.active_companion())
            .map(|m| m.name)
            .unwrap_or_else(|_| "Pino".into());
        self.rename_conversation(conversation.id, &format!("Companion · {name}"))?;
        let mut tools = self.conversation_tools(conversation.id)?;
        tools.context_policy = crate::context::ContextPolicy::Summarize;
        self.set_conversation_tools(conversation.id, &tools)?;
        settings.conversation_id = Some(conversation.id);
        self.write_companion_settings(&settings)?;
        log::info(format!("conversazione del companion: {}", conversation.id));
        Ok(conversation.id)
    }

    fn english_interface(&self) -> bool {
        match self.language().ok().flatten() {
            Some(lang) => lang == "en",
            None => !system_language_is_italian(),
        }
    }

    /// Il prompt di sistema del personaggio scelto.
    pub fn companion_system_prompt(&self) -> Result<String> {
        let id = self.active_companion();
        let manifest = companion::manifest(&self.companions_dir(), &id)?;
        let reviewed = self
            .list_companions()
            .into_iter()
            .any(|c| c.id == id && c.personality_reviewed);
        Ok(companion::system_prompt(
            &manifest,
            reviewed,
            self.english_interface(),
        ))
    }

    /// Manda un messaggio al companion e ne segue la risposta, con gli
    /// strumenti e le conferme della chat.
    pub async fn companion_send(
        &self,
        text: &str,
        on_event: impl FnMut(ChatEvent),
    ) -> Result<SendOutcome> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::msg("Il messaggio è vuoto."));
        }
        let settings = self.companion_settings();
        let model = settings.model.unwrap_or(ModelRef::Local { path: None });
        let conversation_id = self.companion_conversation()?;
        let sampling = self.preset(&self.target(&model)?.preset_key())?.sampling;
        let system_prompt = self.companion_system_prompt()?;
        self.send_message(
            conversation_id,
            text,
            &[],
            &sampling,
            &system_prompt,
            &model,
            on_event,
        )
        .await
    }

    /// Ferma la risposta e la lettura del companion.
    pub fn companion_stop(&self) {
        if let Some(id) = self.companion_settings().conversation_id {
            self.stop_conversation(id);
        }
        self.stop_reading();
    }

    // ── La voce ─────────────────────────────────────────────────────────

    /// Legge la risposta del companion mentre arriva, con la voce del
    /// personaggio; senza una voce sua, con quella scelta per la lingua.
    pub fn companion_speak(&self, markdown: &str, done: bool) -> Result<()> {
        let fixed = self.companion_voice()?;
        self.speak_with(COMPANION_SPEECH_KEY, markdown, done, fixed)
    }

    fn companion_voice(&self) -> Result<Option<(SynthVoice, f32)>> {
        let id = self.active_companion();
        let dir = self.companions_dir();
        let manifest = companion::manifest(&dir, &id)?;
        let Some(PackVoice { source, rate }) = manifest.voice else {
            return Ok(None);
        };
        let rate = rate.unwrap_or_else(|| self.voice_settings().rate);
        let synth = match source {
            VoiceSource::App { voice } => self.resolve_voice(&voice)?,
            VoiceSource::Piper {
                model,
                tokens,
                espeak_data,
            } => {
                if !voice::sherpa_installed(&self.data_dir) {
                    return Err(Error::msg(
                        "sherpa-onnx non è installato: installalo da Impostazioni → Voce.",
                    ));
                }
                let package = companion::package_dir(&dir, &id)?;
                let model = package.join(&model);
                if !companion::has_sherpa_metadata(&model) {
                    return Err(Error::msg(
                        "La voce del personaggio non è nel formato di sherpa-onnx (mancano i metadati del modello): convertila con lo script di sherpa-onnx per le voci Piper.",
                    ));
                }
                let data_dir = match espeak_data {
                    Some(data) => package.join(data),
                    None => PIPER_VOICES
                        .iter()
                        .find_map(|v| voice::piper_files(&self.data_dir, v.id))
                        .map(|files| files.data_dir)
                        .ok_or_else(|| {
                            Error::msg(
                                "La voce del personaggio ha bisogno dei dati di espeak-ng: scarica una voce Piper in Impostazioni → Voce, oppure mettili nel personaggio.",
                            )
                        })?,
                };
                SynthVoice::Piper {
                    lib_dir: voice::sherpa_lib_dir(&self.data_dir),
                    files: sherpa::PiperFiles {
                        model,
                        tokens: package.join(&tokens),
                        data_dir,
                    },
                    noise: (0.667, 0.8),
                }
            }
        };
        Ok(Some((synth, rate)))
    }

    pub fn companion_avatar(&self, id: &str) -> Result<AvatarImages> {
        companion::avatar_images(&self.companions_dir(), id)
    }
}
