//! La finestra del companion sul desktop (ADR 0033): trasparente, senza
//! bordi, sempre in primo piano, fuori dalla barra delle applicazioni e dalle
//! catture dello schermo. I clic passano alle finestre sotto, tranne sul
//! personaggio: un controllo a intervalli confronta il mouse con le zone che
//! l'interfaccia dichiara cliccabili e accende o spegne il passaggio dei clic.
//! Qui c'è solo la finestra: personaggi e impostazioni stanno nel nucleo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::companion::{AvatarImages, CompanionInfo, CompanionText, ImageSlot, ImportOutcome};
use app_core::{CompanionPosition, CompanionSettings, Core};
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
}

/// Windows ripete il messaggio della scorciatoia finché il tasto è giù, e
/// uno di questi può arrivare appena dopo il rilascio: una "pressione" così
/// vicina al rilascio si ignora, o il microfono si riaprirebbe da solo.
const STALE_PRESS: Duration = Duration::from_millis(500);

type WindowState<'a> = State<'a, Arc<CompanionWindow>>;

/// La grandezza della finestra, in pixel logici.
fn window_size(scale: f32) -> (f64, f64) {
    let character = CHARACTER * scale as f64;
    ((character + 40.0).max(MIN_WIDTH), character + BUBBLE)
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

/// Apre la finestra del companion, se non c'è già.
pub fn open(app: &AppHandle) {
    if app.get_webview_window(COMPANION_WINDOW).is_some() {
        return;
    }
    let Some(core) = app.try_state::<Arc<Core>>().map(|c| c.inner().clone()) else {
        return;
    };
    let settings = core.companion_settings();
    let size = window_size(settings.scale);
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
        .on_menu_event(move |window, event| menu_action(window.app_handle(), event.id.as_ref()));
        match builder.build() {
            Ok(window) => {
                if let Some(position) = position {
                    let _ = window.set_position(position);
                }
                let _ = window.set_ignore_cursor_events(true);
                let _ = window.show();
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
    core: CoreState<'_>,
    message: String,
    on_event: Channel<StreamEvent>,
) -> CmdResult<Option<String>> {
    let outcome = core
        .companion_send(&message, stream_to(on_event))
        .await
        .map_err(text)?;
    Ok(outcome.notice)
}

/// Legge la risposta mentre arriva, con la voce del personaggio.
#[tauri::command(async)]
pub fn companion_speak(core: CoreState<'_>, markdown: String, done: bool) -> CmdResult<()> {
    core.companion_speak(&markdown, done).map_err(text)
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
    std::thread::spawn(move || {
        let mut ignoring = true;
        loop {
            std::thread::sleep(POLL);
            if app.get_webview_window(COMPANION_WINDOW).is_none() {
                break;
            }
            let Some(state) = app.try_state::<Arc<CompanionWindow>>() else {
                break;
            };
            let over = cursor_over_character(&window, &state);
            if over == ignoring {
                ignoring = !over;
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
        _ => {}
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
    let separator = PredefinedMenuItem::separator(app).map_err(text)?;
    let hide = MenuItem::with_id(
        app,
        "companion-hide",
        label("Nascondi il companion", "Hide the companion"),
        true,
        None::<&str>,
    )
    .map_err(text)?;
    let menu = Menu::with_items(app, &[&open, &walk, &separator, &hide]).map_err(text)?;
    window.popup_menu(&menu).map_err(text)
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
#[tauri::command]
pub fn companion_idle_seconds() -> u64 {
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
    #[cfg(not(windows))]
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
    if let Some(window) = app.get_webview_window(COMPANION_WINDOW) {
        let (width, height) = window_size(saved.scale);
        // La finestra cresce verso l'alto: i piedi restano dove sono.
        if let (Ok(position), Ok(old), Ok(scale)) = (
            window.outer_position(),
            window.outer_size(),
            window.scale_factor(),
        ) {
            let new_height = (height * scale) as i32;
            let new_width = (width * scale) as i32;
            let _ = window.set_size(tauri::LogicalSize::new(width, height));
            let _ = window.set_position(PhysicalPosition::new(
                position.x + (old.width as i32 - new_width) / 2,
                position.y + old.height as i32 - new_height,
            ));
        }
    }
    let _ = app.emit("companion-changed", saved.clone());
    if saved.enabled != is_open(&app) {
        set_shown(&app, saved.enabled);
    }
    sync_shortcut(&app);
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
pub async fn export_companion(core: CoreState<'_>, id: String, path: String) -> CmdResult<()> {
    blocking(&core, move |c| {
        c.export_companion(&id, std::path::Path::new(&path))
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
pub async fn companion_avatar(core: CoreState<'_>, id: String) -> CmdResult<AvatarImages> {
    blocking(&core, move |c| c.companion_avatar(&id)).await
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
        assert_eq!(window_size(1.0), (320.0, 370.0));
        assert_eq!(window_size(2.0), (400.0, 550.0));
        assert_eq!(window_size(0.5), (320.0, 280.0));
    }
}
