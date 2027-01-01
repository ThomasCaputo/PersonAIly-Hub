//! Guscio dell'app desktop: crea la finestra e inoltra i comandi al nucleo.
//! Qui non va logica propria: sta tutta in `app-core`.
//!
//! Il nucleo vive finché vive il processo, non la finestra: chiudendola,
//! l'interfaccia si distrugge (e libera la sua memoria) mentre il nucleo resta
//! attivo nell'area di notifica, con il modello caricato, gli agenti al lavoro
//! e l'API locale per VS Code ([ADR 0013](../../../../docs/adr/0013-nucleo-in-area-di-notifica.md)).

mod companion;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use app_core::DownloadState;
use app_core::agents::{Agent, AgentSession, LiveState};
use app_core::chat::ChatEvent;
use app_core::diffusion::SdVariant;
use app_core::hub::{HubFile, HubRepo};
use app_core::instance::InstanceKind;
use app_core::local::install::{Phase, Progress, Variant};
use app_core::local::runtime::InstalledEngine;
use app_core::local::runtime::LoadedModel;
use app_core::local::{LoadParams, Preset, SamplingParams};
use app_core::mcp::{McpServerConfig, McpToolInfo};
use app_core::mcp_oauth::{LoginStart, OAuthStatus};
use app_core::media::{
    CloudMediaModel, ImageRequest, MediaActivity, MediaItem, MediaSettings, MediaStatus, SdUpdate,
    UserModelKind,
};
use app_core::models::ModelInfo;
use app_core::named_presets::NamedPreset;
use app_core::providers::Provider;
use app_core::schedules::{Schedule, ScheduleEvent, ScheduleOutcome};
use app_core::skills::{ImportOutcome, Skill, SkillDraft};
use app_core::store::{ActionRecord, Conversation, Message};
use app_core::tools::ToolSettings;
use app_core::transcription::{TranscriptionActivity, TranscriptionSettings, TranscriptionStatus};
use app_core::voice::{VoiceRef, VoiceSettings, VoiceStatus};
use app_core::whisper::WhisperVariant;
use app_core::{
    Approval, ConversationSetup, Core, EngineStatus, EngineUpdate, LoadCheck, ModelRef,
    Preferences, ProviderInfo, RuntimeStatus, SecuritySettings, SendOutcome, SpendLimits, Spending,
};
use app_server::ApiHandle;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewWindowBuilder};

const MAIN_WINDOW: &str = "main";
/// Argomento con cui Windows avvia l'app all'accesso ("Avvia con Windows"):
/// parte nell'area di notifica, senza finestra (ADR 0028).
const TRAY_ARG: &str = "--tray";
const TRAY_ID: &str = "main";

/// Come si sta chiudendo l'app.
#[derive(Default)]
struct Lifecycle {
    /// L'icona nell'area di notifica c'è: si può chiudere la finestra senza
    /// perdere il modo di riaprirla.
    tray: AtomicBool,
    /// L'utente ha scelto "Esci": il processo deve finire davvero.
    quitting: AtomicBool,
}

type CoreState<'a> = State<'a, Arc<Core>>;

/// L'API locale avviata dall'app (VS-1), oppure il motivo per cui non è partita.
#[derive(Default)]
struct LocalApi {
    handle: tokio::sync::Mutex<Option<ApiHandle>>,
    error: Mutex<Option<String>>,
}

type ApiState<'a> = State<'a, Arc<LocalApi>>;
type CmdResult<T> = Result<T, String>;

/// Ogni errore mostrato all'interfaccia finisce anche nel registro
/// diagnostico, così una segnalazione dice che cosa è successo.
fn text(e: impl std::fmt::Display) -> String {
    let message = e.to_string();
    app_core::log::warn(&message);
    message
}

/// Esegue fuori dal thread dell'interfaccia un'operazione che legge il disco.
async fn blocking<T: Send + 'static>(
    core: &Arc<Core>,
    f: impl FnOnce(&Core) -> app_core::error::Result<T> + Send + 'static,
) -> CmdResult<T> {
    let core = core.clone();
    tauri::async_runtime::spawn_blocking(move || f(&core))
        .await
        .map_err(text)?
        .map_err(text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CoreInfo {
    version: &'static str,
    schema_version: i64,
}

#[tauri::command(async)]
fn core_info(core: CoreState<'_>) -> CmdResult<CoreInfo> {
    Ok(CoreInfo {
        version: app_core::version(),
        schema_version: core.schema_version().map_err(text)?,
    })
}

// ── Motore llama.cpp ────────────────────────────────────────────────────

#[tauri::command]
async fn engine_status(core: CoreState<'_>) -> CmdResult<EngineStatus> {
    Ok(core.engine_status().await)
}

#[tauri::command(async)]
fn set_engine_variant(core: CoreState<'_>, variant: Variant) -> CmdResult<()> {
    core.set_engine_variant(variant).map_err(text)
}

#[tauri::command]
async fn remove_engine(core: CoreState<'_>, dir_name: String) -> CmdResult<Vec<InstalledEngine>> {
    core.remove_engine(&dir_name).await.map_err(text)?;
    Ok(core.engine_status().await.engines)
}

#[tauri::command]
async fn install_engine(
    core: CoreState<'_>,
    variant: Variant,
    on_progress: Channel<Progress>,
) -> CmdResult<()> {
    // Un aggiornamento per ogni pacchetto di rete sarebbero migliaia di
    // messaggi al secondo: se ne manda uno ogni mezzo punto percentuale.
    let mut last_sent = 0;
    core.install_engine(variant, |progress| {
        let step = progress.total_bytes / 200;
        if progress.phase != Phase::Download || progress.done_bytes >= last_sent + step {
            last_sent = progress.done_bytes;
            let _ = on_progress.send(progress);
        }
    })
    .await
    .map_err(text)
}

#[tauri::command]
async fn check_engine_update(core: CoreState<'_>, force: bool) -> CmdResult<EngineUpdate> {
    core.check_engine_update(force).await.map_err(text)
}

#[tauri::command]
async fn install_engine_update(
    core: CoreState<'_>,
    on_progress: Channel<Progress>,
) -> CmdResult<String> {
    // Come in `install_engine`: un messaggio ogni mezzo punto percentuale.
    let mut last_sent = 0;
    core.install_engine_update(|progress| {
        let step = progress.total_bytes / 200;
        if progress.phase != Phase::Download || progress.done_bytes >= last_sent + step {
            last_sent = progress.done_bytes;
            let _ = on_progress.send(progress);
        }
    })
    .await
    .map_err(text)
}

// ── Modelli ─────────────────────────────────────────────────────────────

#[tauri::command(async)]
fn model_folders(core: CoreState<'_>) -> CmdResult<Vec<String>> {
    core.model_folders().map_err(text)
}

#[tauri::command(async)]
fn set_model_folders(core: CoreState<'_>, folders: Vec<String>) -> CmdResult<()> {
    core.set_model_folders(&folders).map_err(text)
}

#[tauri::command]
async fn list_models(core: CoreState<'_>) -> CmdResult<Vec<ModelInfo>> {
    blocking(&core, |core| core.list_models()).await
}

#[tauri::command]
async fn orphan_support_files(
    core: CoreState<'_>,
) -> CmdResult<Vec<app_core::models::SupportFile>> {
    blocking(&core, |core| core.orphan_support_files()).await
}

#[tauri::command(async)]
fn get_preset(core: CoreState<'_>, model_path: String) -> CmdResult<Preset> {
    core.preset(&model_path).map_err(text)
}

#[tauri::command(async)]
fn save_preset(core: CoreState<'_>, model_path: String, preset: Preset) -> CmdResult<()> {
    core.save_preset(&model_path, &preset).map_err(text)
}

#[tauri::command]
async fn check_load(
    core: CoreState<'_>,
    model_path: String,
    params: LoadParams,
) -> CmdResult<LoadCheck> {
    blocking(&core, move |core| Ok(core.check_load(&model_path, &params))).await
}

#[tauri::command]
async fn load_model(
    core: CoreState<'_>,
    model_path: String,
    params: LoadParams,
    force: bool,
    replace: Option<bool>,
) -> CmdResult<LoadedModel> {
    core.load_model_with(
        &model_path,
        &params,
        app_core::LoadOptions {
            force,
            replace_others: replace.unwrap_or(false),
            make_primary: true,
        },
    )
    .await
    .map_err(text)
}

/// Scarica un modello, o tutti senza `model_path`.
#[tauri::command]
async fn unload_model(core: CoreState<'_>, model_path: Option<String>) -> CmdResult<()> {
    match model_path {
        Some(path) => core.unload_local(&path).await,
        None => core.unload_model().await,
    }
    Ok(())
}

#[tauri::command(async)]
fn set_primary_model(core: CoreState<'_>, model_path: String) -> CmdResult<()> {
    core.set_primary_model(&model_path).map_err(text)
}

#[tauri::command]
async fn runtime_status(core: CoreState<'_>) -> CmdResult<RuntimeStatus> {
    Ok(core.status().await)
}

// ── Conversazioni ───────────────────────────────────────────────────────

#[tauri::command(async)]
fn list_conversations(core: CoreState<'_>, query: String) -> CmdResult<Vec<Conversation>> {
    core.list_conversations(&query).map_err(text)
}

#[tauri::command(async)]
fn create_conversation(core: CoreState<'_>) -> CmdResult<Conversation> {
    core.create_conversation().map_err(text)
}

#[tauri::command(async)]
fn create_temporary_conversation(core: CoreState<'_>) -> CmdResult<Conversation> {
    core.create_temporary_conversation().map_err(text)
}

#[tauri::command(async)]
fn keep_conversation(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.keep_conversation(id).map_err(text)
}

#[tauri::command(async)]
fn rename_conversation(core: CoreState<'_>, id: i64, title: String) -> CmdResult<()> {
    core.rename_conversation(id, &title).map_err(text)
}

#[tauri::command(async)]
fn delete_conversation(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_conversation(id).map_err(text)
}

#[tauri::command(async)]
fn get_messages(core: CoreState<'_>, conversation_id: i64) -> CmdResult<Vec<Message>> {
    core.messages_for_display(conversation_id).map_err(text)
}

/// Pezzi di risposta inviati all'interfaccia mentre il modello genera.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub(crate) enum StreamEvent {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    /// Nuovi messaggi in archivio: l'interfaccia li rilegge.
    Saved,
    /// Uno strumento aspetta la conferma dell'utente.
    ToolRequest {
        id: String,
        name: String,
        summary: String,
        arguments: serde_json::Value,
    },
    /// Il modello cloud ha dato errore: risponde un modello di riserva.
    ModelSwitch {
        from: String,
        to: String,
        reason: String,
    },
    /// Uno strumento ha creato o modificato un'immagine in galleria (ADR 0040).
    Media {
        id: i64,
    },
}

impl From<ChatEvent> for StreamEvent {
    fn from(event: ChatEvent) -> Self {
        match event {
            ChatEvent::Text(text) => StreamEvent::Text { text },
            ChatEvent::Reasoning(text) => StreamEvent::Reasoning { text },
            ChatEvent::Saved => StreamEvent::Saved,
            ChatEvent::ToolRequest {
                id,
                name,
                summary,
                arguments,
            } => StreamEvent::ToolRequest {
                id,
                name,
                summary,
                arguments,
            },
            ChatEvent::ModelSwitch { from, to, reason } => {
                StreamEvent::ModelSwitch { from, to, reason }
            }
            ChatEvent::Media { id } => StreamEvent::Media { id },
        }
    }
}

/// Inoltra all'interfaccia gli eventi di una risposta in arrivo.
fn stream_to(channel: Channel<StreamEvent>) -> impl FnMut(ChatEvent) {
    move |event| {
        // Se la finestra è stata chiusa non c'è più nessuno ad ascoltare: la
        // risposta continua e finisce comunque nell'archivio.
        let _ = channel.send(StreamEvent::from(event));
    }
}

/// Tauri passa ogni parametro a parte: raggrupparli complicherebbe l'interfaccia.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn send_message(
    core: CoreState<'_>,
    conversation_id: i64,
    text: String,
    attachments: Vec<String>,
    sampling: SamplingParams,
    system_prompt: String,
    model: ModelRef,
    on_event: Channel<StreamEvent>,
) -> CmdResult<SendOutcome> {
    core.send_message(
        conversation_id,
        &text,
        &attachments,
        &sampling,
        &system_prompt,
        &model,
        stream_to(on_event),
    )
    .await
    .map_err(self::text)
}

/// Modifica (con `text`) o ripete un messaggio dell'utente e rigenera la
/// risposta; i messaggi successivi si cancellano.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn resend_message(
    core: CoreState<'_>,
    conversation_id: i64,
    message_id: i64,
    text: Option<String>,
    sampling: SamplingParams,
    system_prompt: String,
    model: ModelRef,
    on_event: Channel<StreamEvent>,
) -> CmdResult<SendOutcome> {
    core.resend_message(
        conversation_id,
        message_id,
        text.as_deref(),
        &sampling,
        &system_prompt,
        &model,
        stream_to(on_event),
    )
    .await
    .map_err(self::text)
}

/// `path` arriva dalla finestra "Salva con nome" del sistema.
#[tauri::command]
async fn export_conversation(
    core: CoreState<'_>,
    conversation_id: i64,
    path: String,
    lang: String,
) -> CmdResult<()> {
    blocking(&core, move |core| {
        core.export_conversation(conversation_id, std::path::Path::new(&path), &lang)
    })
    .await
}

/// Ramifica in una conversazione nuova, fino a `message_id` compreso.
#[tauri::command]
async fn fork_conversation(
    core: CoreState<'_>,
    conversation_id: i64,
    message_id: i64,
    title: String,
) -> CmdResult<Conversation> {
    blocking(&core, move |core| {
        core.fork_conversation(conversation_id, message_id, &title)
    })
    .await
}

/// Mostra il ramo della conversazione che passa per `message_id`.
#[tauri::command]
async fn switch_branch(
    core: CoreState<'_>,
    conversation_id: i64,
    message_id: i64,
) -> CmdResult<()> {
    blocking(&core, move |core| {
        core.switch_branch(conversation_id, message_id)
    })
    .await
}

// ── Strumenti e permessi ────────────────────────────────────────────────

#[tauri::command(async)]
fn granted_folders(core: CoreState<'_>) -> CmdResult<Vec<String>> {
    core.granted_folders().map_err(text)
}

/// Le cartelle arrivano dalla finestra `"Scegli cartella`" del sistema.
#[tauri::command(async)]
fn set_granted_folders(core: CoreState<'_>, folders: Vec<String>) -> CmdResult<()> {
    core.set_granted_folders(&folders).map_err(text)
}

#[tauri::command(async)]
fn tool_defaults(core: CoreState<'_>) -> CmdResult<ToolSettings> {
    core.tool_defaults().map_err(text)
}

#[tauri::command(async)]
fn set_tool_defaults(core: CoreState<'_>, settings: ToolSettings) -> CmdResult<()> {
    core.set_tool_defaults(&settings).map_err(text)
}

#[tauri::command(async)]
fn conversation_tools(core: CoreState<'_>, conversation_id: i64) -> CmdResult<ToolSettings> {
    core.conversation_tools(conversation_id).map_err(text)
}

#[tauri::command(async)]
fn set_conversation_tools(
    core: CoreState<'_>,
    conversation_id: i64,
    settings: ToolSettings,
) -> CmdResult<()> {
    core.set_conversation_tools(conversation_id, &settings)
        .map_err(text)
}

#[tauri::command(async)]
fn conversation_setup(core: CoreState<'_>, conversation_id: i64) -> CmdResult<ConversationSetup> {
    core.conversation_setup(conversation_id).map_err(text)
}

#[tauri::command(async)]
fn set_conversation_model(
    core: CoreState<'_>,
    conversation_id: i64,
    model: ModelRef,
) -> CmdResult<()> {
    core.set_conversation_model(conversation_id, &model)
        .map_err(text)
}

#[tauri::command(async)]
fn set_conversation_sampling(
    core: CoreState<'_>,
    conversation_id: i64,
    sampling: Option<SamplingParams>,
) -> CmdResult<()> {
    core.set_conversation_sampling(conversation_id, sampling.as_ref())
        .map_err(text)
}

#[tauri::command(async)]
fn set_conversation_system_prompt(
    core: CoreState<'_>,
    conversation_id: i64,
    prompt: String,
) -> CmdResult<()> {
    core.set_conversation_system_prompt(conversation_id, &prompt)
        .map_err(text)
}

/// Risposta dell'utente a una richiesta di conferma. Arriva solo da un clic
/// nell'interfaccia: il modello non ha modo di chiamare questo comando.
#[tauri::command]
fn answer_tool_request(core: CoreState<'_>, id: String, approval: Approval) {
    core.answer_tool_request(&id, approval);
}

#[tauri::command(async)]
fn list_actions(
    core: CoreState<'_>,
    limit: u32,
    session_id: Option<i64>,
) -> CmdResult<Vec<ActionRecord>> {
    core.actions(limit, session_id).map_err(text)
}

#[tauri::command(async)]
fn action_log_days(core: CoreState<'_>) -> CmdResult<u32> {
    core.action_log_days().map_err(text)
}

/// Restituisce quante voci sono state eliminate perché troppo vecchie.
#[tauri::command(async)]
fn set_action_log_days(core: CoreState<'_>, days: u32) -> CmdResult<usize> {
    core.set_action_log_days(days).map_err(text)
}

#[tauri::command(async)]
fn clear_actions(core: CoreState<'_>) -> CmdResult<usize> {
    core.clear_actions().map_err(text)
}

// ── Server MCP ──────────────────────────────────────────────────────────

#[tauri::command(async)]
fn list_mcp_servers(core: CoreState<'_>) -> CmdResult<Vec<McpServerConfig>> {
    core.mcp_servers().map_err(text)
}

#[tauri::command(async)]
fn save_mcp_server(core: CoreState<'_>, server: McpServerConfig) -> CmdResult<McpServerConfig> {
    core.save_mcp_server(server).map_err(text)
}

#[tauri::command(async)]
fn delete_mcp_server(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.delete_mcp_server(&id).map_err(text)
}

/// Avvia il server per un momento, solo per elencarne gli strumenti.
#[tauri::command]
async fn probe_mcp_server(
    core: CoreState<'_>,
    server: McpServerConfig,
) -> CmdResult<Vec<McpToolInfo>> {
    core.probe_mcp_server(&server).await.map_err(text)
}

// ── Plugin (ADR 0026) ───────────────────────────────────────────────────

#[tauri::command(async)]
fn list_plugins(core: CoreState<'_>) -> CmdResult<Vec<app_core::plugins::PluginRecord>> {
    core.list_plugins().map_err(text)
}

/// Importa un plugin da una cartella o da un `.zip`; senza `replace` non
/// sostituisce un plugin con lo stesso nome e lo dice.
#[tauri::command(async)]
fn import_plugin(
    core: CoreState<'_>,
    path: String,
    replace: bool,
) -> CmdResult<app_core::plugins::PluginInstall> {
    core.import_plugin(std::path::Path::new(&path), replace)
        .map_err(text)
}

#[tauri::command(async)]
fn uninstall_plugin(core: CoreState<'_>, name: String) -> CmdResult<()> {
    core.uninstall_plugin(&name).map_err(text)
}

#[tauri::command(async)]
fn plugin_commands(core: CoreState<'_>) -> CmdResult<Vec<app_core::PluginCommandInfo>> {
    core.plugin_commands().map_err(text)
}

#[tauri::command(async)]
fn plugin_command_text(
    core: CoreState<'_>,
    plugin: String,
    name: String,
    arguments: String,
) -> CmdResult<String> {
    core.plugin_command_text(&plugin, &name, &arguments)
        .map_err(text)
}

/// I prompt dei server MCP della conversazione, per i comandi `/` (ADR 0025).
#[tauri::command]
async fn conversation_prompts(
    core: CoreState<'_>,
    conversation_id: i64,
) -> CmdResult<Vec<app_core::mcp::McpPrompt>> {
    core.conversation_prompts(conversation_id)
        .await
        .map_err(text)
}

/// Il testo di un prompt, con gli argomenti scritti dall'utente.
#[tauri::command]
async fn conversation_prompt(
    core: CoreState<'_>,
    conversation_id: i64,
    server: usize,
    name: String,
    arguments: std::collections::HashMap<String, String>,
) -> CmdResult<String> {
    core.conversation_prompt(conversation_id, server, &name, &arguments)
        .await
        .map_err(text)
}

/// I valori suggeriti per un argomento di un prompt MCP, mentre lo si compila.
#[tauri::command]
async fn conversation_prompt_completion(
    core: CoreState<'_>,
    conversation_id: i64,
    server: usize,
    name: String,
    argument: String,
    value: String,
    context: std::collections::HashMap<String, String>,
) -> CmdResult<Vec<String>> {
    core.conversation_prompt_completion(conversation_id, server, &name, &argument, &value, &context)
        .await
        .map_err(text)
}

/// Prepara l'accesso OAuth a un server salvato: la pagina da aprire nel browser.
#[tauri::command]
async fn mcp_oauth_start(core: CoreState<'_>, id: String) -> CmdResult<LoginStart> {
    core.mcp_oauth_start(&id).await.map_err(text)
}

/// Aspetta che l'utente completi l'accesso nel browser.
#[tauri::command]
async fn mcp_oauth_finish(core: CoreState<'_>, id: String) -> CmdResult<OAuthStatus> {
    core.mcp_oauth_finish(&id).await.map_err(text)
}

#[tauri::command]
fn mcp_oauth_cancel(core: CoreState<'_>, id: String) {
    core.mcp_oauth_cancel(&id);
}

#[tauri::command(async)]
fn mcp_oauth_status(core: CoreState<'_>, id: String) -> CmdResult<OAuthStatus> {
    core.mcp_oauth_status(&id).map_err(text)
}

#[tauri::command(async)]
fn mcp_oauth_logout(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.mcp_oauth_logout(&id).map_err(text)
}

// ── Skill (ADR 0023) ────────────────────────────────────────────────────

#[tauri::command(async)]
fn list_skills(core: CoreState<'_>) -> CmdResult<Vec<Skill>> {
    core.list_skills().map_err(text)
}

/// Importa una cartella o un `.zip`; senza `replace` non sostituisce una skill
/// con lo stesso nome e lo dice.
#[tauri::command(async)]
fn import_skill(core: CoreState<'_>, path: String, replace: bool) -> CmdResult<ImportOutcome> {
    core.import_skill(std::path::Path::new(&path), replace)
        .map_err(text)
}

#[tauri::command(async)]
fn save_skill(
    core: CoreState<'_>,
    draft: SkillDraft,
    original: Option<String>,
) -> CmdResult<Skill> {
    core.save_skill(&draft, original.as_deref()).map_err(text)
}

#[tauri::command(async)]
fn set_skill_enabled(core: CoreState<'_>, name: String, enabled: bool) -> CmdResult<()> {
    core.set_skill_enabled(&name, enabled).map_err(text)
}

#[tauri::command(async)]
fn delete_skill(core: CoreState<'_>, name: String) -> CmdResult<()> {
    core.delete_skill(&name).map_err(text)
}

// ── Agenti ──────────────────────────────────────────────────────────────

#[tauri::command(async)]
fn list_agents(core: CoreState<'_>) -> CmdResult<Vec<Agent>> {
    core.agents().map_err(text)
}

#[tauri::command(async)]
fn save_agent(core: CoreState<'_>, agent: Agent) -> CmdResult<Agent> {
    core.save_agent(agent).map_err(text)
}

#[tauri::command(async)]
fn duplicate_agent(core: CoreState<'_>, id: i64) -> CmdResult<Agent> {
    core.duplicate_agent(id).map_err(text)
}

#[tauri::command(async)]
fn delete_agent(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_agent(id).map_err(text)
}

/// Fa lavorare una sessione in sottofondo: l'esito finisce nell'archivio e
/// l'interfaccia lo segue con `agent_session_live` e `list_agent_sessions`.
fn spawn_session(core: &Arc<Core>, id: i64) {
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        let _ = core.run_session(id).await;
    });
}

#[tauri::command(async)]
fn start_agent_session(
    core: CoreState<'_>,
    agent_id: i64,
    task: String,
) -> CmdResult<AgentSession> {
    let session = core.create_session(agent_id, &task).map_err(text)?;
    spawn_session(core.inner(), session.id);
    Ok(session)
}

#[tauri::command(async)]
fn reply_agent_session(core: CoreState<'_>, id: i64, text: String) -> CmdResult<AgentSession> {
    let session = core.reply_session(id, &text).map_err(self::text)?;
    spawn_session(core.inner(), id);
    Ok(session)
}

#[tauri::command(async)]
fn list_agent_sessions(core: CoreState<'_>) -> CmdResult<Vec<AgentSession>> {
    core.sessions().map_err(text)
}

#[tauri::command(async)]
fn get_agent_session(core: CoreState<'_>, id: i64) -> CmdResult<AgentSession> {
    core.session(id).map_err(text)
}

#[tauri::command]
fn agent_session_live(core: CoreState<'_>, id: i64) -> Option<LiveState> {
    core.session_live(id)
}

#[tauri::command(async)]
fn pause_agent_session(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.pause_session(id).map_err(text)
}

#[tauri::command(async)]
fn resume_agent_session(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.resume_session(id).map_err(text)
}

#[tauri::command]
fn stop_agent_session(core: CoreState<'_>, id: i64) {
    core.stop_session(id);
}

#[tauri::command(async)]
fn delete_agent_session(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_session(id).map_err(text)
}

// ── Pianificazioni (ADR 0028) ───────────────────────────────────────────

#[tauri::command(async)]
fn list_schedules(core: CoreState<'_>) -> CmdResult<Vec<Schedule>> {
    core.schedules().map_err(text)
}

#[tauri::command(async)]
fn save_schedule(core: CoreState<'_>, schedule: Schedule) -> CmdResult<Schedule> {
    core.save_schedule(schedule).map_err(text)
}

#[tauri::command(async)]
fn delete_schedule(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_schedule(id).map_err(text)
}

/// Esegue subito il compito, con le regole di un'esecuzione pianificata.
#[tauri::command]
async fn run_schedule_now(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.run_schedule_now(id).map_err(text)
}

/// L'app parte da sola all'accesso a Windows, nell'area di notifica.
#[tauri::command]
fn autostart_enabled(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> CmdResult<()> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(text)
}

/// Titolo e testo della notifica per l'esito di un'esecuzione pianificata.
fn schedule_notice(english: bool, event: &ScheduleEvent) -> (String, String) {
    let name = &event.agent_name;
    let title = match (event.outcome, english) {
        (ScheduleOutcome::Done, false) => format!("{name} ha finito"),
        (ScheduleOutcome::Done, true) => format!("{name} finished"),
        (ScheduleOutcome::Partial, false) => format!("{name} ha finito in parte"),
        (ScheduleOutcome::Partial, true) => format!("{name} partly finished"),
        (ScheduleOutcome::Failed, false) => format!("{name}: lavoro non riuscito"),
        (ScheduleOutcome::Failed, true) => format!("{name} failed"),
        (ScheduleOutcome::Stopped, false) => format!("{name} si è fermato"),
        (ScheduleOutcome::Stopped, true) => format!("{name} stopped"),
        (ScheduleOutcome::Skipped, false) => format!("{name}: esecuzione saltata"),
        (ScheduleOutcome::Skipped, true) => format!("{name}: run skipped"),
    };
    let mut lines = Vec::new();
    if let Some(note) = &event.note {
        lines.push(if english {
            english_note(note)
        } else {
            note.clone()
        });
    }
    if !event.summary.is_empty() {
        lines.push(event.summary.clone());
    }
    if event.refused > 0 {
        lines.push(match (english, event.refused) {
            (false, 1) => "1 azione rifiutata: chiedeva una conferma.".to_string(),
            (false, n) => format!("{n} azioni rifiutate: chiedevano una conferma."),
            (true, 1) => "1 action refused: it needed confirmation.".to_string(),
            (true, n) => format!("{n} actions refused: they needed confirmation."),
        });
    }
    (title, lines.join("\n"))
}

/// Le note fisse del nucleo in inglese; le altre (errori dei servizi) restano come sono.
fn english_note(note: &str) -> String {
    const NOTES: &[(&str, &str)] = &[
        (
            "Esecuzione persa:",
            "Run missed: the app was closed or the PC off at the scheduled time.",
        ),
        (
            "Il lavoro della volta precedente",
            "The previous run had not finished yet.",
        ),
        (
            "Era caricato un altro modello",
            "Another model was loaded and nobody unloaded it within an hour.",
        ),
        (
            "Il modello locale è rimasto occupato",
            "The local model stayed busy for an hour.",
        ),
        ("Fermata dopo ", "Stopped at the maximum duration."),
    ];
    NOTES
        .iter()
        .find(|(it, _)| note.starts_with(it))
        .map(|(_, en)| en.to_string())
        .unwrap_or_else(|| note.to_string())
}

/// Mostra una notifica di Windows per ogni esecuzione pianificata conclusa o
/// saltata, e avvisa l'interfaccia (se è aperta) di rileggere.
fn spawn_schedule_notifications(app: AppHandle, core: Arc<Core>) {
    use tauri::Emitter;
    use tauri_plugin_notification::NotificationExt;
    let mut events = core.schedule_events();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            // Il companion annuncia i risultati, se glielo si è chiesto (ADR 0033).
            core.companion_note_schedule(&event);
            if event.notify {
                let english = matches!(core.language().ok().flatten().as_deref(), Some("en"));
                let (title, body) = schedule_notice(english, &event);
                if let Err(e) = app.notification().builder().title(title).body(body).show() {
                    app_core::log::warn(format!("notifica non mostrata: {e}"));
                }
            }
            let _ = app.emit("schedule-finished", event.schedule_id);
        }
    });
}

/// Riporta le cartelle dell'agente a prima della sessione.
#[tauri::command(async)]
fn restore_agent_session(core: CoreState<'_>, id: i64) -> CmdResult<AgentSession> {
    core.restore_session(id).map_err(text)
}

#[tauri::command(async)]
fn restore_points_available(core: CoreState<'_>) -> bool {
    core.restore_points_available()
}

// ── Provider cloud ──────────────────────────────────────────────────────

#[tauri::command]
async fn list_providers(core: CoreState<'_>) -> CmdResult<Vec<ProviderInfo>> {
    blocking(&core, |core| core.providers()).await
}

/// `api_key` vuota o assente lascia invariata la chiave già salvata.
#[tauri::command]
async fn save_provider(
    core: CoreState<'_>,
    provider: Provider,
    api_key: Option<String>,
) -> CmdResult<ProviderInfo> {
    blocking(&core, move |core| {
        core.save_provider(provider, api_key.as_deref())
    })
    .await
}

#[tauri::command]
async fn delete_provider(core: CoreState<'_>, id: String) -> CmdResult<()> {
    blocking(&core, move |core| core.delete_provider(&id)).await
}

#[tauri::command]
async fn refresh_provider_models(core: CoreState<'_>, id: String) -> CmdResult<ProviderInfo> {
    core.refresh_provider_models(&id).await.map_err(text)
}

/// Senza `conversation_id` ferma tutte le risposte in corso in chat.
#[tauri::command]
fn stop_generation(core: CoreState<'_>, conversation_id: Option<i64>) {
    match conversation_id {
        Some(id) => core.stop_conversation(id),
        None => core.stop_generation(),
    }
}

// ── API locale ──────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApiInfo {
    running: bool,
    port: Option<u16>,
    token: Option<String>,
    error: Option<String>,
}

#[tauri::command]
async fn api_info(api: ApiState<'_>) -> CmdResult<ApiInfo> {
    let handle = api.handle.lock().await;
    Ok(ApiInfo {
        running: handle.is_some(),
        port: handle.as_ref().map(ApiHandle::port),
        token: handle.as_ref().map(ApiHandle::token),
        error: api.error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    })
}

/// Il token vecchio smette subito di valere: i programmi configurati a mano
/// vanno aggiornati; l'estensione VS Code rilegge da sola il file di blocco.
#[tauri::command]
async fn regenerate_api_token(api: ApiState<'_>) -> CmdResult<String> {
    let handle = api.handle.lock().await;
    let handle = handle.as_ref().ok_or("L'API locale non è attiva.")?;
    handle.regenerate_token()
}

/// Avvia l'API locale dentro l'app. `replaced` è l'esito della richiesta di
/// chiusura al nucleo senza interfaccia, fatta prima di aprire il nucleo
/// dell'app: se non si è chiuso, l'API resta la sua.
fn spawn_local_api(
    core: Arc<Core>,
    data_dir: std::path::PathBuf,
    api: Arc<LocalApi>,
    replaced: Result<(), String>,
) {
    tauri::async_runtime::spawn(async move {
        let result = match replaced {
            Ok(()) => {
                app_server::start(core, &data_dir, InstanceKind::App, app_server::DEFAULT_PORT)
                    .await
            }
            Err(e) => Err(e),
        };
        match result {
            Ok(handle) => *api.handle.lock().await = Some(handle),
            Err(e) => *api.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e),
        }
    });
}

// ── Preset con nome ─────────────────────────────────────────────────────

#[tauri::command]
async fn list_named_presets(core: CoreState<'_>) -> CmdResult<Vec<NamedPreset>> {
    blocking(&core, |core| Ok(core.named_presets())).await
}

#[tauri::command]
async fn save_named_preset(core: CoreState<'_>, preset: NamedPreset) -> CmdResult<NamedPreset> {
    blocking(&core, move |core| core.save_named_preset(&preset)).await
}

#[tauri::command]
async fn delete_named_preset(core: CoreState<'_>, name: String) -> CmdResult<()> {
    blocking(&core, move |core| core.delete_named_preset(&name)).await
}

/// `path` arriva dalla finestra "Salva con nome" del sistema.
#[tauri::command]
async fn export_named_preset(core: CoreState<'_>, name: String, path: String) -> CmdResult<()> {
    blocking(&core, move |core| {
        core.export_named_preset(&name, std::path::Path::new(&path))
    })
    .await
}

/// `path` arriva dalla finestra "Apri" del sistema.
#[tauri::command]
async fn import_named_preset(core: CoreState<'_>, path: String) -> CmdResult<NamedPreset> {
    blocking(&core, move |core| {
        core.import_named_preset(std::path::Path::new(&path))
    })
    .await
}

// ── Download dei modelli ────────────────────────────────────────────────

#[tauri::command]
async fn search_hub(core: CoreState<'_>, query: String) -> CmdResult<Vec<HubRepo>> {
    core.search_hub(&query).await.map_err(text)
}

#[tauri::command]
async fn hub_files(core: CoreState<'_>, repo: String) -> CmdResult<Vec<HubFile>> {
    core.hub_files(&repo).await.map_err(text)
}

/// Avvia il download e torna subito: l'avanzamento si legge con `download_status`,
/// così prosegue anche se l'utente cambia pagina.
#[tauri::command]
fn start_model_download(core: CoreState<'_>, repo: String, file: HubFile, folder: String) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        // L'esito, errori compresi, finisce nello stato del download.
        let _ = core.download_model(&repo, &file, &folder).await;
    });
}

// ── Trascrizione (ADR 0031) ─────────────────────────────────────────────

#[tauri::command]
async fn transcription_status(core: CoreState<'_>) -> CmdResult<TranscriptionStatus> {
    Ok(core.transcription_status().await)
}

#[tauri::command(async)]
fn transcription_activity(core: CoreState<'_>) -> TranscriptionActivity {
    core.transcription_activity()
}

#[tauri::command(async)]
fn set_transcription_settings(
    core: CoreState<'_>,
    settings: TranscriptionSettings,
) -> CmdResult<()> {
    core.set_transcription_settings(&settings).map_err(text)
}

/// Avvia l'installazione e torna subito: avanzamento ed esito sono in
/// `transcription_activity`, così si ritrovano anche lasciando la pagina.
#[tauri::command]
fn start_whisper_install(core: CoreState<'_>, variant: WhisperVariant) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        let _ = core.install_whisper(variant, |_| {}).await;
    });
}

#[tauri::command]
fn dismiss_whisper_install(core: CoreState<'_>) {
    core.dismiss_whisper_install();
}

#[tauri::command]
async fn remove_whisper(core: CoreState<'_>, dir_name: String) -> CmdResult<()> {
    core.remove_whisper(&dir_name).await.map_err(text)
}

/// Avvia il download e torna subito: l'avanzamento è in `transcription_activity`.
#[tauri::command]
fn start_whisper_model_download(core: CoreState<'_>, id: String) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        // L'esito, errori compresi, finisce nello stato del download.
        let _ = core.download_whisper_model(&id).await;
    });
}

#[tauri::command]
fn cancel_whisper_download(core: CoreState<'_>, id: String) {
    core.cancel_whisper_download(&id);
}

#[tauri::command]
fn dismiss_whisper_download(core: CoreState<'_>, id: String) {
    core.dismiss_whisper_download(&id);
}

#[tauri::command(async)]
fn add_whisper_model(
    core: CoreState<'_>,
    path: String,
    engine: Option<app_core::whisper::ModelEngine>,
) -> CmdResult<()> {
    core.add_whisper_model_with_engine(&path, engine)
        .map_err(text)
}

#[tauri::command]
async fn remove_whisper_model(core: CoreState<'_>, path: String) -> CmdResult<()> {
    core.remove_whisper_model(&path).await.map_err(text)
}

/// Mette in coda la trascrizione di un file e ne restituisce il numero.
#[tauri::command]
async fn start_transcription(
    core: CoreState<'_>,
    path: String,
    force_cpu: bool,
    attachment: bool,
) -> CmdResult<u64> {
    core.start_transcription(&path, force_cpu, attachment)
        .map_err(text)
}

#[tauri::command]
fn cancel_transcription(core: CoreState<'_>, id: u64) {
    core.cancel_transcription(id);
}

#[tauri::command]
fn dismiss_transcription(core: CoreState<'_>, id: u64) {
    core.dismiss_transcription(id);
}

#[tauri::command(async)]
fn transcription_text(core: CoreState<'_>, id: u64, srt: bool) -> CmdResult<String> {
    core.transcription_text(id, srt).map_err(text)
}

#[tauri::command(async)]
fn save_transcription(core: CoreState<'_>, id: u64, path: String) -> CmdResult<()> {
    core.save_transcription(id, std::path::Path::new(&path))
        .map_err(text)
}

// ── Immagini e video (ADR 0040) ─────────────────────────────────────────

#[tauri::command]
async fn media_status(core: CoreState<'_>) -> CmdResult<MediaStatus> {
    Ok(core.media_status().await)
}

#[tauri::command(async)]
fn media_activity(core: CoreState<'_>) -> MediaActivity {
    core.media_activity()
}

#[tauri::command(async)]
fn set_media_settings(core: CoreState<'_>, settings: MediaSettings) -> CmdResult<()> {
    core.set_media_settings(&settings).map_err(text)
}

#[tauri::command]
async fn media_devices(core: CoreState<'_>) -> CmdResult<Vec<app_core::diffusion::Device>> {
    core.media_devices().await.map_err(text)
}

#[tauri::command]
async fn refresh_media_cloud_models(
    core: CoreState<'_>,
    provider_id: String,
) -> CmdResult<Vec<CloudMediaModel>> {
    core.refresh_media_cloud_models(&provider_id)
        .await
        .map_err(text)
}

/// Avvia l'installazione e torna subito: avanzamento ed esito sono in
/// `media_activity`. `latest` prende l'ultima build pubblicata.
#[tauri::command]
fn start_sd_install(core: CoreState<'_>, variant: SdVariant, latest: bool) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        let _ = core.install_sd(variant, latest).await;
    });
}

#[tauri::command]
fn dismiss_sd_install(core: CoreState<'_>) {
    core.dismiss_sd_install();
}

#[tauri::command]
async fn check_sd_update(core: CoreState<'_>, force: bool) -> CmdResult<SdUpdate> {
    core.check_sd_update(force).await.map_err(text)
}

#[tauri::command]
async fn remove_sd(core: CoreState<'_>, dir_name: String) -> CmdResult<()> {
    core.remove_sd(&dir_name).await.map_err(text)
}

/// Avvia il download e torna subito: l'avanzamento è in `media_activity`.
#[tauri::command]
fn start_media_model_download(core: CoreState<'_>, id: String) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        // L'esito, errori compresi, finisce nello stato del download.
        let _ = core.download_media_model(&id).await;
    });
}

#[tauri::command]
fn cancel_media_download(core: CoreState<'_>, id: String) {
    core.cancel_media_download(&id);
}

#[tauri::command]
fn dismiss_media_download(core: CoreState<'_>, id: String) {
    core.dismiss_media_download(&id);
}

#[tauri::command]
async fn remove_media_model(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.remove_media_model(&id).await.map_err(text)
}

/// Aggiunge un modello di immagini o video scelto dall'utente (fase 2 dell'ADR 0040).
#[tauri::command]
async fn add_media_model(
    core: CoreState<'_>,
    path: String,
    kind: UserModelKind,
    base: Option<String>,
    name: String,
    extra_slots: Option<std::collections::BTreeMap<String, String>>,
) -> CmdResult<String> {
    core.add_media_model_with_slots(&path, kind, base, &name, extra_slots.unwrap_or_default())
        .await
        .map_err(text)
}

#[tauri::command]
async fn add_media_lora(core: CoreState<'_>, path: String, name: String) -> CmdResult<String> {
    core.add_media_lora(&path, &name).await.map_err(text)
}

#[tauri::command]
async fn remove_media_lora(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.remove_media_lora(&id).await.map_err(text)
}

/// L'immagine di partenza di una modifica, in byte: la pagina la mostra e
/// ci fa dipingere la zona.
#[tauri::command(async)]
fn media_source_image(core: CoreState<'_>, path: String) -> CmdResult<tauri::ipc::Response> {
    core.media_source_image(&path)
        .map(tauri::ipc::Response::new)
        .map_err(text)
}

/// Metadati di un video scelto per Video → Modifica (dimensioni, fps, durata).
#[tauri::command(async)]
fn media_source_video_info(
    core: CoreState<'_>,
    path: String,
) -> CmdResult<app_core::video::VideoInfo> {
    core.media_source_video_info(&path).map_err(text)
}

/// Il video MP4 scelto per Video → Modifica, in byte, per l'anteprima in linea.
#[tauri::command(async)]
fn media_source_video(core: CoreState<'_>, path: String) -> CmdResult<tauri::ipc::Response> {
    core.media_source_video(&path)
        .map(tauri::ipc::Response::new)
        .map_err(text)
}

#[tauri::command(async)]
fn start_image_job(core: CoreState<'_>, request: ImageRequest) -> CmdResult<u64> {
    core.inner().start_image_job(&request).map_err(text)
}

#[tauri::command]
fn cancel_media_job(core: CoreState<'_>, id: u64) {
    core.cancel_media_job(id);
}

#[tauri::command]
fn dismiss_media_job(core: CoreState<'_>, id: u64) {
    core.dismiss_media_job(id);
}

/// L'ultima anteprima di un lavoro, in byte (PNG): niente base64 nel JSON.
#[tauri::command(async)]
fn media_job_preview(core: CoreState<'_>, id: u64) -> tauri::ipc::Response {
    tauri::ipc::Response::new(core.media_job_preview(id).unwrap_or_default())
}

#[tauri::command(async)]
fn media_items(core: CoreState<'_>) -> CmdResult<Vec<MediaItem>> {
    core.media_items().map_err(text)
}

#[tauri::command(async)]
fn media_item_image(core: CoreState<'_>, id: i64) -> CmdResult<tauri::ipc::Response> {
    core.media_item_bytes(id)
        .map(tauri::ipc::Response::new)
        .map_err(text)
}

#[tauri::command(async)]
fn media_item_thumbnail(core: CoreState<'_>, id: i64) -> CmdResult<tauri::ipc::Response> {
    core.media_item_thumbnail(id)
        .map(tauri::ipc::Response::new)
        .map_err(text)
}

/// Il file di una voce della galleria, per usarlo come immagine di partenza.
#[tauri::command(async)]
fn media_item_path(core: CoreState<'_>, id: i64) -> CmdResult<String> {
    core.media_item_file(id)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(text)
}

/// Mostra in Esplora file un'immagine della galleria: il percorso lo dà il nucleo.
#[tauri::command(async)]
fn reveal_media_item(app: tauri::AppHandle, core: CoreState<'_>, id: i64) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let file = core.media_item_file(id).map_err(text)?;
    app.opener().reveal_item_in_dir(file).map_err(text)
}

#[tauri::command(async)]
fn delete_media_item(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_media_item(id).map_err(text)
}

// ── Voce in chat (ADR 0032) ─────────────────────────────────────────────

#[tauri::command(async)]
async fn voice_status(core: CoreState<'_>) -> CmdResult<VoiceStatus> {
    Ok(core.voice_status().await)
}

#[tauri::command(async)]
fn voice_settings(core: CoreState<'_>) -> VoiceSettings {
    core.voice_settings()
}

#[tauri::command(async)]
fn set_voice_settings(
    app: AppHandle,
    core: CoreState<'_>,
    settings: VoiceSettings,
) -> CmdResult<()> {
    core.set_voice_settings(&settings).map_err(text)?;
    // Il companion può usare la stessa scorciatoia della chat.
    companion::sync_shortcut(&app);
    Ok(())
}

/// Avvia il download e torna subito: l'avanzamento è in `voice_status`.
#[tauri::command(async)]
fn start_voice_download(core: CoreState<'_>, id: String) {
    let core = Arc::clone(&core);
    tauri::async_runtime::spawn(async move {
        let _ = core.download_voice(&id).await;
    });
}

#[tauri::command(async)]
fn dismiss_voice_download(core: CoreState<'_>, id: String) {
    core.dismiss_voice_download(&id);
}

#[tauri::command(async)]
async fn remove_piper_voice(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.remove_voice(&id).await.map_err(text)
}

#[tauri::command]
async fn add_custom_voice_model(
    core: CoreState<'_>,
    path: String,
    name: String,
    language: String,
    speaker_id: Option<i32>,
) -> CmdResult<app_core::voice::UserVoiceModel> {
    core.add_custom_voice_model(&path, &name, &language, speaker_id.unwrap_or(0))
        .await
        .map_err(text)
}

#[tauri::command]
async fn remove_custom_voice_model(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.remove_custom_voice_model(&id).await.map_err(text)
}

#[tauri::command]
async fn set_custom_cloning_model(core: CoreState<'_>, path: Option<String>) -> CmdResult<()> {
    core.set_custom_cloning_model(path.as_deref())
        .await
        .map_err(text)
}

#[tauri::command]
async fn set_custom_dictation_model(core: CoreState<'_>, path: Option<String>) -> CmdResult<()> {
    core.set_custom_dictation_model(path.as_deref())
        .await
        .map_err(text)
}

#[tauri::command]
async fn add_voice_sample_from_file(
    core: CoreState<'_>,
    path: String,
    name: String,
    language: String,
) -> CmdResult<app_core::voice::VoiceSampleInfo> {
    core.add_voice_sample_from_file(&path, &name, &language)
        .await
        .map_err(text)
}

#[tauri::command]
async fn start_voice_sample(core: CoreState<'_>) -> CmdResult<()> {
    core.start_voice_sample().await.map_err(text)
}

#[tauri::command]
async fn stop_voice_sample(
    core: CoreState<'_>,
    name: String,
    language: String,
) -> CmdResult<app_core::voice::VoiceSampleInfo> {
    core.stop_voice_sample(&name, &language).await.map_err(text)
}

#[tauri::command]
async fn cancel_voice_sample(core: CoreState<'_>) -> CmdResult<()> {
    core.cancel_voice_sample().await;
    Ok(())
}

#[tauri::command]
async fn remove_voice_sample(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.remove_voice_sample(&id).await.map_err(text)
}

#[tauri::command]
async fn play_voice_sample(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.play_voice_sample(&id).await.map_err(text)
}

#[tauri::command(async)]
async fn start_dictation(core: CoreState<'_>) -> CmdResult<()> {
    core.start_dictation().await.map_err(text)
}

#[tauri::command(async)]
async fn stop_dictation(core: CoreState<'_>) -> CmdResult<String> {
    core.stop_dictation().await.map_err(text)
}

#[tauri::command(async)]
async fn cancel_dictation(core: CoreState<'_>) -> CmdResult<()> {
    core.cancel_dictation().await;
    Ok(())
}

#[tauri::command(async)]
fn speak(core: CoreState<'_>, key: String, markdown: String, done: bool) -> CmdResult<()> {
    core.speak(&key, &markdown, done).map_err(text)
}

#[tauri::command(async)]
fn stop_reading(core: CoreState<'_>) {
    core.stop_reading();
}

#[tauri::command(async)]
fn preview_voice(core: CoreState<'_>, voice: VoiceRef, sample: String) -> CmdResult<()> {
    core.preview_voice(&voice, &sample).map_err(text)
}

// ── Sintesi vocale in file (ADR 0039) ───────────────────────────────────

#[tauri::command(async)]
fn speech_voices(core: CoreState<'_>) -> Vec<app_core::SpeechVoice> {
    core.speech_voices()
}

#[tauri::command(async)]
fn speech_jobs(core: CoreState<'_>) -> Vec<app_core::voice::files::SpeechJobInfo> {
    core.speech_jobs()
}

#[tauri::command(async)]
fn start_speech_file(core: CoreState<'_>, request: app_core::SpeechFileRequest) -> CmdResult<u64> {
    core.start_speech_file(&request).map_err(text)
}

#[tauri::command(async)]
fn preview_speech_file(core: CoreState<'_>, request: app_core::SpeechFileRequest) -> CmdResult<()> {
    core.preview_speech_file(&request).map_err(text)
}

#[tauri::command(async)]
fn cancel_speech_job(core: CoreState<'_>, id: u64) {
    core.cancel_speech_job(id);
}

#[tauri::command(async)]
fn dismiss_speech_job(core: CoreState<'_>, id: u64) {
    core.dismiss_speech_job(id);
}

#[tauri::command(async)]
fn read_speech_text(core: CoreState<'_>, path: String) -> CmdResult<String> {
    core.read_speech_text(std::path::Path::new(&path))
        .map_err(text)
}

/// Mostra in Esplora file il file creato da un lavoro: il percorso lo dà il nucleo.
#[tauri::command(async)]
fn reveal_speech_file(app: tauri::AppHandle, core: CoreState<'_>, id: u64) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let file = core.speech_job_file(id).map_err(text)?;
    app.opener().reveal_item_in_dir(file).map_err(text)
}

/// Le impostazioni di Windows sul microfono, quando le nega all'app.
#[tauri::command(async)]
fn open_microphone_privacy() -> CmdResult<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:privacy-microphone")
            .spawn()
            .map(|_| ())
            .map_err(text)
    }
    #[cfg(target_os = "linux")]
    {
        // Apre il pannello audio del desktop (KDE Plasma, GNOME o PulseAudio/PipeWire).
        for (bin, args) in [
            ("kcmshell6", &["kcm_pulseaudio"][..]),
            ("gnome-control-center", &["sound"][..]),
            ("pavucontrol", &[][..]),
        ] {
            if std::process::Command::new(bin).args(args).spawn().is_ok() {
                return Ok(());
            }
        }
        Err("Apri le impostazioni audio del sistema.".into())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err("Apri le impostazioni del microfono del sistema.".into())
    }
}

/// Manda all'interfaccia gli eventi della voce: livello del microfono,
/// inizio e fine delle letture.
fn spawn_voice_events(app: AppHandle, core: Arc<Core>) {
    use tauri::Emitter;
    let mut events = core.voice_events();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let _ = app.emit("voice", event);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

// ── Documenti consultabili (RAG) ────────────────────────────────────────

#[tauri::command(async)]
fn rag_status(core: CoreState<'_>) -> CmdResult<app_core::rag::RagStatus> {
    core.rag_status().map_err(text)
}

#[tauri::command(async)]
fn set_rag_settings(core: CoreState<'_>, settings: app_core::rag::RagSettings) -> CmdResult<()> {
    core.set_rag_settings(&settings).map_err(text)
}

// ── Memoria a lungo termine (ADR 0036) ─────────────────────────────────

#[tauri::command(async)]
fn list_memories(core: CoreState<'_>, scope: String) -> CmdResult<Vec<app_core::memory::Memory>> {
    core.list_memories(&scope).map_err(text)
}

#[tauri::command(async)]
fn add_memory(
    core: CoreState<'_>,
    scope: String,
    content: String,
) -> CmdResult<app_core::memory::Memory> {
    core.add_memory(&scope, &content).map_err(text)
}

#[tauri::command(async)]
fn update_memory(
    core: CoreState<'_>,
    id: i64,
    content: String,
) -> CmdResult<app_core::memory::Memory> {
    core.update_memory(id, &content).map_err(text)
}

#[tauri::command(async)]
fn delete_memory(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_memory(id).map_err(text)
}

#[tauri::command(async)]
fn clear_memories(core: CoreState<'_>, scope: String) -> CmdResult<usize> {
    core.clear_memories(&scope).map_err(text)
}

/// Avvia l'indicizzazione e torna subito: l'avanzamento si legge con `rag_status`.
#[tauri::command]
fn index_documents(core: CoreState<'_>) {
    let core = core.inner().clone();
    tauri::async_runtime::spawn(async move {
        // L'esito, errori compresi, finisce nello stato dell'indice.
        let _ = core.index_documents().await;
    });
}

/// Una ricerca di prova dalle Impostazioni: i brani e il loro punteggio.
#[tauri::command]
async fn search_documents(
    core: CoreState<'_>,
    query: String,
) -> CmdResult<Vec<(String, String, f32)>> {
    let hits = core.search_documents(&query).await.map_err(text)?;
    Ok(hits
        .into_iter()
        .map(|h| (h.path, h.text, h.score))
        .collect())
}

#[tauri::command(async)]
fn security_settings(core: CoreState<'_>) -> SecuritySettings {
    core.security_settings()
}

#[tauri::command(async)]
fn set_security_settings(core: CoreState<'_>, settings: SecuritySettings) -> CmdResult<()> {
    core.set_security_settings(&settings).map_err(text)
}

/// Spesa stimata del mese e limiti per i modelli cloud.
#[tauri::command(async)]
fn spending(core: CoreState<'_>) -> CmdResult<Spending> {
    core.spending().map_err(text)
}

#[tauri::command(async)]
fn set_spend_limits(core: CoreState<'_>, limits: SpendLimits) -> CmdResult<()> {
    core.set_spend_limits(&limits).map_err(text)
}

/// La coda dei modelli cloud di riserva, in ordine.
#[tauri::command]
fn fallback_models(core: CoreState<'_>) -> Vec<ModelRef> {
    core.fallback_models()
}

#[tauri::command]
fn set_fallback_models(core: CoreState<'_>, models: Vec<ModelRef>) -> CmdResult<()> {
    core.set_fallback_models(&models).map_err(text)
}

#[tauri::command(async)]
fn language(core: CoreState<'_>) -> CmdResult<Option<String>> {
    core.language().map_err(text)
}

#[tauri::command(async)]
fn set_language(app: AppHandle, core: CoreState<'_>, language: String) -> CmdResult<()> {
    core.set_language(&language).map_err(text)?;
    // Il menu dell'icona nell'area di notifica segue la lingua scelta.
    if let Some(tray) = app.tray_by_id(TRAY_ID)
        && let Ok(menu) = tray_menu(&app, &core)
    {
        let _ = tray.set_menu(Some(menu));
    }
    Ok(())
}

#[tauri::command(async)]
fn preferences(core: CoreState<'_>) -> Preferences {
    core.preferences()
}

#[tauri::command(async)]
fn set_preferences(core: CoreState<'_>, preferences: Preferences) -> CmdResult<()> {
    core.set_preferences(&preferences).map_err(text)
}

/// `true` se chiudendo la finestra il nucleo resta attivo nell'area di notifica.
#[tauri::command]
fn runs_in_tray(lifecycle: State<'_, Arc<Lifecycle>>) -> bool {
    lifecycle.tray.load(Ordering::Relaxed)
}

/// Apre un collegamento nel browser di sistema. Solo indirizzi web e di
/// posta: mai file o programmi, anche se il collegamento viene dal testo di
/// un modello.
#[tauri::command]
fn open_external(app: tauri::AppHandle, url: String) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let parsed = external_url(&url)?;
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(text)
}

/// Un indirizzo che si può aprire nel browser: web o posta, nient'altro.
fn external_url(url: &str) -> CmdResult<tauri::Url> {
    let parsed = tauri::Url::parse(url.trim()).map_err(|_| "Indirizzo non valido.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https" | "mailto") {
        return Err(format!(
            "Si aprono solo indirizzi web: {} non è ammesso.",
            parsed.scheme()
        ));
    }
    Ok(parsed)
}

/// L'aggiornamento trovato dall'ultimo controllo, in attesa di installazione.
#[derive(Default)]
struct Updates {
    pending: tokio::sync::Mutex<Option<tauri_plugin_updater::Update>>,
}

/// Una versione nuova dell'app.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    current_version: String,
    /// Note di rilascio, in Markdown.
    notes: Option<String>,
    /// Data di pubblicazione, `2026-11-20`.
    date: Option<String>,
    /// `true` se l'app può scaricare e installare l'aggiornamento da sola
    /// (setup NSIS su Windows, AppImage su Linux).
    installable: bool,
    /// Formato dell'installazione corrente: `"nsis"`, `"portable"`, `"appimage"` o `"system"`.
    package_kind: &'static str,
}

fn current_package_kind() -> &'static str {
    if cfg!(target_os = "linux") {
        if std::env::var_os("APPIMAGE").is_some() {
            "appimage"
        } else {
            "system"
        }
    } else {
        let nsis = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("uninstall.exe").is_file()))
            .unwrap_or(false);
        if nsis { "nsis" } else { "portable" }
    }
}

/// L'app può aggiornarsi da sola: su Windows quando è installata con `setup.exe`
/// (accanto all'eseguibile c'è `uninstall.exe`), su Linux quando gira come AppImage.
fn installed_with_setup() -> bool {
    matches!(current_package_kind(), "nsis" | "appimage")
}

/// Chiede a GitHub se c'è una versione più recente di questa.
#[tauri::command]
async fn check_update(
    app: tauri::AppHandle,
    updates: State<'_, Arc<Updates>>,
) -> CmdResult<Option<UpdateInfo>> {
    use tauri_plugin_updater::UpdaterExt;
    let failed = |e: tauri_plugin_updater::Error| {
        text(format!("Controllo degli aggiornamenti non riuscito: {e}"))
    };
    let update = app
        .updater()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone(),
        date: u.date.map(|d| d.date().to_string()),
        installable: installed_with_setup(),
        package_kind: current_package_kind(),
    });
    if let Some(info) = &info {
        app_core::log::info(format!("disponibile la versione {}", info.version));
    }
    *updates.pending.lock().await = update;
    Ok(info)
}

/// Avanzamento del download di un aggiornamento.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    done_bytes: u64,
    total_bytes: Option<u64>,
}

/// Scarica l'aggiornamento trovato da [`check_update`], ne controlla la firma
/// e avvia l'installatore. Prima ferma tutto come alla chiusura dell'app:
/// l'installatore la chiude e la riapre aggiornata.
#[tauri::command]
async fn install_update(
    app: tauri::AppHandle,
    core: CoreState<'_>,
    api: ApiState<'_>,
    updates: State<'_, Arc<Updates>>,
    on_progress: Channel<UpdateProgress>,
) -> CmdResult<()> {
    let Some(update) = updates.pending.lock().await.take() else {
        return Err(text(
            "Nessun aggiornamento da installare: controlla di nuovo.",
        ));
    };
    if !installed_with_setup() {
        return Err(text(if current_package_kind() == "system" {
            "Questa installazione usa un pacchetto di sistema (.deb o .rpm): scarica la nuova versione dalla pagina delle release."
        } else {
            "Questa è la versione portatile: scarica la nuova dalla pagina delle release."
        }));
    }
    let mut done = 0u64;
    let bytes = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let _ = on_progress.send(UpdateProgress {
                    done_bytes: done,
                    total_bytes: total,
                });
            },
            || {},
        )
        .await
        .map_err(|e| text(format!("Download dell'aggiornamento non riuscito: {e}")))?;
    app_core::log::info(format!("installazione della versione {}", update.version));
    if let Some(lifecycle) = app.try_state::<Arc<Lifecycle>>() {
        lifecycle.quitting.store(true, Ordering::Relaxed);
    }
    // Come alla chiusura: via il file di blocco, fermi gli agenti, libera
    // la memoria del modello.
    if let Some(running) = api.handle.lock().await.take() {
        running.stop().await;
    }
    core.stop_all_sessions();
    core.unload_model().await;
    update.install(bytes).map_err(|e| {
        text(format!(
            "Installazione dell'aggiornamento non riuscita: {e}"
        ))
    })
}

/// Salva un backup dei dati nel file scelto dall'utente.
#[tauri::command(async)]
fn create_backup(core: CoreState<'_>, path: String) -> CmdResult<app_core::backup::BackupInfo> {
    core.create_backup(std::path::Path::new(&path))
        .map_err(text)
}

/// Prepara il ripristino di un backup e riavvia l'app, che lo applica
/// all'avvio, prima di aprire l'archivio.
#[tauri::command(async)]
fn restore_backup(app: tauri::AppHandle, core: CoreState<'_>, path: String) -> CmdResult<()> {
    core.stage_restore(std::path::Path::new(&path))
        .map_err(text)?;
    if let Some(lifecycle) = app.try_state::<Arc<Lifecycle>>() {
        lifecycle.quitting.store(true, Ordering::Relaxed);
    }
    app.request_restart();
    Ok(())
}

/// Informazioni da allegare a una segnalazione (vedi [`Core::diagnostics`]).
#[tauri::command(async)]
fn diagnostics(core: CoreState<'_>) -> String {
    core.diagnostics()
}

/// Apre in Esplora file la cartella dei registri: sempre quella, mai un
/// percorso scelto dall'interfaccia.
#[tauri::command]
fn open_logs_folder(app: tauri::AppHandle, core: CoreState<'_>) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let dir = core.logs_dir();
    std::fs::create_dir_all(&dir).map_err(text)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(text)
}

/// La finestra mostra solo l'interfaccia dell'app: un collegamento che porta
/// altrove (per esempio dentro una risposta) non deve sostituirla con un sito
/// esterno. I collegamenti si aprono nel browser con [`open_external`].
fn is_app_page(url: &tauri::Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", _) | ("http" | "https", Some("tauri.localhost")) => true,
        // Il server di sviluppo di Vite (solo sulla sua porta 1420).
        ("http", Some("localhost")) => cfg!(debug_assertions) && url.port() == Some(1420),
        _ => false,
    }
}

#[tauri::command]
fn list_downloads(core: CoreState<'_>) -> Vec<DownloadState> {
    core.downloads()
}

#[tauri::command]
fn cancel_download(core: CoreState<'_>, id: String) {
    core.cancel_download(&id);
}

#[tauri::command]
fn dismiss_download(core: CoreState<'_>, id: String) {
    core.dismiss_download(&id);
}

// ── Finestra e area di notifica ─────────────────────────────────────────

/// Mostra la finestra principale, creandola di nuovo se era stata chiusa.
fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .cloned()
    else {
        return;
    };
    // Su Windows una finestra creata dentro un callback del thread principale
    // (menu, icona, seconda copia dell'app) non parte: si crea da un altro thread.
    let app = app.clone();
    std::thread::spawn(move || {
        match WebviewWindowBuilder::from_config(&app, &config)
            .map(|b| b.on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny))
            .and_then(|b| b.build())
        {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(e) => eprintln!("finestra non riaperta: {e}"),
        }
    });
}

/// Chiude davvero l'app: finestra, nucleo e modello.
fn quit(app: &AppHandle) {
    if let Some(lifecycle) = app.try_state::<Arc<Lifecycle>>() {
        lifecycle.quitting.store(true, Ordering::Relaxed);
    }
    app.exit(0);
}

/// Il menu dell'icona, nella lingua dell'interfaccia.
fn tray_menu(app: &AppHandle, core: &Core) -> tauri::Result<Menu<tauri::Wry>> {
    let english = match core.language().ok().flatten() {
        Some(lang) => lang == "en",
        None => !app_core::system_language_is_italian(),
    };
    let (open, exit) = tray_labels(english);
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let buddy = MenuItem::with_id(
        app,
        "tray-companion",
        companion_label(english, companion::is_open(app)),
        true,
        None::<&str>,
    )?;
    let exit = MenuItem::with_id(app, "quit", exit, true, None::<&str>)?;
    // Con il companion sul desktop, anche "non guardare" e "riprendi" (ADR 0033).
    let screen = if companion::is_open(app) {
        companion::screen_menu_items(app, core, english)?
    } else {
        Vec::new()
    };
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![&open, &buddy];
    for item in &screen {
        items.push(item);
    }
    items.push(&exit);
    Menu::with_items(app, &items)
}

/// La voce del menu che mostra o nasconde il companion (ADR 0033).
fn companion_label(english: bool, shown: bool) -> &'static str {
    match (english, shown) {
        (true, true) => "Hide the companion",
        (true, false) => "Show the companion",
        (false, true) => "Nascondi il companion",
        (false, false) => "Mostra il companion",
    }
}

/// Rifà il menu dell'area di notifica (dopo che il companion si apre o si chiude).
fn refresh_tray(app: &AppHandle) {
    if let (Some(tray), Some(core)) = (app.tray_by_id(TRAY_ID), app.try_state::<Arc<Core>>())
        && let Ok(menu) = tray_menu(app, &core)
    {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Le voci del menu dell'area di notifica, nella lingua dell'interfaccia.
fn tray_labels(english: bool) -> (&'static str, &'static str) {
    if english {
        ("Open PersonAIly Hub", "Quit")
    } else {
        ("Apri PersonAIly Hub", "Esci")
    }
}

/// L'icona nell'area di notifica: un clic riapre la finestra, il menu
/// permette di uscire davvero.
fn create_tray(app: &AppHandle, core: &Core) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("PersonAIly Hub")
        .menu(&tray_menu(app, core)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "tray-companion" => companion::set_shown(app, !companion::is_open(app)),
            "quit" => quit(app),
            other => {
                companion::screen_menu_action(app, other);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Annota dove si trova `app-server`, installato accanto all'app: così
/// l'estensione VS Code può avviarlo da sola ad app chiusa.
fn record_server_path(data_dir: &std::path::Path) {
    let name = if cfg!(windows) {
        "app-server.exe"
    } else {
        "app-server"
    };
    if let Ok(exe) = std::env::current_exe() {
        // Dentro un AppImage `current_exe()` punta a un mount temporaneo che
        // sparisce alla chiusura: non va scritto in `install.json`.
        if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() {
            return;
        }
        let server = exe.with_file_name(name);
        if server.is_file() {
            let _ = app_core::instance::write_install_info(data_dir, &server);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Per primo: una seconda copia dell'app non parte, riapre la finestra
        // di quella già accesa (che magari è solo nell'area di notifica).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    companion::global_shortcut(app, shortcut, event.state());
                })
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![TRAY_ARG]),
        ))
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("navigation-guard")
                .on_navigation(|_, url| is_app_page(url))
                .build(),
        )
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app_core::log::init(&data_dir, "app");
            app_core::log::install_panic_hook();
            // Il nucleo senza interfaccia (avviato da VS Code) va chiuso prima
            // di aprire il nucleo dell'app: `Core::new` applica un ripristino in
            // sospeso, segna come interrotte le sessioni e toglie le conversazioni
            // temporanee, e lo farebbe sotto i piedi di un nucleo ancora al lavoro.
            let replaced = tauri::async_runtime::block_on(app_server::replace_server(&data_dir));
            let core = Arc::new(Core::new(&data_dir).inspect_err(|e| {
                app_core::log::error(format!("avvio del nucleo non riuscito: {e}"));
            })?);
            let api = Arc::new(LocalApi::default());
            let lifecycle = Arc::new(Lifecycle::default());
            record_server_path(&data_dir);
            spawn_local_api(core.clone(), data_dir, api.clone(), replaced);
            tauri::async_runtime::spawn(core.clone().maintenance());
            // Senza icona la finestra resta l'unico modo di usare l'app:
            // chiuderla chiude tutto, come prima.
            let tray = create_tray(app.handle(), &core).is_ok();
            lifecycle.tray.store(tray, Ordering::Relaxed);
            spawn_schedule_notifications(app.handle().clone(), core.clone());
            companion::spawn_initiative(app.handle().clone(), core.clone());
            spawn_voice_events(app.handle().clone(), core.clone());
            // Avviata da Windows all'accesso: niente finestra, solo l'icona.
            // Senza icona, o se chiudere la finestra chiude tutto, la finestra resta.
            let hidden =
                tray && core.preferences().keep_running && std::env::args().any(|a| a == TRAY_ARG);
            app.manage(core);
            app.manage(api);
            app.manage(lifecycle);
            app.manage(Arc::new(Updates::default()));
            app.manage(Arc::new(companion::CompanionWindow::default()));
            if hidden && let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                app_core::log::info("avvio nell'area di notifica, senza finestra");
                let _ = window.destroy();
            }
            // Il companion torna sul desktop se c'era alla chiusura (ADR 0033).
            if app.state::<Arc<Core>>().companion_settings().enabled {
                companion::open(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            (companion::COMPANION_WINDOW, tauri::WindowEvent::Moved(position)) => {
                companion::moved(window.app_handle(), *position);
            }
            (companion::COMPANION_WINDOW, tauri::WindowEvent::Focused(false)) => {
                let _ = window.set_always_on_top(true);
            }
            // Con la scorciatoia della chat, il companion la usa solo quando
            // la finestra principale non è in primo piano.
            (MAIN_WINDOW, tauri::WindowEvent::Focused(_)) => {
                companion::sync_shortcut(window.app_handle());
            }
            // Con il companion aperto, chiudere la finestra principale non
            // chiude più l'ultima finestra: se l'utente non vuole l'app
            // nell'area di notifica, si esce come prima.
            (MAIN_WINDOW, tauri::WindowEvent::Destroyed) => {
                let app = window.app_handle();
                let stays = app
                    .try_state::<Arc<Lifecycle>>()
                    .is_some_and(|l| l.tray.load(Ordering::Relaxed))
                    && app
                        .try_state::<Arc<Core>>()
                        .is_some_and(|c| c.preferences().keep_running);
                if !stays && companion::is_open(app) {
                    quit(app);
                }
                companion::sync_shortcut(app);
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            core_info,
            engine_status,
            set_engine_variant,
            remove_engine,
            install_engine,
            check_engine_update,
            install_engine_update,
            model_folders,
            set_model_folders,
            list_models,
            orphan_support_files,
            get_preset,
            save_preset,
            check_load,
            load_model,
            unload_model,
            runtime_status,
            list_conversations,
            create_conversation,
            create_temporary_conversation,
            keep_conversation,
            rename_conversation,
            delete_conversation,
            get_messages,
            send_message,
            resend_message,
            export_conversation,
            switch_branch,
            fork_conversation,
            stop_generation,
            api_info,
            regenerate_api_token,
            granted_folders,
            set_granted_folders,
            tool_defaults,
            set_tool_defaults,
            conversation_tools,
            set_conversation_tools,
            conversation_setup,
            set_conversation_model,
            set_conversation_system_prompt,
            set_conversation_sampling,
            answer_tool_request,
            list_actions,
            action_log_days,
            set_action_log_days,
            clear_actions,
            list_mcp_servers,
            save_mcp_server,
            delete_mcp_server,
            probe_mcp_server,
            conversation_prompts,
            conversation_prompt,
            conversation_prompt_completion,
            list_plugins,
            import_plugin,
            uninstall_plugin,
            plugin_commands,
            plugin_command_text,
            mcp_oauth_start,
            mcp_oauth_finish,
            mcp_oauth_cancel,
            mcp_oauth_status,
            mcp_oauth_logout,
            list_skills,
            import_skill,
            save_skill,
            set_skill_enabled,
            delete_skill,
            list_agents,
            save_agent,
            duplicate_agent,
            delete_agent,
            start_agent_session,
            reply_agent_session,
            list_agent_sessions,
            get_agent_session,
            agent_session_live,
            pause_agent_session,
            resume_agent_session,
            stop_agent_session,
            delete_agent_session,
            restore_agent_session,
            set_primary_model,
            list_schedules,
            save_schedule,
            delete_schedule,
            run_schedule_now,
            autostart_enabled,
            set_autostart,
            restore_points_available,
            list_providers,
            save_provider,
            delete_provider,
            refresh_provider_models,
            list_named_presets,
            save_named_preset,
            delete_named_preset,
            export_named_preset,
            import_named_preset,
            search_hub,
            hub_files,
            start_model_download,
            transcription_status,
            transcription_activity,
            set_transcription_settings,
            start_whisper_install,
            dismiss_whisper_install,
            remove_whisper,
            start_whisper_model_download,
            cancel_whisper_download,
            dismiss_whisper_download,
            add_whisper_model,
            remove_whisper_model,
            start_transcription,
            cancel_transcription,
            dismiss_transcription,
            transcription_text,
            save_transcription,
            media_status,
            media_activity,
            set_media_settings,
            media_devices,
            refresh_media_cloud_models,
            start_sd_install,
            dismiss_sd_install,
            check_sd_update,
            remove_sd,
            start_media_model_download,
            cancel_media_download,
            dismiss_media_download,
            remove_media_model,
            add_media_model,
            add_media_lora,
            remove_media_lora,
            media_source_image,
            media_source_video_info,
            media_source_video,
            start_image_job,
            cancel_media_job,
            dismiss_media_job,
            media_job_preview,
            media_items,
            media_item_image,
            media_item_thumbnail,
            media_item_path,
            reveal_media_item,
            delete_media_item,
            voice_status,
            voice_settings,
            set_voice_settings,
            start_voice_download,
            dismiss_voice_download,
            remove_piper_voice,
            add_custom_voice_model,
            remove_custom_voice_model,
            set_custom_cloning_model,
            set_custom_dictation_model,
            add_voice_sample_from_file,
            start_voice_sample,
            stop_voice_sample,
            cancel_voice_sample,
            remove_voice_sample,
            play_voice_sample,
            start_dictation,
            stop_dictation,
            cancel_dictation,
            speak,
            stop_reading,
            preview_voice,
            speech_voices,
            speech_jobs,
            start_speech_file,
            preview_speech_file,
            cancel_speech_job,
            dismiss_speech_job,
            read_speech_text,
            reveal_speech_file,
            open_microphone_privacy,
            list_downloads,
            cancel_download,
            dismiss_download,
            security_settings,
            set_security_settings,
            spending,
            rag_status,
            set_rag_settings,
            index_documents,
            search_documents,
            list_memories,
            add_memory,
            update_memory,
            delete_memory,
            clear_memories,
            set_spend_limits,
            fallback_models,
            set_fallback_models,
            language,
            set_language,
            preferences,
            set_preferences,
            runs_in_tray,
            open_external,
            diagnostics,
            open_logs_folder,
            create_backup,
            restore_backup,
            check_update,
            install_update,
            companion::companion_settings,
            companion::set_companion_settings,
            companion::companion_spontaneous,
            companion::companion_reminder_fallback,
            companion::set_companion_quiet,
            companion::companion_initiative_feedback,
            companion::list_reminders,
            companion::delete_reminder,
            companion::companion_prompt_preview,
            companion::companion_try,
            companion::companion_fill_profile,
            companion::list_companions,
            companion::import_companion,
            companion::export_companion,
            companion::duplicate_companion,
            companion::review_companion,
            companion::save_companion_text,
            companion::set_companion_image,
            companion::delete_companion,
            companion::companion_avatar,
            companion::companion_preview,
            companion::companion_vrm,
            companion::companion_vrm_info,
            companion::set_companion_vrm,
            companion::set_companion_vrm_emotion,
            companion::companion_cursor,
            companion::active_companion,
            companion::companion_hit_areas,
            companion::companion_menu,
            companion::companion_try_size,
            companion::set_companion_size,
            companion::companion_ground,
            companion::companion_idle_seconds,
            companion::open_main_window,
            companion::set_companion_shown,
            companion::companion_shown,
            companion::companion_send,
            companion::companion_speak,
            companion::set_companion_voice,
            companion::set_companion_voice_sample_file,
            companion::stop_voice_sample_for_companion,
            companion::set_companion_voice_piper,
            companion::preview_companion_voice,
            companion::companion_stop,
            companion::companion_conversation,
            companion::companion_look,
            companion::companion_snip,
            companion::companion_snip_done,
            companion::companion_pause_screen,
            companion::companion_resume_screen,
        ])
        .build(tauri::generate_context!())
        .expect("errore durante l'avvio dell'app");

    app.run(|handle, event| {
        // Chiusa l'ultima finestra il processo resterebbe senza motivo di
        // vivere: se l'utente lo preferisce, resta invece nell'area di notifica.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = &event
            && let (Some(core), Some(lifecycle)) = (
                handle.try_state::<Arc<Core>>(),
                handle.try_state::<Arc<Lifecycle>>(),
            )
            && lifecycle.tray.load(Ordering::Relaxed)
            && !lifecycle.quitting.load(Ordering::Relaxed)
            && core.preferences().keep_running
        {
            api.prevent_exit();
            return;
        }
        // Alla chiusura il modello va scaricato, altrimenti llama-server
        // resterebbe in esecuzione con la memoria occupata.
        if let RunEvent::Exit = event
            && let Some(core) = handle.try_state::<Arc<Core>>()
        {
            app_core::log::info("chiusura dell'app");
            // Prima si toglie il file di blocco: i client non devono trovare
            // un nucleo che sta per sparire.
            if let Some(api) = handle.try_state::<Arc<LocalApi>>()
                && let Some(running) = tauri::async_runtime::block_on(api.handle.lock()).take()
            {
                tauri::async_runtime::block_on(running.stop());
            }
            // Gli agenti al lavoro si fermano: comandi in corso compresi.
            core.stop_all_sessions();
            tauri::async_runtime::block_on(core.unload_model());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_aprono_solo_indirizzi_web_e_di_posta() {
        assert!(external_url(" https://esempio.it/pagina ").is_ok());
        assert!(external_url("http://esempio.it").is_ok());
        assert!(external_url("mailto:qualcuno@esempio.it").is_ok());
        for refused in [
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "C:\\Windows\\notepad.exe",
            "non è un indirizzo",
        ] {
            assert!(external_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn la_finestra_mostra_solo_le_pagine_dell_app() {
        let url = |u: &str| tauri::Url::parse(u).unwrap();
        assert!(is_app_page(&url("tauri://localhost/index.html")));
        assert!(is_app_page(&url("http://tauri.localhost/")));
        assert!(is_app_page(&url("https://tauri.localhost/assets/a.js")));
        assert!(!is_app_page(&url("https://esempio.it/")));
        assert!(!is_app_page(&url("https://tauri.localhost.esempio.it/")));
        assert!(!is_app_page(&url("file:///C:/Users/")));
        // Il server di Vite solo durante lo sviluppo.
        assert_eq!(
            is_app_page(&url("http://localhost:1420/")),
            cfg!(debug_assertions)
        );
    }

    #[test]
    fn gli_eventi_arrivano_all_interfaccia_nella_forma_attesa() {
        let json = |event: ChatEvent| serde_json::to_value(StreamEvent::from(event)).unwrap();
        assert_eq!(
            json(ChatEvent::Text("ciao".into())),
            serde_json::json!({"type": "text", "text": "ciao"})
        );
        assert_eq!(
            json(ChatEvent::Reasoning("penso".into())),
            serde_json::json!({"type": "reasoning", "text": "penso"})
        );
        assert_eq!(json(ChatEvent::Saved), serde_json::json!({"type": "saved"}));
        assert_eq!(
            json(ChatEvent::ToolRequest {
                id: "c1:x".into(),
                name: "write_file".into(),
                summary: "Scrivere".into(),
                arguments: serde_json::json!({"path": "a.txt"}),
            }),
            serde_json::json!({"type": "toolRequest", "id": "c1:x", "name": "write_file",
                               "summary": "Scrivere", "arguments": {"path": "a.txt"}})
        );
        assert_eq!(
            json(ChatEvent::ModelSwitch {
                from: "gemini-pro".into(),
                to: "gemini-flash".into(),
                reason: "occupato".into(),
            }),
            serde_json::json!({"type": "modelSwitch", "from": "gemini-pro",
                               "to": "gemini-flash", "reason": "occupato"})
        );
    }

    #[test]
    fn la_notifica_di_un_esecuzione_pianificata() {
        let event = ScheduleEvent {
            schedule_id: 1,
            agent_name: "Notturno".into(),
            outcome: ScheduleOutcome::Done,
            note: None,
            session_id: Some(3),
            summary: "Ho riassunto 4 file.".into(),
            refused: 2,
            notify: true,
        };
        assert_eq!(
            schedule_notice(false, &event),
            (
                "Notturno ha finito".to_string(),
                "Ho riassunto 4 file.\n2 azioni rifiutate: chiedevano una conferma.".to_string()
            )
        );
        let skipped = ScheduleEvent {
            outcome: ScheduleOutcome::Skipped,
            note: Some(
                "Esecuzione persa: all'ora stabilita l'app era chiusa o il PC spento.".into(),
            ),
            summary: String::new(),
            refused: 0,
            ..event
        };
        let (title, body) = schedule_notice(true, &skipped);
        assert_eq!(title, "Notturno: run skipped");
        assert!(body.starts_with("Run missed"), "{body}");
    }

    #[test]
    fn il_menu_dell_area_di_notifica_segue_la_lingua() {
        assert_eq!(tray_labels(true), ("Open PersonAIly Hub", "Quit"));
        assert_eq!(tray_labels(false), ("Apri PersonAIly Hub", "Esci"));
        assert_eq!(companion_label(false, false), "Mostra il companion");
        assert_eq!(companion_label(true, true), "Hide the companion");
    }

    /// Ogni comando che l'interfaccia chiama (`invoke("nome")` in `api.ts`)
    /// deve essere registrato qui: altrimenti fallisce solo quando l'utente
    /// tocca il pulsante.
    #[test]
    fn i_comandi_dell_interfaccia_esistono() {
        let source = include_str!("lib.rs");
        let start = source
            .find("generate_handler![")
            .expect("elenco dei comandi");
        let end = start + source[start..].find(']').unwrap();
        let registered: Vec<&str> = source[start + "generate_handler![".len()..end]
            .split(',')
            .map(str::trim)
            .map(|name| name.rsplit("::").next().unwrap_or(name))
            .filter(|name| !name.is_empty())
            .collect();
        let api = concat!(
            include_str!("../../src/api.ts"),
            include_str!("../../src/companion/api.ts")
        );
        let mut called = Vec::new();
        for (i, _) in api.match_indices("invoke<") {
            let rest = &api[i..];
            let Some(open) = rest.find("(\"") else {
                continue;
            };
            let name: String = rest[open + 2..].chars().take_while(|&c| c != '"').collect();
            called.push(name);
        }
        assert!(
            called.len() > 50,
            "trovati solo {} comandi in api.ts",
            called.len()
        );
        let missing: Vec<&String> = called
            .iter()
            .filter(|name| !registered.contains(&name.as_str()))
            .collect();
        assert!(missing.is_empty(), "comandi non registrati: {missing:?}");
    }
}
