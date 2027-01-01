//! Il companion sul desktop (ADR 0033): impostazioni e personaggi.

use std::collections::BTreeMap;

use crate::chat::ChatEvent;
use crate::companion::{
    self, AvatarData, CompanionInfo, CompanionText, ImageSlot, ImportOutcome, Manifest, PackVoice,
    VoiceSource,
};
use crate::voice::{self, SynthVoice, sherpa};
use crate::vrm::VrmInfo;

pub use super::companion_initiative::InitiativeSettings;
pub use super::companion_screen::ScreenSettings;
use crate::*;

/// La chiave delle letture del companion: la sua finestra riconosce le sue.
pub const COMPANION_SPEECH_KEY: &str = "companion";

const SETTING_COMPANION: &str = "companion";
/// La memoria del personaggio in un pacchetto esportato con lei.
const MEMORY_FILE: &str = "memories.json";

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

/// Altezza e larghezza di un personaggio, rispetto alla sua grandezza normale
/// (1 = normale); si moltiplicano per la grandezza generale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSize {
    pub width: f32,
    pub height: f32,
}

impl Default for CharacterSize {
    fn default() -> Self {
        Self {
            width: 1.0,
            height: 1.0,
        }
    }
}

/// I limiti di altezza e larghezza di un personaggio.
pub const CHARACTER_SIZE_RANGE: std::ops::RangeInclusive<f32> = 0.5..=3.0;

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
    /// La vista dello schermo (fase 3).
    pub screen: ScreenSettings,
    /// Fino a quando la vista è in pausa (secondi Unix); la cambiano solo
    /// [`Core::pause_screen`] e [`Core::resume_screen`].
    pub screen_paused_until: Option<i64>,
    /// Quando e di che cosa parla da solo (fase 4).
    pub initiative: InitiativeSettings,
    /// "Non disturbare" a mano fino a (secondi Unix); lo cambia solo
    /// [`Core::set_companion_quiet`].
    pub quiet_until: Option<i64>,
    /// "Non ora" sotto un intervento spontaneo: zitto fino a (secondi Unix).
    pub muted_until: Option<i64>,
    /// La scorciatoia della modalità fantasma (trasparente ai clic); vuota = nessuna.
    pub ghost_shortcut: String,
    /// Personaggio → altezza e larghezza scelte con «Modifica altezza»; la
    /// cambia solo [`Core::set_character_size`].
    pub sizes: BTreeMap<String, CharacterSize>,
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
            screen: ScreenSettings::default(),
            screen_paused_until: None,
            initiative: InitiativeSettings::default(),
            quiet_until: None,
            muted_until: None,
            ghost_shortcut: String::new(),
            sizes: BTreeMap::new(),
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

    pub(crate) fn write_companion_settings(&self, settings: &CompanionSettings) -> Result<()> {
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
        if settings.shortcut.chars().count() > 40 || settings.ghost_shortcut.chars().count() > 40 {
            return Err(Error::msg("Scorciatoia non valida."));
        }
        if !settings.ghost_shortcut.is_empty() && settings.ghost_shortcut == settings.shortcut {
            return Err(Error::msg(
                "La modalità fantasma ha bisogno di una scorciatoia diversa da quella per parlare.",
            ));
        }
        companion::manifest(&self.companions_dir(), &settings.character)?;
        let screen = settings.screen.validated()?;
        let initiative = settings.initiative.validated()?;
        let current = self.companion_settings();
        let saved = CompanionSettings {
            position: current.position,
            reviewed: current.reviewed,
            conversation_id: current.conversation_id,
            screen_paused_until: current.screen_paused_until,
            quiet_until: current.quiet_until,
            muted_until: current.muted_until,
            sizes: current.sizes,
            screen,
            initiative,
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

    /// Altezza e larghezza di un personaggio; `None` le rimette normali.
    pub fn set_character_size(
        &self,
        id: &str,
        size: Option<CharacterSize>,
    ) -> Result<CompanionSettings> {
        companion::manifest(&self.companions_dir(), id)?;
        let mut settings = self.companion_settings();
        match size {
            Some(size)
                if !CHARACTER_SIZE_RANGE.contains(&size.width)
                    || !CHARACTER_SIZE_RANGE.contains(&size.height) =>
            {
                return Err(Error::msg(
                    "Altezza e larghezza del personaggio vanno dal 50% al 300%.",
                ));
            }
            Some(size) if size != CharacterSize::default() => {
                settings.sizes.insert(id.to_string(), size);
            }
            _ => {
                settings.sizes.remove(id);
            }
        }
        self.write_companion_settings(&settings)?;
        Ok(settings)
    }

    /// Altezza e larghezza del personaggio in uso.
    pub fn active_character_size(&self) -> CharacterSize {
        let id = self.active_companion();
        self.companion_settings()
            .sizes
            .get(&id)
            .copied()
            .unwrap_or_default()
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
            self.take_package_memory(&info.id);
            log::info(format!("companion importato: {}", info.id));
        }
        Ok(outcome)
    }

    /// Esporta il personaggio; con `with_memory` anche la sua memoria (ADR
    /// 0036), che di base resta all'utente.
    pub fn export_companion(&self, id: &str, dest: &Path, with_memory: bool) -> Result<()> {
        let mut extra = Vec::new();
        if with_memory {
            let texts: Vec<String> = self
                .store()
                .memories(&memory::character_scope(id))?
                .into_iter()
                .rev()
                .map(|m| m.text)
                .collect();
            extra.push((MEMORY_FILE, serde_json::to_vec_pretty(&texts)?));
        }
        companion::export(&self.companions_dir(), id, dest, &extra)
    }

    /// Un pacchetto con la memoria del personaggio: i ricordi entrano nella
    /// sua memoria e il file si toglie.
    fn take_package_memory(&self, id: &str) {
        let Ok(dir) = companion::package_dir(&self.companions_dir(), id) else {
            return;
        };
        let path = dir.join(MEMORY_FILE);
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let texts: Vec<String> = match serde_json::from_slice(&bytes) {
            Ok(texts) => texts,
            Err(e) => {
                log::error(format!("memoria del personaggio {id} non letta: {e}"));
                return;
            }
        };
        let scope = memory::character_scope(id);
        let store = self.store();
        let mut saved = 0;
        for text in texts.iter().take(memory::MAX_CHARACTER) {
            if store.add_memory(&scope, text, "import").is_ok() {
                saved += 1;
            }
        }
        log::info(format!("personaggio {id}: {saved} ricordi importati"));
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
        settings
            .reviewed
            .insert(id.to_string(), companion::character_hash(manifest));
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
        // La sua memoria se ne va con lui (ADR 0036).
        self.store().clear_memories(&memory::character_scope(id))?;
        let mut settings = self.companion_settings();
        settings.reviewed.remove(id);
        settings.sizes.remove(id);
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

    /// Le informazioni scritte nel modello VRM di un personaggio.
    pub fn companion_vrm_info(&self, id: &str) -> Result<VrmInfo> {
        companion::vrm_info(&self.companions_dir(), id)
    }

    /// Il modello VRM intero, per la finestra del companion.
    pub fn companion_vrm_bytes(&self, id: &str) -> Result<Vec<u8>> {
        companion::vrm_bytes(&self.companions_dir(), id)
    }

    pub fn set_companion_vrm(&self, id: &str, model: &Path) -> Result<Manifest> {
        companion::set_vrm(&self.companions_dir(), id, model)
    }

    pub fn set_companion_vrm_emotion(
        &self,
        id: &str,
        emotion: &str,
        expression: Option<&str>,
    ) -> Result<Manifest> {
        companion::set_vrm_emotion(&self.companions_dir(), id, emotion, expression)
    }

    /// Il personaggio in uso ha un modello VRM: la sua finestra è più alta.
    pub fn companion_is_vrm(&self) -> bool {
        companion::is_vrm(&self.companions_dir(), &self.active_companion())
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

    pub(crate) fn english_interface(&self) -> bool {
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
            self.companion_settings().screen.enabled,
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
        // Se il companion punta a un modello locale specifico della libreria e
        // non è ancora in memoria, lo carica automaticamente con il suo preset.
        if let ModelRef::Local {
            path: Some(ref path),
        } = model
            && self.engine_for(path).is_none()
        {
            let params = self.preset(path)?.load;
            let replace_others = !self.preferences().multi_model;
            self.load_model_with(
                path,
                &params,
                LoadOptions {
                    replace_others,
                    ..LoadOptions::default()
                },
            )
            .await?;
        }
        let conversation_id = self.companion_conversation()?;
        let sampling = self.preset(&self.target(&model)?.preset_key())?.sampling;
        // Il prompt del personaggio lo mette `send_with`, come per la Chat.
        self.send_message(conversation_id, text, &[], &sampling, "", &model, on_event)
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
        let fixed = self.companion_voice_for(&self.active_companion())?;
        self.speak_with(COMPANION_SPEECH_KEY, markdown, done, fixed)
    }

    /// Fa sentire una frase di prova con la voce di un personaggio specifico.
    pub fn preview_companion_voice(&self, id: &str, text: &str) -> Result<()> {
        let fixed = self.companion_voice_for(id)?;
        let sample = if text.trim().is_empty() {
            if self.english_interface() {
                "Hello! This is my voice."
            } else {
                "Ciao! Questa è la mia voce."
            }
        } else {
            text
        };
        self.stop_reading();
        self.speak_with("anteprima", sample, true, fixed)
    }

    /// Imposta (o riporta a automatica con `None`) la voce del personaggio.
    pub fn set_companion_voice(
        &self,
        id: &str,
        voice: Option<PackVoice>,
    ) -> Result<companion::Manifest> {
        companion::set_voice(&self.companions_dir(), id, voice)
    }

    /// Importa un file audio (WAV, MP3, M4A, FLAC, OGG, …) come voce campionata
    /// inclusa nel pacchetto del personaggio.
    pub async fn set_companion_voice_sample_file(
        &self,
        id: &str,
        audio_path: &str,
        rate: Option<f32>,
    ) -> Result<companion::Manifest> {
        let dir = self.companions_dir();
        let package = companion::package_dir(&dir, id)?;
        let src = PathBuf::from(audio_path.trim());
        if !src.is_file() {
            return Err(Error::msg("Il file audio scelto non esiste."));
        }
        let dest = package.join("voice-sample.wav");
        tokio::task::spawn_blocking(move || super::voice::import_audio_sample_to(&src, &dest))
            .await
            .map_err(|e| Error::msg(e.to_string()))??;
        companion::set_voice(
            &dir,
            id,
            Some(PackVoice {
                source: VoiceSource::Sample {
                    audio: "voice-sample.wav".into(),
                },
                rate,
            }),
        )
    }

    /// Ferma la registrazione vocale dal microfono e salva il campione
    /// direttamente nel pacchetto del personaggio.
    pub async fn stop_voice_sample_for_companion(
        &self,
        id: &str,
        rate: Option<f32>,
    ) -> Result<companion::Manifest> {
        let dir = self.companions_dir();
        let package = companion::package_dir(&dir, id)?;
        let dest = package.join("voice-sample.wav");
        self.finish_voice_sample_to(&dest).await?;
        companion::set_voice(
            &dir,
            id,
            Some(PackVoice {
                source: VoiceSource::Sample {
                    audio: "voice-sample.wav".into(),
                },
                rate,
            }),
        )
    }

    /// Importa un modello Piper `.onnx` (con il suo `.onnx.json` o `tokens.txt`)
    /// direttamente dentro il pacchetto del personaggio.
    pub async fn set_companion_voice_piper(
        &self,
        id: &str,
        onnx_path: &str,
        rate: Option<f32>,
    ) -> Result<companion::Manifest> {
        let dir = self.companions_dir();
        let package = companion::package_dir(&dir, id)?;
        let src = PathBuf::from(onnx_path.trim());
        if !src.is_file()
            || !src
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        {
            return Err(Error::msg("Scegli un file modello Piper .onnx."));
        }
        let voice_dir = package.join("voice");
        let (rel_model, rel_tokens, rel_espeak) = tokio::task::spawn_blocking(move || -> Result<_> {
            if voice_dir.is_dir() {
                let _ = std::fs::remove_dir_all(&voice_dir);
            }
            let json_beside = PathBuf::from(format!("{}.json", src.display()));
            let json_stem = src.with_extension("json");
            let json_src = if json_beside.is_file() {
                Some(json_beside)
            } else if json_stem.is_file() {
                Some(json_stem)
            } else {
                None
            };
            let fname = src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("model.onnx")
                .to_string();
            if let Some(json) = json_src {
                sherpa::import_piper_onnx(&src, &json, &voice_dir)?;
            } else {
                let tokens = src
                    .parent()
                    .map(|p| p.join("tokens.txt"))
                    .filter(|p| p.is_file())
                    .ok_or_else(|| {
                        Error::msg(
                            "Accanto al file .onnx manca il file .onnx.json (Piper) o tokens.txt (sherpa-onnx).",
                        )
                    })?;
                if !companion::has_sherpa_metadata(&src) {
                    return Err(Error::msg(
                        "Il file .onnx non ha i metadati di sherpa-onnx e manca il file .onnx.json per aggiungerli.",
                    ));
                }
                std::fs::create_dir_all(&voice_dir)?;
                std::fs::copy(&src, voice_dir.join(&fname))?;
                std::fs::copy(&tokens, voice_dir.join("tokens.txt"))?;
            }
            let espeak = if let Some(src_espeak) = src
                .parent()
                .map(|p| p.join("espeak-ng-data"))
                .filter(|p| p.is_dir())
            {
                const MAX_ESPEAK_BYTES: u64 = 64 * 1024 * 1024;
                fn copy_all(s: &Path, d: &Path, depth: u8, bytes: &mut u64) -> Result<()> {
                    if depth > 16 {
                        return Err(Error::msg("Struttura di espeak-ng-data troppo profonda."));
                    }
                    std::fs::create_dir_all(d)?;
                    for e in std::fs::read_dir(s)? {
                        let e = e?;
                        let ft = e.file_type()?;
                        if ft.is_symlink() {
                            continue;
                        }
                        let t = d.join(e.file_name());
                        if ft.is_dir() {
                            copy_all(&e.path(), &t, depth + 1, bytes)?;
                        } else if ft.is_file() {
                            *bytes = bytes.saturating_add(e.metadata()?.len());
                            if *bytes > MAX_ESPEAK_BYTES {
                                return Err(Error::msg(
                                    "La cartella espeak-ng-data supera il limite di 64 MB.",
                                ));
                            }
                            std::fs::copy(e.path(), t)?;
                        }
                    }
                    Ok(())
                }
                let mut copied = 0u64;
                copy_all(
                    &src_espeak,
                    &voice_dir.join("espeak-ng-data"),
                    0,
                    &mut copied,
                )?;
                Some("voice/espeak-ng-data".to_string())
            } else {
                None
            };
            Ok((
                format!("voice/{fname}"),
                "voice/tokens.txt".to_string(),
                espeak,
            ))
        })
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
        companion::set_voice(
            &dir,
            id,
            Some(PackVoice {
                source: VoiceSource::Piper {
                    model: rel_model,
                    tokens: rel_tokens,
                    espeak_data: rel_espeak,
                },
                rate,
            }),
        )
    }

    fn companion_voice_for(&self, id: &str) -> Result<Option<(SynthVoice, f32)>> {
        let dir = self.companions_dir();
        let manifest = companion::manifest(&dir, id)?;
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
                let package = companion::package_dir(&dir, id)?;
                let model = package.join(&model);
                if !companion::has_sherpa_metadata(&model) {
                    return Err(Error::msg(
                        "La voce del personaggio non è nel formato di sherpa-onnx (mancano i metadati del modello): convertila con lo script di sherpa-onnx per le voci Piper.",
                    ));
                }
                let data_dir = match espeak_data {
                    Some(data) => package.join(data),
                    None => voice::any_espeak_data(&self.data_dir).ok_or_else(|| {
                        Error::msg(
                            "La voce del personaggio ha bisogno dei dati di espeak-ng: scarica una voce Piper in Impostazioni → Voce, oppure mettili nel personaggio.",
                        )
                    })?,
                };
                SynthVoice::Sherpa {
                    lib_dir: voice::sherpa_lib_dir(&self.data_dir),
                    files: Box::new(sherpa::TtsModelFiles::Vits(sherpa::PiperFiles {
                        model,
                        tokens: package.join(&tokens),
                        data_dir,
                    })),
                    noise: (0.667, 0.8),
                    speaker_id: 0,
                    reference_wav: None,
                }
            }
            VoiceSource::Sample { audio } => {
                let package = companion::package_dir(&dir, id)?;
                self.resolve_sample_wav(&package.join(audio))?
            }
        };
        Ok(Some((synth, rate)))
    }

    // ── La scheda del personaggio (fase 4, punto E) ─────────────────────

    /// Il prompt di sistema che uscirebbe da questi testi (anteprima nella
    /// pagina, prima di salvare).
    pub fn companion_prompt_preview(&self, id: &str, text: &CompanionText) -> Result<String> {
        let mut manifest = companion::manifest(&self.companions_dir(), id)?;
        manifest.name = text.name.trim().to_string();
        manifest.personality = text.personality.trim().to_string();
        manifest.profile = text.profile.clone().map(companion::Profile::normalized);
        Ok(companion::system_prompt(
            &manifest,
            true,
            self.english_interface(),
            self.companion_settings().screen.enabled,
        ))
    }

    /// Una domanda al modello del companion fuori dalla sua conversazione:
    /// per provare una scheda e per riempirla. Il costo cloud rispetta il
    /// limite di spesa ma non si conta nei messaggi.
    async fn companion_one_shot(
        &self,
        system: &str,
        user: &str,
        max_tokens: u32,
    ) -> Result<String> {
        let settings = self.companion_settings();
        let model = settings.model.unwrap_or(ModelRef::Local { path: None });
        let target = self.target(&model)?;
        let sampling = SamplingParams {
            temperature: 0.8,
            max_tokens: Some(max_tokens),
            ..Default::default()
        };
        let messages = vec![ChatMessage::new("user", user)];
        let cancel = Arc::new(Notify::new());
        let outcome = match &target {
            Target::Local(loaded) => {
                let mut all = vec![ChatMessage::new("system", system)];
                all.extend(messages);
                let mut body = chat::request_body(&all, &[], &sampling, None, chat::Flavor::Llama);
                body["chat_template_kwargs"] = serde_json::json!({ "enable_thinking": false });
                let url = format!("http://127.0.0.1:{}/v1/chat/completions", loaded.port);
                let outcome = chat::stream_chat(
                    &self.http,
                    &url,
                    Some(&loaded.api_key),
                    &body,
                    cancel,
                    |_| {},
                )
                .await?;
                self.touch_local_model(&loaded.model_path);
                outcome
            }
            Target::Cloud(provider, key, id) => {
                self.check_spend(self.companion_conversation()?)?;
                providers::stream(
                    &self.cloud_http,
                    provider,
                    key,
                    id,
                    &messages,
                    &[],
                    system,
                    &sampling,
                    cancel,
                    |_| {},
                )
                .await?
            }
        };
        let text = outcome.text.trim().to_string();
        if text.is_empty() {
            return Err(Error::msg("Il modello non ha risposto."));
        }
        Ok(text)
    }

    /// «Prova»: una domanda di esempio al modello scelto con la scheda non
    /// ancora salvata, senza toccare la conversazione del companion.
    pub async fn companion_try(
        &self,
        id: &str,
        text: &CompanionText,
        question: &str,
    ) -> Result<String> {
        let system = self.companion_prompt_preview(id, text)?;
        let question = match question.trim() {
            "" if self.english_interface() => "Hi! Tell me something about yourself.",
            "" => "Ciao! Raccontami qualcosa di te.",
            q => q,
        };
        self.companion_one_shot(&system, question, 400).await
    }

    /// «Riempi da una descrizione»: il modello compila la scheda da due righe.
    /// Il risultato si rilegge nella pagina prima di salvarlo.
    pub async fn companion_fill_profile(&self, description: &str) -> Result<companion::Profile> {
        let description = description.trim();
        if description.is_empty() {
            return Err(Error::msg("Scrivi due righe sul personaggio."));
        }
        if description.chars().count() > 2000 {
            return Err(Error::msg(
                "La descrizione è troppo lunga: al massimo 2000 caratteri.",
            ));
        }
        let system = crate::companion_profile::fill_prompt(self.english_interface());
        let reply = self.companion_one_shot(&system, description, 1500).await?;
        crate::companion_profile::parse_filled(&reply)
    }

    pub fn companion_avatar(&self, id: &str) -> Result<AvatarData> {
        companion::avatar(&self.companions_dir(), id)
    }
}
