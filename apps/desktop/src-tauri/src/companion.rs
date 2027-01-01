//! La finestra del companion sul desktop (ADR 0033): trasparente, senza
//! bordi, sempre in primo piano, fuori dalla barra delle applicazioni e dalle
//! catture dello schermo. I clic passano alle finestre sotto, tranne sul
//! personaggio: un controllo a intervalli confronta il mouse con le zone che
//! l'interfaccia dichiara cliccabili e accende o spegne il passaggio dei clic.
//! Qui c'è solo la finestra: personaggi e impostazioni stanno nel nucleo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::companion::{
    AvatarData, CompanionInfo, CompanionText, ImageSlot, ImportOutcome, Profile,
};
use app_core::screen::ScreenArea;
use app_core::vrm::VrmInfo;
use app_core::{
    CharacterSize, CompanionPosition, CompanionSettings, Core, Occasion, Reminder,
    SpontaneousOutcome,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use tauri::ipc::Channel;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{CmdResult, CoreState, StreamEvent, blocking, stream_to, text};

pub const COMPANION_WINDOW: &str = "companion";
/// La finestra che copre lo schermo per scegliere la zona da far guardare.
pub const SNIP_WINDOW: &str = "companion-snip";
/// Ogni quanto si guarda dove sta il mouse.
const POLL: Duration = Duration::from_millis(40);
/// Dopo quanto tempo fermo si salva la posizione.
const SAVE_AFTER: Duration = Duration::from_millis(700);
/// Lo spazio del personaggio, in pixel logici, a grandezza 1.
const CHARACTER: f64 = 180.0;
/// Lo spazio sopra il personaggio per il fumetto.
const BUBBLE: f64 = 190.0;
const MIN_WIDTH: f64 = 320.0;

/// Un rettangolo cliccabile, in pixel CSS dentro la finestra.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct HitArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Lo stato della finestra, condiviso con il controllo del mouse.
#[derive(Default)]
pub struct CompanionWindow {
    areas: Mutex<Vec<HitArea>>,
    /// Una posizione nuova da salvare, con l'ora dell'ultimo spostamento.
    moved: Mutex<Option<(PhysicalPosition<i32>, Instant)>>,
    /// La scorciatoia globale registrata ora (nel formato del plugin).
    registered: Mutex<Option<String>>,
    /// Il tasto è premuto e il microfono è aperto: le ripetizioni si ignorano.
    listening: AtomicBool,
    /// Quando si è lasciato il tasto l'ultima volta (vedi [`STALE_PRESS`]).
    released: Mutex<Option<Instant>>,
    /// Modalità fantasma: il personaggio è trasparente ai clic (fase 4).
    ghost: AtomicBool,
    /// La scorciatoia della modalità fantasma registrata ora.
    ghost_registered: Mutex<Option<String>>,
}

/// Windows ripete il messaggio della scorciatoia finché il tasto è giù, e
/// uno di questi può arrivare appena dopo il rilascio: una "pressione" così
/// vicina al rilascio si ignora, o il microfono si riaprirebbe da solo.
const STALE_PRESS: Duration = Duration::from_millis(500);

type WindowState<'a> = State<'a, Arc<CompanionWindow>>;

/// Un personaggio VRM è una figura intera in piedi: il suo spazio è più alto
/// che largo (come nell'interfaccia).
const VRM_TALL: f64 = 1.6;

/// La grandezza della finestra, in pixel logici: la grandezza generale per
/// altezza e larghezza del personaggio.
fn window_size(scale: f32, vrm: bool, size: CharacterSize) -> (f64, f64) {
    let character = CHARACTER * scale as f64;
    let width = character * size.width as f64;
    let height = if vrm { character * VRM_TALL } else { character } * size.height as f64;
    ((width + 40.0).max(MIN_WIDTH), height + BUBBLE)
}

/// Rimette la finestra della grandezza giusta per il personaggio scelto;
/// cresce o cala verso l'alto, così i piedi restano dove sono.
fn fit_window(app: &AppHandle, core: &Core) {
    fit_window_to(app, core, core.active_character_size());
}

/// Come [`fit_window`], con altezza e larghezza date (l'anteprima di
/// «Modifica altezza», non ancora salvata).
fn fit_window_to(app: &AppHandle, core: &Core, size: CharacterSize) {
    let Some(window) = app.get_webview_window(COMPANION_WINDOW) else {
        return;
    };
    let (width, height) = window_size(
        core.companion_settings().scale,
        core.companion_is_vrm(),
        size,
    );
    if let (Ok(position), Ok(old), Ok(scale)) = (
        window.outer_position(),
        window.outer_size(),
        window.scale_factor(),
    ) {
        let new_height = (height * scale) as i32;
        let new_width = (width * scale) as i32;
        if (new_width, new_height) == (old.width as i32, old.height as i32) {
            return;
        }
        let _ = window.set_size(tauri::LogicalSize::new(width, height));
        let _ = window.set_position(PhysicalPosition::new(
            position.x + (old.width as i32 - new_width) / 2,
            position.y + old.height as i32 - new_height,
        ));
    }
}

fn english(app: &AppHandle) -> bool {
    match app
        .try_state::<Arc<Core>>()
        .and_then(|c| c.language().ok().flatten())
    {
        Some(lang) => lang == "en",
        None => !app_core::system_language_is_italian(),
    }
}

// ── Aprire e chiudere ───────────────────────────────────────────────────

/// Il punto in cui aprire la finestra: dove l'utente l'aveva lasciata, se
/// quello schermo c'è ancora; altrimenti in basso a destra su quello principale.
fn initial_position(
    app: &AppHandle,
    saved: Option<&CompanionPosition>,
    size: (f64, f64),
) -> Option<PhysicalPosition<i32>> {
    let monitors = app.available_monitors().ok()?;
    if let Some(saved) = saved {
        let on_screen = monitors.iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            let same = saved.monitor.is_none() || m.name() == saved.monitor.as_ref();
            same && saved.x >= p.x - 100
                && saved.x < p.x + s.width as i32 - 50
                && saved.y >= p.y - 100
                && saved.y < p.y + s.height as i32 - 50
        });
        if on_screen {
            return Some(PhysicalPosition::new(saved.x, saved.y));
        }
    }
    let monitor = app
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| monitors.into_iter().next())?;
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let (w, h) = ((size.0 * scale) as i32, (size.1 * scale) as i32);
    Some(PhysicalPosition::new(
        area.position.x + area.size.width as i32 - w - (24.0 * scale) as i32,
        area.position.y + area.size.height as i32 - h,
    ))
}

fn is_wayland() -> bool {
    cfg!(target_os = "linux")
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("wayland")))
}

/// Apre la finestra del companion, se non c'è già.
pub fn open(app: &AppHandle) {
    if app.get_webview_window(COMPANION_WINDOW).is_some() {
        return;
    }
    let Some(core) = app.try_state::<Arc<Core>>().map(|c| c.inner().clone()) else {
        return;
    };
    let settings = core.companion_settings();
    let size = window_size(
        settings.scale,
        core.companion_is_vrm(),
        core.active_character_size(),
    );
    let position = initial_position(app, settings.position.as_ref(), size);
    // Su Windows una finestra creata dentro un callback del thread principale
    // (menu, icona) non parte: si crea da un altro thread, come quella principale.
    let app = app.clone();
    std::thread::spawn(move || {
        let builder = WebviewWindowBuilder::new(
            &app,
            COMPANION_WINDOW,
            WebviewUrl::App("companion.html".into()),
        )
        .title("PersonAIly Hub Companion")
        .inner_size(size.0, size.1)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        // Il personaggio non deve vedere sé stesso nelle catture dello schermo.
        .content_protected(true)
        .visible(false)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_menu_event(move |window, event| menu_action(window.app_handle(), event.id.as_ref()));
        match builder.build() {
            Ok(window) => {
                if let Some(position) = position {
                    let _ = window.set_position(position);
                }
                if let Some(state) = app.try_state::<Arc<CompanionWindow>>() {
                    state.ghost.store(false, Ordering::SeqCst);
                }
                // Su Linux/GTK `set_ignore_cursor_events(true)` e `set_always_on_top(true)`
                // vanno applicati dopo `show()`, quando la GdkWindow è stata creata e mappata.
                // Su Wayland `cursor_position()` globale non è disponibile: non si attiva
                // il click-through iniziale (altrimenti il personaggio resterebbe non cliccabile).
                let _ = window.show();
                let _ = window.set_always_on_top(true);
                if !is_wayland() {
                    let _ = window.set_ignore_cursor_events(true);
                }
                spawn_poller(&app, window);
                crate::refresh_tray(&app);
                sync_shortcut(&app);
                app_core::log::info("companion aperto");
            }
            Err(e) => app_core::log::error(format!("finestra del companion non aperta: {e}")),
        }
    });
}

/// Chiude la finestra del companion, se c'è.
pub fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(COMPANION_WINDOW) {
        save_pending(app);
        let _ = window.destroy();
        app_core::log::info("companion chiuso");
    }
    sync_shortcut(app);
}

// ── Premi e parla, da qualunque finestra ────────────────────────────────

/// Una scorciatoia dell'app ("Ctrl+Alt+Space", come la scrive il browser)
/// nel formato del plugin, che chiama il tasto Windows "Super".
fn to_global(shortcut: &str) -> Option<String> {
    if shortcut.trim().is_empty() {
        return None;
    }
    let parts: Vec<&str> = shortcut
        .split('+')
        .map(|part| match part {
            "Meta" => "Super",
            other => other,
        })
        .collect();
    Some(parts.join("+"))
}

/// La scorciatoia che il companion deve ascoltare adesso: la sua, oppure
/// quella della chat quando la finestra principale non è in primo piano.
fn wanted_shortcut(app: &AppHandle) -> Option<String> {
    if !is_open(app) {
        return None;
    }
    let core = app.try_state::<Arc<Core>>()?;
    let settings = core.companion_settings();
    if settings.shortcut_shared {
        let main_focused = app
            .get_webview_window(crate::MAIN_WINDOW)
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        if main_focused {
            return None;
        }
        to_global(&core.voice_settings().shortcut)
    } else {
        to_global(&settings.shortcut)
    }
}

/// Registra la scorciatoia giusta e toglie quella di prima. Si chiama quando
/// il companion si apre o si chiude, quando cambiano le scelte e quando la
/// finestra principale prende o perde il fuoco.
pub fn sync_shortcut(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<CompanionWindow>>() else {
        return;
    };
    sync_ghost_shortcut(app, &state);
    let wanted = wanted_shortcut(app);
    let mut registered = state.registered.lock().unwrap_or_else(|e| e.into_inner());
    if *registered == wanted {
        return;
    }
    let shortcuts = app.global_shortcut();
    if let Some(old) = registered.take() {
        let _ = shortcuts.unregister(old.as_str());
    }
    if let Some(new) = wanted {
        match shortcuts.register(new.as_str()) {
            Ok(()) => *registered = Some(new),
            Err(e) => {
                app_core::log::warn(format!(
                    "scorciatoia del companion «{new}» non registrata: {e}"
                ));
                let _ = app.emit_to(
                    COMPANION_WINDOW,
                    "companion-error",
                    format!("La scorciatoia «{new}» non si può usare: forse la usa già un altro programma."),
                );
            }
        }
    }
}

/// La scorciatoia della modalità fantasma, solo con il companion aperto.
fn sync_ghost_shortcut(app: &AppHandle, state: &CompanionWindow) {
    let wanted = if is_open(app) {
        app.try_state::<Arc<Core>>()
            .and_then(|core| to_global(&core.companion_settings().ghost_shortcut))
    } else {
        None
    };
    let mut registered = state
        .ghost_registered
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if *registered == wanted {
        return;
    }
    let shortcuts = app.global_shortcut();
    if let Some(old) = registered.take() {
        let _ = shortcuts.unregister(old.as_str());
    }
    if let Some(new) = wanted {
        match shortcuts.register(new.as_str()) {
            Ok(()) => *registered = Some(new),
            Err(e) => app_core::log::warn(format!(
                "scorciatoia della modalità fantasma «{new}» non registrata: {e}"
            )),
        }
    }
}

/// Accende o spegne la modalità fantasma.
pub fn toggle_ghost(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<CompanionWindow>>() else {
        return;
    };
    let ghost = !state.ghost.fetch_xor(true, Ordering::SeqCst);
    let _ = app.emit_to(COMPANION_WINDOW, "companion-ghost", ghost);
    crate::refresh_tray(app);
}

/// La modalità fantasma è accesa.
pub fn is_ghost(app: &AppHandle) -> bool {
    app.try_state::<Arc<CompanionWindow>>()
        .is_some_and(|s| s.ghost.load(Ordering::SeqCst))
}

/// Una scorciatoia globale premuta o lasciata: quella della modalità
/// fantasma, oppure quella per parlare.
pub fn global_shortcut(
    app: &AppHandle,
    shortcut: &tauri_plugin_global_shortcut::Shortcut,
    state: ShortcutState,
) {
    let ghost = app
        .try_state::<Arc<CompanionWindow>>()
        .and_then(|s| s.ghost_registered.lock().ok().and_then(|r| r.clone()));
    let is_ghost = ghost
        .and_then(|g| g.parse::<tauri_plugin_global_shortcut::Shortcut>().ok())
        .is_some_and(|g| g == *shortcut);
    if is_ghost {
        if state == ShortcutState::Pressed {
            toggle_ghost(app);
        }
        return;
    }
    shortcut_event(app, state);
}

/// Il tasto del companion premuto o lasciato, ovunque nel sistema.
pub fn shortcut_event(app: &AppHandle, state: ShortcutState) {
    let (Some(window), Some(core)) = (
        app.try_state::<Arc<CompanionWindow>>(),
        app.try_state::<Arc<Core>>(),
    ) else {
        return;
    };
    let core = core.inner().clone();
    let app = app.clone();
    match state {
        ShortcutState::Pressed => {
            let stale = window
                .released
                .lock()
                .ok()
                .and_then(|r| *r)
                .is_some_and(|at| at.elapsed() < STALE_PRESS);
            if stale || window.listening.swap(true, Ordering::SeqCst) {
                return;
            }
            core.companion_stop();
            let _ = app.emit_to(COMPANION_WINDOW, "companion-listening", true);
            tauri::async_runtime::spawn(async move {
                if let Err(e) = core.start_dictation().await {
                    if let Some(w) = app.try_state::<Arc<CompanionWindow>>() {
                        w.listening.store(false, Ordering::SeqCst);
                    }
                    let _ = app.emit_to(COMPANION_WINDOW, "companion-listening", false);
                    let _ = app.emit_to(COMPANION_WINDOW, "companion-error", text(e));
                }
            });
        }
        ShortcutState::Released => {
            if let Ok(mut released) = window.released.lock() {
                *released = Some(Instant::now());
            }
            if !window.listening.swap(false, Ordering::SeqCst) {
                return;
            }
            let _ = app.emit_to(COMPANION_WINDOW, "companion-listening", false);
            tauri::async_runtime::spawn(async move {
                match core.stop_dictation().await {
                    Ok(heard) if !heard.trim().is_empty() => {
                        let _ = app.emit_to(COMPANION_WINDOW, "companion-heard", heard);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = app.emit_to(COMPANION_WINDOW, "companion-error", text(e));
                    }
                }
            });
        }
    }
}

// ── Parlare con il companion ────────────────────────────────────────────

/// Manda un messaggio al companion; la risposta arriva a pezzi su `on_event`.
#[tauri::command]
pub async fn companion_send(
    app: AppHandle,
    core: CoreState<'_>,
    message: String,
    on_event: Channel<StreamEvent>,
) -> CmdResult<Option<String>> {
    let outcome = core.companion_send(&message, stream_to(on_event)).await;
    // Il modello può aver messo in pausa la vista dello schermo.
    screen_changed(&app, &core);
    Ok(outcome.map_err(text)?.notice)
}

/// "Guarda": cattura lo schermo e lo manda al companion con il messaggio
/// (o con uno di base, se è vuoto).
#[tauri::command]
pub async fn companion_look(
    app: AppHandle,
    core: CoreState<'_>,
    message: String,
    area: Option<ScreenArea>,
    on_event: Channel<StreamEvent>,
) -> CmdResult<Option<String>> {
    let outcome = core
        .companion_look(&message, area, stream_to(on_event))
        .await;
    screen_changed(&app, &core);
    Ok(outcome.map_err(text)?.notice)
}

// ── L'iniziativa (fase 4) ───────────────────────────────────────────────

/// Ogni quanto si controlla se il companion ha qualcosa da dire.
const INITIATIVE_EVERY: Duration = Duration::from_secs(20);

/// L'orologio dell'iniziativa e dei promemoria: gira sempre, anche con il
/// companion nascosto, perché i promemoria arrivano comunque (come notifica).
pub fn spawn_initiative(app: AppHandle, core: Arc<Core>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(INITIATIVE_EVERY);
            let open = is_open(&app);
            let outcome = core.companion_tick(idle_seconds(), open);
            for reminder in &outcome.notify {
                notify_reminder(&app, reminder);
            }
            if let Some(occasion) = outcome.occasion {
                let _ = app.emit_to(COMPANION_WINDOW, "companion-occasion", occasion);
            }
        }
    });
}

/// Un promemoria come notifica di Windows.
fn notify_reminder(app: &AppHandle, reminder: &Reminder) {
    use tauri_plugin_notification::NotificationExt;
    let title = if english(app) {
        "Reminder"
    } else {
        "Promemoria"
    };
    if let Err(e) = app
        .notification()
        .builder()
        .title(title)
        .body(&reminder.text)
        .show()
    {
        app_core::log::warn(format!("notifica del promemoria non mostrata: {e}"));
    }
}

/// Il companion parla di sua iniziativa; la risposta arriva a pezzi.
#[tauri::command]
pub async fn companion_spontaneous(
    app: AppHandle,
    core: CoreState<'_>,
    occasion: Occasion,
    on_event: Channel<StreamEvent>,
) -> CmdResult<SpontaneousOutcome> {
    let outcome = core
        .companion_spontaneous(&occasion, stream_to(on_event))
        .await;
    screen_changed(&app, &core);
    outcome.map_err(text)
}

/// Un promemoria che il companion non ha potuto dire (niente modello): notifica.
#[tauri::command]
pub fn companion_reminder_fallback(app: AppHandle, content: String) {
    notify_reminder(
        &app,
        &Reminder {
            id: 0,
            due_at: 0,
            text: content,
        },
    );
}

fn set_quiet(app: &AppHandle, minutes: Option<u32>) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        match core.set_companion_quiet(minutes) {
            Ok(saved) => {
                let _ = app.emit("companion-changed", saved);
            }
            Err(e) => app_core::log::warn(format!("non disturbare non cambiato: {e}")),
        }
    }
    crate::refresh_tray(app);
}

/// "Non disturbare" a mano per `minutes`; `None` lo toglie.
#[tauri::command]
pub fn set_companion_quiet(app: AppHandle, minutes: Option<u32>) {
    set_quiet(&app, minutes);
}

/// "Meno spesso" (`less`) o "Non ora" sotto un intervento spontaneo.
#[tauri::command]
pub fn companion_initiative_feedback(
    app: AppHandle,
    core: CoreState<'_>,
    less: bool,
) -> CmdResult<()> {
    let saved = core.companion_initiative_feedback(less).map_err(text)?;
    let _ = app.emit("companion-changed", saved);
    Ok(())
}

#[tauri::command(async)]
pub fn list_reminders(core: CoreState<'_>) -> CmdResult<Vec<Reminder>> {
    core.list_reminders().map_err(text)
}

#[tauri::command(async)]
pub fn delete_reminder(core: CoreState<'_>, id: i64) -> CmdResult<()> {
    core.delete_reminder(id).map_err(text)
}

// ── La scheda del personaggio ───────────────────────────────────────────

#[tauri::command(async)]
pub fn companion_prompt_preview(
    core: CoreState<'_>,
    id: String,
    draft: CompanionText,
) -> CmdResult<String> {
    core.companion_prompt_preview(&id, &draft).map_err(text)
}

#[tauri::command]
pub async fn companion_try(
    core: CoreState<'_>,
    id: String,
    draft: CompanionText,
    question: String,
) -> CmdResult<String> {
    core.companion_try(&id, &draft, &question)
        .await
        .map_err(text)
}

#[tauri::command]
pub async fn companion_fill_profile(
    core: CoreState<'_>,
    description: String,
) -> CmdResult<Profile> {
    core.companion_fill_profile(&description)
        .await
        .map_err(text)
}

// ── La vista dello schermo ──────────────────────────────────────────────

/// "Guarda": copre lo schermo del companion con una finestra trasparente in
/// cui l'utente sceglie la zona (o tutto lo schermo). Prima controlla che il
/// companion possa guardare, così un errore arriva subito.
#[tauri::command(async)]
pub fn companion_snip(app: AppHandle, core: CoreState<'_>) -> CmdResult<()> {
    core.companion_can_look().map_err(text)?;
    if let Some(window) = app.get_webview_window(SNIP_WINDOW) {
        let _ = window.set_focus();
        return Ok(());
    }
    let monitor = app
        .get_webview_window(COMPANION_WINDOW)
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
        .ok_or_else(|| "Schermo non trovato.".to_string())?;
    let window = WebviewWindowBuilder::new(&app, SNIP_WINDOW, WebviewUrl::App("snip.html".into()))
        .title("PersonAIly Hub")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Non deve finire nella cattura che serve a scegliere.
        .content_protected(true)
        .visible(false)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
        .map_err(text)?;
    let _ = window.set_position(*monitor.position());
    let _ = window.set_size(*monitor.size());
    let _ = window.show();
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    Ok(())
}

/// La zona scelta, in pixel CSS dentro la finestra di selezione; `None` =
/// tutto lo schermo. Chiude la finestra e lo dice al companion.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct SnipArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Esito della selezione, per la finestra del companion.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Snipped {
    cancelled: bool,
    area: Option<ScreenArea>,
}

#[tauri::command]
pub fn companion_snip_done(window: WebviewWindow, area: Option<SnipArea>, cancelled: bool) {
    let app = window.app_handle().clone();
    let physical = match (area, window.outer_position(), window.scale_factor()) {
        (Some(a), Ok(origin), Ok(scale)) if !cancelled => Some(ScreenArea {
            x: origin.x + (a.x * scale).round() as i32,
            y: origin.y + (a.y * scale).round() as i32,
            width: (a.width * scale).round().max(0.0) as u32,
            height: (a.height * scale).round().max(0.0) as u32,
        }),
        _ => None,
    };
    let _ = window.destroy();
    let _ = app.emit_to(
        COMPANION_WINDOW,
        "companion-snipped",
        Snipped {
            cancelled,
            area: physical,
        },
    );
}

/// Avvisa finestre e menu che la pausa della vista può essere cambiata.
fn screen_changed(app: &AppHandle, core: &Core) {
    let _ = app.emit("companion-changed", core.companion_settings());
    crate::refresh_tray(app);
}

/// "Non guardare" dall'app, dal menu o dal fumetto; `None` = finché non lo dici.
pub fn pause_screen(app: &AppHandle, minutes: Option<u32>) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        if let Err(e) = core.pause_screen(minutes) {
            text(e);
        }
        screen_changed(app, &core);
    }
}

/// Riprendere a guardare: dall'interfaccia lo decide l'utente.
pub fn resume_screen(app: &AppHandle) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        if let Err(e) = core.resume_screen() {
            text(e);
        }
        screen_changed(app, &core);
    }
}

#[tauri::command]
pub fn companion_pause_screen(app: AppHandle, minutes: Option<u32>) {
    pause_screen(&app, minutes);
}

#[tauri::command]
pub fn companion_resume_screen(app: AppHandle) {
    resume_screen(&app);
}

/// Legge la risposta mentre arriva, con la voce del personaggio.
#[tauri::command(async)]
pub fn companion_speak(core: CoreState<'_>, markdown: String, done: bool) -> CmdResult<()> {
    core.companion_speak(&markdown, done).map_err(text)
}

#[tauri::command(async)]
pub fn set_companion_voice(
    core: CoreState<'_>,
    id: String,
    voice: Option<app_core::companion::PackVoice>,
) -> CmdResult<()> {
    core.set_companion_voice(&id, voice)
        .map(|_| ())
        .map_err(text)
}

#[tauri::command]
pub async fn set_companion_voice_sample_file(
    core: CoreState<'_>,
    id: String,
    path: String,
    rate: Option<f32>,
) -> CmdResult<()> {
    core.set_companion_voice_sample_file(&id, &path, rate)
        .await
        .map(|_| ())
        .map_err(text)
}

#[tauri::command]
pub async fn stop_voice_sample_for_companion(
    core: CoreState<'_>,
    id: String,
    rate: Option<f32>,
) -> CmdResult<()> {
    core.stop_voice_sample_for_companion(&id, rate)
        .await
        .map(|_| ())
        .map_err(text)
}

#[tauri::command]
pub async fn set_companion_voice_piper(
    core: CoreState<'_>,
    id: String,
    path: String,
    rate: Option<f32>,
) -> CmdResult<()> {
    core.set_companion_voice_piper(&id, &path, rate)
        .await
        .map(|_| ())
        .map_err(text)
}

#[tauri::command(async)]
pub fn preview_companion_voice(core: CoreState<'_>, id: String, sample: String) -> CmdResult<()> {
    core.preview_companion_voice(&id, &sample).map_err(text)
}

/// Ferma la risposta e la lettura.
#[tauri::command(async)]
pub fn companion_stop(core: CoreState<'_>) {
    core.companion_stop();
}

/// La conversazione del companion, per aprirla nella chat.
#[tauri::command(async)]
pub fn companion_conversation(core: CoreState<'_>) -> CmdResult<i64> {
    core.companion_conversation().map_err(text)
}

/// Mostra o nasconde il companion e lo ricorda per il prossimo avvio.
pub fn set_shown(app: &AppHandle, shown: bool) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        let mut settings = core.companion_settings();
        settings.enabled = shown;
        if let Err(e) = core.set_companion_settings(&settings) {
            text(e);
        }
        let _ = app.emit("companion-changed", core.companion_settings());
    }
    if shown {
        open(app);
    } else {
        close(app);
    }
    crate::refresh_tray(app);
}

pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(COMPANION_WINDOW).is_some()
}

// ── Il mouse e la posizione ─────────────────────────────────────────────

/// Il controllo a intervalli: passaggio dei clic e salvataggio della
/// posizione. Finisce quando la finestra si chiude.
fn spawn_poller(app: &AppHandle, window: WebviewWindow) {
    let app = app.clone();
    let wayland = is_wayland();
    std::thread::spawn(move || {
        let mut ignoring = !wayland;
        loop {
            std::thread::sleep(POLL);
            if app.get_webview_window(COMPANION_WINDOW).is_none() {
                break;
            }
            let Some(state) = app.try_state::<Arc<CompanionWindow>>() else {
                break;
            };
            let ghost = state.ghost.load(Ordering::SeqCst);
            let want_ignore = if wayland {
                ghost
            } else {
                ghost || !cursor_over_character(&window, &state)
            };
            if want_ignore != ignoring && window.is_visible().unwrap_or(false) {
                ignoring = want_ignore;
                let _ = window.set_ignore_cursor_events(ignoring);
            }
            let due = state
                .moved
                .lock()
                .ok()
                .and_then(|m| *m)
                .is_some_and(|(_, at)| at.elapsed() >= SAVE_AFTER);
            if due {
                save_pending(&app);
            }
        }
    });
}

fn cursor_over_character(window: &WebviewWindow, state: &CompanionWindow) -> bool {
    let (Ok(cursor), Ok(origin), Ok(scale)) = (
        window.cursor_position(),
        window.inner_position(),
        window.scale_factor(),
    ) else {
        return false;
    };
    let x = (cursor.x - origin.x as f64) / scale;
    let y = (cursor.y - origin.y as f64) / scale;
    state.areas.lock().is_ok_and(|areas| {
        areas
            .iter()
            .any(|a| x >= a.x && x < a.x + a.width && y >= a.y && y < a.y + a.height)
    })
}

/// La finestra si è spostata (trascinata o mentre cammina): si salva quando
/// resta ferma per un attimo.
pub fn moved(app: &AppHandle, position: PhysicalPosition<i32>) {
    if let Some(state) = app.try_state::<Arc<CompanionWindow>>()
        && let Ok(mut moved) = state.moved.lock()
    {
        *moved = Some((position, Instant::now()));
    }
}

fn save_pending(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<CompanionWindow>>() else {
        return;
    };
    let Some((position, _)) = state.moved.lock().ok().and_then(|mut m| m.take()) else {
        return;
    };
    let monitor = app
        .get_webview_window(COMPANION_WINDOW)
        .and_then(|w| w.current_monitor().ok().flatten())
        .and_then(|m| m.name().cloned());
    if let Some(core) = app.try_state::<Arc<Core>>()
        && let Err(e) = core.set_companion_position(CompanionPosition {
            x: position.x,
            y: position.y,
            monitor,
        })
    {
        text(e);
    }
}

// ── Il menu del personaggio ─────────────────────────────────────────────

fn menu_action(app: &AppHandle, id: &str) {
    match id {
        "companion-open-app" => crate::show_main(app),
        "companion-hide" => set_shown(app, false),
        "companion-resize" => {
            let _ = app.emit_to(COMPANION_WINDOW, "companion-resize", ());
        }
        "companion-walk" => {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                let mut settings = core.companion_settings();
                settings.walk = !settings.walk;
                match core.set_companion_settings(&settings) {
                    Ok(saved) => {
                        let _ = app.emit("companion-changed", saved);
                    }
                    Err(e) => {
                        text(e);
                    }
                }
            }
        }
        other => {
            screen_menu_action(app, other);
        }
    }
}

/// Il menu del tasto destro sul personaggio, nella lingua dell'interfaccia.
#[tauri::command]
pub fn companion_menu(window: WebviewWindow, core: CoreState<'_>) -> CmdResult<()> {
    let app = window.app_handle();
    let en = english(app);
    let label = |it: &'static str, en_text: &'static str| if en { en_text } else { it };
    let open = MenuItem::with_id(
        app,
        "companion-open-app",
        label("Apri PersonAIly Hub", "Open PersonAIly Hub"),
        true,
        None::<&str>,
    )
    .map_err(text)?;
    let walk = CheckMenuItem::with_id(
        app,
        "companion-walk",
        label("Passeggia da solo", "Walk around"),
        true,
        core.companion_settings().walk,
        None::<&str>,
    )
    .map_err(text)?;
    let resize = MenuItem::with_id(
        app,
        "companion-resize",
        label("Modifica altezza", "Change size"),
        true,
        None::<&str>,
    )
    .map_err(text)?;
    let separator = PredefinedMenuItem::separator(app).map_err(text)?;
    let screen = screen_menu_items(app, &core, en).map_err(text)?;
    let separator2 = PredefinedMenuItem::separator(app).map_err(text)?;
    let hide = MenuItem::with_id(
        app,
        "companion-hide",
        label("Nascondi il companion", "Hide the companion"),
        true,
        None::<&str>,
    )
    .map_err(text)?;
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> =
        vec![&open, &walk, &resize, &separator];
    for item in &screen {
        items.push(item);
    }
    if !screen.is_empty() {
        items.push(&separator2);
    }
    items.push(&hide);
    let menu = Menu::with_items(app, &items).map_err(text)?;
    window.popup_menu(&menu).map_err(text)
}

/// Le voci del companion per il menu del personaggio e quello dell'area di
/// notifica: la vista dello schermo e il "non disturbare".
pub fn screen_menu_items(
    app: &AppHandle,
    core: &Core,
    en: bool,
) -> tauri::Result<Vec<MenuItem<tauri::Wry>>> {
    let mut items = look_menu_items(app, core, en)?;
    let label = |it: &'static str, en_text: &'static str| if en { en_text } else { it };
    // Nella modalità fantasma il personaggio non prende i clic: si spegne da qui.
    items.push(MenuItem::with_id(
        app,
        "companion-ghost",
        if is_ghost(app) {
            label("Esci dalla modalità fantasma", "Leave ghost mode")
        } else {
            label(
                "Modalità fantasma (trasparente ai clic)",
                "Ghost mode (click-through)",
            )
        },
        true,
        None::<&str>,
    )?);
    let item = |id: &str, it: &'static str, en_text: &'static str| {
        MenuItem::with_id(app, id, label(it, en_text), true, None::<&str>)
    };
    let quiet = core
        .companion_settings()
        .quiet_until
        .is_some_and(|until| until > jiff_now());
    if quiet {
        items.push(item(
            "companion-quiet-off",
            "Smetti di non disturbare",
            "Stop do not disturb",
        )?);
    } else {
        items.push(item(
            "companion-quiet-30",
            "Non disturbare per 30 minuti",
            "Do not disturb for 30 minutes",
        )?);
        items.push(item(
            "companion-quiet-60",
            "Non disturbare per un'ora",
            "Do not disturb for an hour",
        )?);
        items.push(item(
            "companion-quiet-120",
            "Non disturbare per 2 ore",
            "Do not disturb for 2 hours",
        )?);
    }
    Ok(items)
}

/// L'ora attuale in secondi Unix.
fn jiff_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Le voci della vista dello schermo: guardare, non guardare, riprendere.
fn look_menu_items(
    app: &AppHandle,
    core: &Core,
    en: bool,
) -> tauri::Result<Vec<MenuItem<tauri::Wry>>> {
    if !core.companion_settings().screen.enabled {
        return Ok(Vec::new());
    }
    let label = |it: &'static str, en_text: &'static str| if en { en_text } else { it };
    if core.screen_paused_until().is_some() {
        return Ok(vec![MenuItem::with_id(
            app,
            "companion-resume",
            label("Riprendi a guardare lo schermo", "Look at the screen again"),
            true,
            None::<&str>,
        )?]);
    }
    let item = |id: &str, it: &'static str, en_text: &'static str| {
        MenuItem::with_id(app, id, label(it, en_text), true, None::<&str>)
    };
    Ok(vec![
        item("companion-look", "Guarda lo schermo", "Look at the screen")?,
        item(
            "companion-pause-15",
            "Non guardare per 15 minuti",
            "Don't look for 15 minutes",
        )?,
        item(
            "companion-pause-60",
            "Non guardare per un'ora",
            "Don't look for an hour",
        )?,
        item(
            "companion-pause-forever",
            "Non guardare finché non lo dico",
            "Don't look until I say so",
        )?,
    ])
}

/// Esegue una voce della vista scelta da un menu; `false` se non è sua.
pub fn screen_menu_action(app: &AppHandle, id: &str) -> bool {
    match id {
        "companion-look" => {
            let _ = app.emit_to(COMPANION_WINDOW, "companion-look", ());
        }
        "companion-pause-15" => pause_screen(app, Some(15)),
        "companion-pause-60" => pause_screen(app, Some(60)),
        "companion-pause-forever" => pause_screen(app, None),
        "companion-resume" => resume_screen(app),
        "companion-quiet-30" => set_quiet(app, Some(30)),
        "companion-quiet-60" => set_quiet(app, Some(60)),
        "companion-quiet-120" => set_quiet(app, Some(120)),
        "companion-quiet-off" => set_quiet(app, None),
        "companion-ghost" => toggle_ghost(app),
        _ => return false,
    }
    true
}

// ── Comandi per la finestra del companion ───────────────────────────────

/// Le zone cliccabili del personaggio (e del fumetto).
#[tauri::command]
pub fn companion_hit_areas(state: WindowState<'_>, areas: Vec<HitArea>) {
    if let Ok(mut current) = state.areas.lock() {
        *current = areas.into_iter().take(16).collect();
    }
}

/// Lo schermo su cui sta il companion: l'area di lavoro (senza la barra delle
/// applicazioni) e la finestra, in pixel fisici.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ground {
    work_x: i32,
    work_y: i32,
    work_width: u32,
    work_height: u32,
    window_x: i32,
    window_y: i32,
    window_width: u32,
    window_height: u32,
    scale_factor: f64,
}

#[tauri::command]
pub fn companion_ground(window: WebviewWindow) -> CmdResult<Ground> {
    let monitor = window
        .current_monitor()
        .map_err(text)?
        .ok_or_else(|| "nessuno schermo".to_string())?;
    let area = monitor.work_area();
    let position = window.outer_position().map_err(text)?;
    let size: PhysicalSize<u32> = window.outer_size().map_err(text)?;
    Ok(Ground {
        work_x: area.position.x,
        work_y: area.position.y,
        work_width: area.size.width,
        work_height: area.size.height,
        window_x: position.x,
        window_y: position.y,
        window_width: size.width,
        window_height: size.height,
        scale_factor: monitor.scale_factor(),
    })
}

/// Da quanti secondi l'utente non tocca mouse e tastiera.
#[tauri::command(async)]
pub fn companion_idle_seconds() -> u64 {
    idle_seconds()
}

fn idle_seconds() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `info` è una struttura valida con la sua dimensione.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return 0;
        }
        // SAFETY: nessun argomento.
        let now = unsafe { GetTickCount() };
        u64::from(now.wrapping_sub(info.dwTime)) / 1000
    }
    #[cfg(target_os = "linux")]
    {
        // Chiede al desktop (GNOME, KDE, XFCE, Wayland/systemd-logind) via D-Bus
        // con timeout breve (2 s), con ripiego su `xprintidle` (X11).
        fn parse_uint(out: &str) -> Option<u64> {
            out.split(|c: char| !c.is_ascii_digit())
                .rfind(|s| !s.is_empty())?
                .parse()
                .ok()
        }
        fn run_stdout(bin: &str, args: &[&str]) -> Option<String> {
            let output = std::process::Command::new(bin)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
        }
        fn run(bin: &str, args: &[&str]) -> Option<u64> {
            run_stdout(bin, args).and_then(|s| parse_uint(&s))
        }
        if let Some(ms) = run(
            "gdbus",
            &[
                "call",
                "--session",
                "--timeout",
                "2",
                "--dest",
                "org.gnome.Mutter.IdleMonitor",
                "--object-path",
                "/org/gnome/Mutter/IdleMonitor/Core",
                "--method",
                "org.gnome.Mutter.IdleMonitor.GetIdletime",
            ],
        ) {
            return ms / 1000;
        }
        if let Some(secs) = run(
            "gdbus",
            &[
                "call",
                "--session",
                "--timeout",
                "2",
                "--dest",
                "org.freedesktop.ScreenSaver",
                "--object-path",
                "/org/freedesktop/ScreenSaver",
                "--method",
                "org.freedesktop.ScreenSaver.GetSessionIdleTime",
            ],
        ) {
            return secs;
        }
        if let Some(ms) = run("xprintidle", &[]) {
            return ms / 1000;
        }
        // Fallback Wayland (KDE Plasma, Sway, Hyprland) tramite `systemd-logind`.
        if let Some(hint) = run_stdout(
            "gdbus",
            &[
                "call",
                "--system",
                "--timeout",
                "2",
                "--dest",
                "org.freedesktop.login1",
                "--object-path",
                "/org/freedesktop/login1/session/auto",
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.freedesktop.login1.Session",
                "IdleHint",
            ],
        ) && hint.contains("true")
            && let Some(since_us) = run(
                "gdbus",
                &[
                    "call",
                    "--system",
                    "--timeout",
                    "2",
                    "--dest",
                    "org.freedesktop.login1",
                    "--object-path",
                    "/org/freedesktop/login1/session/auto",
                    "--method",
                    "org.freedesktop.DBus.Properties.Get",
                    "org.freedesktop.login1.Session",
                    "IdleSinceHint",
                ],
            )
            && since_us > 0
        {
            let now_us = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_micros() as u64)
                .unwrap_or(0);
            return now_us.saturating_sub(since_us) / 1_000_000;
        }
        0
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        0
    }
}

#[tauri::command]
pub fn open_main_window(app: AppHandle) {
    crate::show_main(&app);
}

#[tauri::command]
pub fn set_companion_shown(app: AppHandle, shown: bool) {
    set_shown(&app, shown);
}

#[tauri::command]
pub fn companion_shown(app: AppHandle) -> bool {
    is_open(&app)
}

// ── Comandi per l'app: impostazioni e personaggi ────────────────────────

#[tauri::command(async)]
pub fn companion_settings(core: CoreState<'_>) -> CompanionSettings {
    core.companion_settings()
}

/// Salva le scelte e aggiorna la finestra: grandezza e personaggio.
#[tauri::command(async)]
pub fn set_companion_settings(
    app: AppHandle,
    core: CoreState<'_>,
    settings: CompanionSettings,
) -> CmdResult<CompanionSettings> {
    let saved = core.set_companion_settings(&settings).map_err(text)?;
    fit_window(&app, &core);
    let _ = app.emit("companion-changed", saved.clone());
    if saved.enabled != is_open(&app) {
        set_shown(&app, saved.enabled);
    }
    sync_shortcut(&app);
    Ok(saved)
}

/// «Modifica altezza», mentre muovi i cursori: la finestra prende la
/// grandezza provata senza salvarla; `None` torna a quella salvata.
#[tauri::command(async)]
pub fn companion_try_size(app: AppHandle, core: CoreState<'_>, size: Option<CharacterSize>) {
    let size = size
        .filter(|s| {
            app_core::CHARACTER_SIZE_RANGE.contains(&s.width)
                && app_core::CHARACTER_SIZE_RANGE.contains(&s.height)
        })
        .unwrap_or_else(|| core.active_character_size());
    fit_window_to(&app, &core, size);
}

/// Salva altezza e larghezza del personaggio in uso; `None` le rimette normali.
#[tauri::command(async)]
pub fn set_companion_size(
    app: AppHandle,
    core: CoreState<'_>,
    size: Option<CharacterSize>,
) -> CmdResult<CompanionSettings> {
    let saved = core
        .set_character_size(&core.active_companion(), size)
        .map_err(text)?;
    fit_window(&app, &core);
    let _ = app.emit("companion-changed", saved.clone());
    Ok(saved)
}

#[tauri::command(async)]
pub fn list_companions(core: CoreState<'_>) -> Vec<CompanionInfo> {
    core.list_companions()
}

#[tauri::command(async)]
pub async fn import_companion(
    core: CoreState<'_>,
    path: String,
    replace: bool,
) -> CmdResult<ImportOutcome> {
    blocking(&core, move |c| {
        c.import_companion(std::path::Path::new(&path), replace)
    })
    .await
}

#[tauri::command(async)]
pub async fn export_companion(
    core: CoreState<'_>,
    id: String,
    path: String,
    with_memory: bool,
) -> CmdResult<()> {
    blocking(&core, move |c| {
        c.export_companion(&id, std::path::Path::new(&path), with_memory)
    })
    .await
}

#[tauri::command(async)]
pub async fn duplicate_companion(
    core: CoreState<'_>,
    id: String,
    suffix: String,
) -> CmdResult<String> {
    blocking(&core, move |c| c.duplicate_companion(&id, &suffix)).await
}

#[tauri::command(async)]
pub fn review_companion(core: CoreState<'_>, id: String) -> CmdResult<()> {
    core.review_companion(&id).map_err(text)
}

/// Dopo ogni modifica la finestra ricarica il personaggio.
fn changed(app: &AppHandle, core: &Core) {
    // Un personaggio sostituito può essere passato dalle immagini al VRM.
    fit_window(app, core);
    let _ = app.emit("companion-changed", core.companion_settings());
}

#[tauri::command(async)]
pub fn save_companion_text(
    app: AppHandle,
    core: CoreState<'_>,
    id: String,
    text: CompanionText,
) -> CmdResult<()> {
    core.save_companion_text(&id, &text).map_err(crate::text)?;
    changed(&app, &core);
    Ok(())
}

#[tauri::command(async)]
pub async fn set_companion_image(
    app: AppHandle,
    core: CoreState<'_>,
    id: String,
    slot: ImageSlot,
    path: Option<String>,
) -> CmdResult<()> {
    blocking(&core, move |c| {
        c.set_companion_image(&id, &slot, path.as_deref().map(std::path::Path::new))
            .map(|_| ())
    })
    .await?;
    changed(&app, &core);
    Ok(())
}

#[tauri::command(async)]
pub async fn delete_companion(app: AppHandle, core: CoreState<'_>, id: String) -> CmdResult<()> {
    blocking(&core, move |c| c.delete_companion(&id)).await?;
    changed(&app, &core);
    Ok(())
}

#[tauri::command(async)]
pub async fn companion_avatar(core: CoreState<'_>, id: String) -> CmdResult<AvatarData> {
    blocking(&core, move |c| c.companion_avatar(&id)).await
}

/// Il modello VRM come dati binari (diventa un `ArrayBuffer` nella finestra,
/// senza passare dal JSON).
#[tauri::command(async)]
pub async fn companion_vrm(core: CoreState<'_>, id: String) -> CmdResult<tauri::ipc::Response> {
    blocking(&core, move |c| c.companion_vrm_bytes(&id))
        .await
        .map(tauri::ipc::Response::new)
}

#[tauri::command(async)]
pub async fn companion_vrm_info(core: CoreState<'_>, id: String) -> CmdResult<VrmInfo> {
    blocking(&core, move |c| c.companion_vrm_info(&id)).await
}

#[tauri::command(async)]
pub async fn set_companion_vrm(
    app: AppHandle,
    core: CoreState<'_>,
    id: String,
    path: String,
) -> CmdResult<()> {
    blocking(&core, move |c| {
        c.set_companion_vrm(&id, std::path::Path::new(&path))
            .map(|_| ())
    })
    .await?;
    changed(&app, &core);
    Ok(())
}

#[tauri::command(async)]
pub fn set_companion_vrm_emotion(
    app: AppHandle,
    core: CoreState<'_>,
    id: String,
    emotion: String,
    expression: Option<String>,
) -> CmdResult<()> {
    core.set_companion_vrm_emotion(&id, &emotion, expression.as_deref())
        .map_err(text)?;
    changed(&app, &core);
    Ok(())
}

/// Dove sta il mouse rispetto alla finestra del companion, in pixel CSS:
/// il personaggio VRM lo segue con lo sguardo.
#[tauri::command]
pub fn companion_cursor(window: WebviewWindow) -> CmdResult<(f64, f64)> {
    let cursor = window.cursor_position().map_err(text)?;
    let origin = window.inner_position().map_err(text)?;
    let scale = window.scale_factor().map_err(text)?;
    Ok((
        (cursor.x - origin.x as f64) / scale,
        (cursor.y - origin.y as f64) / scale,
    ))
}

#[tauri::command(async)]
pub async fn companion_preview(core: CoreState<'_>, id: String) -> CmdResult<String> {
    blocking(&core, move |c| c.companion_preview(&id)).await
}

/// Il personaggio da mostrare: quello scelto, o Pino.
#[tauri::command(async)]
pub fn active_companion(core: CoreState<'_>) -> String {
    core.active_companion()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scorciatoie_nel_formato_del_plugin() {
        assert_eq!(to_global("F10").as_deref(), Some("F10"));
        assert_eq!(
            to_global("Ctrl+Meta+Space").as_deref(),
            Some("Ctrl+Super+Space")
        );
        assert_eq!(to_global(""), None);
        for ok in ["F9", "Ctrl+Alt+Space", "Shift+A", "Ctrl+1"] {
            let shortcut: tauri_plugin_global_shortcut::Shortcut =
                to_global(ok).unwrap().parse().unwrap();
            let _ = shortcut;
        }
    }

    #[test]
    fn la_finestra_cresce_con_il_personaggio() {
        let normal = CharacterSize::default();
        assert_eq!(window_size(1.0, false, normal), (320.0, 370.0));
        assert_eq!(window_size(2.0, false, normal), (400.0, 550.0));
        assert_eq!(window_size(0.5, false, normal), (320.0, 280.0));
        assert_eq!(window_size(1.0, true, normal), (320.0, 478.0));
        // Altezza e larghezza del singolo personaggio.
        let tall = CharacterSize {
            width: 2.0,
            height: 1.5,
        };
        assert_eq!(window_size(1.0, false, tall), (400.0, 460.0));
        assert_eq!(window_size(2.0, false, tall), (760.0, 730.0));
    }
}
