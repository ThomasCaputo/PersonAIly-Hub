//! La vista dello schermo del companion (ADR 0033, fase 3).
//!
//! Il nucleo cattura lo schermo dove sta il companion, oppure la finestra in
//! primo piano, e lo riduce a circa 1280 pixel di lato: un modello con visione
//! non ne ricava di più e spende meno. La cattura resta in memoria, non va mai
//! su disco.
//!
//! Prima di catturare si guardano le finestre visibili nella zona: se una è di
//! un programma escluso, o ha nel titolo una parola esclusa (il nome della
//! banca, per esempio), la cattura non si fa. La finestra del companion è
//! esclusa dalle catture da Windows stesso (`WDA_EXCLUDEFROMCAPTURE`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Lato più lungo della cattura, in pixel.
pub const MAX_SIDE: u32 = 1280;

/// Una zona dello schermo scelta dall'utente, in pixel fisici sul desktop
/// (con più schermi le coordinate possono essere negative).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ScreenArea {
    /// Una zona sensata: almeno qualche pixel, al massimo quanto un desktop enorme.
    pub fn check(&self) -> Result<()> {
        const MAX: u32 = 32_768;
        if self.width < 4 || self.height < 4 || self.width > MAX || self.height > MAX {
            return Err(Error::msg("La zona scelta non è valida."));
        }
        Ok(())
    }
}

/// Programmi e parole nel titolo in cui il companion non guarda mai.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Exclusions {
    /// Nomi dei processi, con o senza `.exe` (`keepass`, `KeePassXC.exe`).
    pub apps: Vec<String>,
    /// Parole nel titolo della finestra, senza distinguere maiuscole.
    pub titles: Vec<String>,
}

/// Una finestra visibile nella zona da catturare.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleWindow {
    /// Il nome del file del processo (`chrome.exe`).
    pub process: String,
    pub title: String,
}

impl Exclusions {
    /// Il messaggio per non catturare, se una finestra è esclusa: dice la
    /// voce dell'elenco, mai il titolo (potrebbe contenere dati).
    pub fn blocked_by(&self, windows: &[VisibleWindow]) -> Option<String> {
        let app = |name: &str| {
            let name = name.trim().to_lowercase();
            name.strip_suffix(".exe")
                .map(str::to_string)
                .unwrap_or(name)
        };
        let apps: Vec<String> = self
            .apps
            .iter()
            .map(|a| app(a))
            .filter(|a| !a.is_empty())
            .collect();
        let titles: Vec<String> = self
            .titles
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        for window in windows {
            let process = app(&window.process);
            if let Some(found) = apps.iter().find(|a| **a == process) {
                return Some(format!(
                    "Cattura non fatta: sullo schermo c'è un programma escluso ({found})."
                ));
            }
            let title = window.title.to_lowercase();
            if let Some(found) = titles.iter().find(|t| title.contains(t.as_str())) {
                return Some(format!(
                    "Cattura non fatta: una finestra sullo schermo ha nel titolo una parola esclusa ({found})."
                ));
            }
        }
        None
    }

    /// Toglie righe vuote e doppioni, e limita quante ce ne sono.
    pub fn normalized(&self) -> Result<Self> {
        fn clean(list: &[String]) -> Result<Vec<String>> {
            let mut out: Vec<String> = Vec::new();
            for item in list {
                let item = item.trim();
                if item.is_empty() || out.iter().any(|o| o.eq_ignore_ascii_case(item)) {
                    continue;
                }
                if item.chars().count() > 100 {
                    return Err(Error::msg("Una voce delle esclusioni è troppo lunga."));
                }
                out.push(item.to_string());
            }
            if out.len() > 200 {
                return Err(Error::msg("Al massimo 200 voci per elenco di esclusioni."));
            }
            Ok(out)
        }
        Ok(Self {
            apps: clean(&self.apps)?,
            titles: clean(&self.titles)?,
        })
    }
}

/// Una cattura dello schermo, già ridotta.
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    /// PNG in base64.
    pub png_base64: String,
    pub width: u32,
    pub height: u32,
}

/// Una cattura in attesa di entrare nella conversazione: lo strumento la
/// prende durante il giro, il messaggio con l'immagine arriva dopo i risultati.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub conversation_id: i64,
    /// Il testo del messaggio (`[Schermata delle 14:32]`).
    pub label: String,
    pub png_base64: String,
}

/// Una cattura ancora nel contesto, legata al suo messaggio.
#[derive(Debug, Clone)]
pub(crate) struct Kept {
    pub message_id: i64,
    pub png_base64: String,
}

/// Le catture in memoria: le ultime restano nel contesto, le altre si
/// perdono (e nel messaggio resta solo il testo). Al riavvio non c'è più
/// nessuna immagine.
#[derive(Debug, Default)]
pub(crate) struct Memory {
    pub pending: Vec<Pending>,
    pub kept: std::collections::VecDeque<Kept>,
}

impl Memory {
    /// Ricorda una cattura appena salvata come messaggio; ne tiene `keep`.
    pub fn keep(&mut self, kept: Kept, keep: usize) {
        self.kept.push_back(kept);
        while self.kept.len() > keep.max(1) {
            self.kept.pop_front();
        }
    }

    /// Le catture prese durante un giro per questa conversazione.
    pub fn take_pending(&mut self, conversation_id: i64) -> Vec<Pending> {
        let (mine, others) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|p| p.conversation_id == conversation_id);
        self.pending = others;
        mine
    }
}

/// La grandezza della cattura ridotta: il lato più lungo al massimo `MAX_SIDE`.
pub fn scaled_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= MAX_SIDE || longest == 0 {
        return (width.max(1), height.max(1));
    }
    let ratio = f64::from(MAX_SIDE) / f64::from(longest);
    (
        ((f64::from(width) * ratio).round() as u32).max(1),
        ((f64::from(height) * ratio).round() as u32).max(1),
    )
}

/// Codifica in PNG un'immagine BGRA (righe dall'alto in basso), senza alfa.
fn encode_png(bgra: &[u8], width: u32, height: u32) -> Result<String> {
    use base64::Engine as _;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for pixel in bgra.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| Error::msg(format!("Cattura non codificata: {e}")))?;
        writer
            .write_image_data(&rgb)
            .map_err(|e| Error::msg(format!("Cattura non codificata: {e}")))?;
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(out))
}

/// Cattura tutto lo schermo che contiene `point` (in pixel fisici; `None` =
/// lo schermo principale), oppure la zona scelta dall'utente, se nessuna
/// finestra visibile lì dentro è esclusa.
pub fn capture(
    point: Option<(i32, i32)>,
    area: Option<ScreenArea>,
    exclusions: &Exclusions,
) -> Result<Capture> {
    if let Some(area) = &area {
        area.check()?;
    }
    #[cfg(windows)]
    {
        win::capture(point, area, exclusions)
    }
    #[cfg(not(windows))]
    {
        let _ = (point, area, exclusions);
        Err(Error::msg(
            "Su questo sistema il companion non sa ancora guardare lo schermo.",
        ))
    }
}

/// La grandezza di un colpo d'occhio: tanto piccola da non leggere niente,
/// abbastanza per accorgersi che lo schermo è cambiato.
pub const GLIMPSE_SIZE: (u32, u32) = (48, 27);

/// Un colpo d'occhio allo schermo che contiene `point`: una miniatura in
/// grigi di [`GLIMPSE_SIZE`], che resta in memoria e non va a nessun modello.
/// Serve solo a capire se sullo schermo è cambiato qualcosa. Vale come una
/// cattura: con una finestra esclusa visibile non si guarda.
pub fn glimpse(point: Option<(i32, i32)>, exclusions: &Exclusions) -> Result<Vec<u8>> {
    #[cfg(windows)]
    {
        win::glimpse(point, exclusions)
    }
    #[cfg(not(windows))]
    {
        let _ = (point, exclusions);
        Err(Error::msg(
            "Su questo sistema il companion non sa ancora guardare lo schermo.",
        ))
    }
}

/// Quanto sono diversi due colpi d'occhio, da 0 (uguali) a 255: la media
/// della differenza dei grigi. Grandezze diverse = schermo cambiato del tutto.
pub fn glimpse_difference(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 255.0;
    }
    let total: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    total as f64 / a.len() as f64
}

/// BGRA → grigi (luminanza).
fn to_gray(bgra: &[u8]) -> Vec<u8> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            ((u32::from(p[2]) * 299 + u32::from(p[1]) * 587 + u32::from(p[0]) * 114) / 1000) as u8
        })
        .collect()
}

/// Windows dice che l'utente non va disturbato: un programma a schermo intero
/// (gioco, video), una presentazione o una videochiamata che lo chiede
/// (ADR 0033, fase 4).
pub fn do_not_disturb() -> bool {
    #[cfg(windows)]
    {
        win::do_not_disturb()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Il nome del programma in primo piano (per esempio `Code.exe`), senza il
/// titolo della finestra.
pub fn foreground_process() -> Option<String> {
    #[cfg(windows)]
    {
        win::foreground_process()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, HALFTONE, MONITOR_DEFAULTTOPRIMARY,
        MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode,
        StretchBlt,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible,
    };

    fn intersects(a: &RECT, b: &RECT) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    /// Il rettangolo della finestra senza l'ombra (quello che si vede).
    fn frame(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `rect` è un RECT valido della grandezza indicata.
        let dwm = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rect as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
        };
        // SAFETY: come sopra.
        if dwm != 0 && unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
    }

    fn process_name(hwnd: HWND) -> String {
        let mut pid = 0u32;
        // SAFETY: `pid` è un u32 valido.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 {
            return String::new();
        }
        // SAFETY: si apre il processo solo per leggerne il nome, e si chiude.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return String::new();
            }
            let mut buffer = [0u16; 1024];
            let mut size = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                buffer.as_mut_ptr(),
                &mut size,
            );
            CloseHandle(process);
            if ok == 0 {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buffer[..size as usize]);
            path.rsplit(['\\', '/']).next().unwrap_or("").to_string()
        }
    }

    fn title(hwnd: HWND) -> String {
        let mut buffer = [0u16; 512];
        // SAFETY: il buffer ha la grandezza indicata.
        let len = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf16_lossy(&buffer[..len.max(0) as usize])
    }

    struct Search {
        area: RECT,
        found: Vec<VisibleWindow>,
    }

    unsafe extern "system" fn each_window(hwnd: HWND, param: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `param` è il puntatore a `Search` passato da `visible_windows`.
        let search = unsafe { &mut *(param as *mut Search) };
        // SAFETY: chiamate di sola lettura su una finestra appena elencata.
        let shown = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
        if !shown {
            return 1;
        }
        // Le finestre "nascoste" dal sistema (app UWP sospese, altri desktop).
        let mut cloaked = 0u32;
        // SAFETY: `cloaked` è un u32 della grandezza indicata.
        let got = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                4,
            )
        };
        if got == 0 && cloaked != 0 {
            return 1;
        }
        if let Some(rect) = frame(hwnd)
            && intersects(&rect, &search.area)
        {
            search.found.push(VisibleWindow {
                process: process_name(hwnd),
                title: title(hwnd),
            });
        }
        1
    }

    /// Le finestre visibili (non ridotte a icona) che toccano `area`.
    fn visible_windows(area: RECT) -> Vec<VisibleWindow> {
        let mut search = Search {
            area,
            found: Vec::new(),
        };
        // SAFETY: `search` vive per tutta la durata di EnumWindows.
        unsafe { EnumWindows(Some(each_window), &mut search as *mut Search as LPARAM) };
        search.found
    }

    fn monitor_rect(point: Option<(i32, i32)>) -> Result<RECT> {
        let (x, y) = point.unwrap_or((0, 0));
        // SAFETY: chiamate di sola lettura; `info` ha cbSize impostato.
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return Err(Error::msg("Schermo non trovato."));
            }
            Ok(info.rcMonitor)
        }
    }

    /// Copia `area` dallo schermo, già ridotta, come BGRA dall'alto in basso.
    fn grab(area: RECT) -> Result<(Vec<u8>, u32, u32)> {
        let (src_w, src_h) = (area.right - area.left, area.bottom - area.top);
        if src_w <= 0 || src_h <= 0 {
            return Err(Error::msg("Niente da catturare."));
        }
        let (width, height) = scaled_size(src_w as u32, src_h as u32);
        grab_to(area, width, height)
    }

    /// Il colpo d'occhio: tutto lo schermo in una miniatura grigia.
    pub fn glimpse(point: Option<(i32, i32)>, exclusions: &Exclusions) -> Result<Vec<u8>> {
        let area = monitor_rect(point)?;
        if let Some(reason) = exclusions.blocked_by(&visible_windows(area)) {
            return Err(Error::msg(reason));
        }
        let (pixels, _, _) = grab_to(area, GLIMPSE_SIZE.0, GLIMPSE_SIZE.1)?;
        Ok(to_gray(&pixels))
    }

    /// Copia `area` dallo schermo ridotta a `width` × `height`.
    fn grab_to(area: RECT, width: u32, height: u32) -> Result<(Vec<u8>, u32, u32)> {
        let (src_w, src_h) = (area.right - area.left, area.bottom - area.top);
        if src_w <= 0 || src_h <= 0 || width == 0 || height == 0 {
            return Err(Error::msg("Niente da catturare."));
        }
        // SAFETY: ogni oggetto GDI creato qui si libera prima di uscire; i
        // pixel si copiano dalla DIB prima di cancellarla.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return Err(Error::msg("Lo schermo non si può leggere."));
            }
            let memory = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negativa: righe dall'alto in basso.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                memory,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let result = if bitmap.is_null() || bits.is_null() {
                Err(Error::msg("Memoria per la cattura non disponibile."))
            } else {
                let old = SelectObject(memory, bitmap);
                SetStretchBltMode(memory, HALFTONE);
                let copied = StretchBlt(
                    memory,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    screen,
                    area.left,
                    area.top,
                    src_w,
                    src_h,
                    SRCCOPY,
                );
                let pixels = if copied == 0 {
                    Err(Error::msg("Lo schermo non si può leggere."))
                } else {
                    let len = (width * height * 4) as usize;
                    Ok(std::slice::from_raw_parts(bits as *const u8, len).to_vec())
                };
                SelectObject(memory, old);
                pixels
            };
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
            result.map(|pixels| (pixels, width, height))
        }
    }

    pub fn do_not_disturb() -> bool {
        use windows_sys::Win32::UI::Shell::{
            QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_PRESENTATION_MODE,
            QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
        };
        let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
        // SAFETY: `state` è un intero valido in cui scrivere.
        if unsafe { SHQueryUserNotificationState(&mut state) } != 0 {
            return false;
        }
        matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
    }

    pub fn foreground_process() -> Option<String> {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        // SAFETY: nessun parametro; può restituire una finestra nulla.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        let name = process_name(hwnd);
        (!name.is_empty()).then_some(name)
    }

    pub fn capture(
        point: Option<(i32, i32)>,
        chosen: Option<ScreenArea>,
        exclusions: &Exclusions,
    ) -> Result<Capture> {
        let area = match chosen {
            Some(a) => RECT {
                left: a.x,
                top: a.y,
                right: a.x + a.width as i32,
                bottom: a.y + a.height as i32,
            },
            None => monitor_rect(point)?,
        };
        if let Some(reason) = exclusions.blocked_by(&visible_windows(area)) {
            return Err(Error::msg(reason));
        }
        let (pixels, width, height) = grab(area)?;
        Ok(Capture {
            png_base64: encode_png(&pixels, width, height)?,
            width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(process: &str, title: &str) -> VisibleWindow {
        VisibleWindow {
            process: process.into(),
            title: title.into(),
        }
    }

    #[test]
    fn i_colpi_d_occhio_si_confrontano() {
        let a = vec![10u8; 48 * 27];
        let mut b = a.clone();
        assert_eq!(glimpse_difference(&a, &b), 0.0);
        // Metà schermo molto diversa.
        for v in b.iter_mut().take(48 * 27 / 2) {
            *v = 210;
        }
        assert!((glimpse_difference(&a, &b) - 100.0).abs() < 0.01);
        assert_eq!(glimpse_difference(&a, &[]), 255.0);
        // Bianco, nero, rosso puro (luminanza).
        assert_eq!(
            to_gray(&[255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 255, 0]),
            vec![255, 0, 76]
        );
    }

    #[test]
    fn le_esclusioni_riconoscono_programmi_e_titoli() {
        let ex = Exclusions {
            apps: vec!["KeePassXC".into(), " ".into()],
            titles: vec!["Banca".into()],
        };
        assert!(ex.blocked_by(&[window("chrome.exe", "Notizie")]).is_none());
        assert!(ex.blocked_by(&[window("KEEPASSXC.EXE", "")]).is_some());
        assert!(
            ex.blocked_by(&[window("chrome.exe", "La mia banca - Chrome")])
                .is_some()
        );
        // Una riga vuota non esclude tutto.
        assert!(ex.blocked_by(&[window("", "")]).is_none());
    }

    #[test]
    fn le_esclusioni_si_puliscono() {
        let ex = Exclusions {
            apps: vec!["a".into(), "A".into(), "".into()],
            titles: vec![],
        }
        .normalized()
        .unwrap();
        assert_eq!(ex.apps, vec!["a".to_string()]);
    }

    #[test]
    fn la_cattura_si_riduce_al_lato_massimo() {
        assert_eq!(scaled_size(2560, 1440), (1280, 720));
        assert_eq!(scaled_size(1440, 2560), (720, 1280));
        assert_eq!(scaled_size(800, 600), (800, 600));
    }

    /// Cattura davvero lo schermo principale: `cargo test -- --ignored cattura_vera`.
    #[test]
    #[ignore]
    fn cattura_vera() {
        let start = std::time::Instant::now();
        let capture = capture(None, None, &Exclusions::default()).unwrap();
        println!(
            "{}×{}, {} KB in base64, {} ms",
            capture.width,
            capture.height,
            capture.png_base64.len() / 1024,
            start.elapsed().as_millis()
        );
        assert!(capture.width <= MAX_SIDE && capture.height <= MAX_SIDE);
        let blocked = Exclusions {
            apps: vec!["explorer".into()],
            titles: Vec::new(),
        };
        // La barra delle applicazioni è di explorer.exe: la cattura non si fa.
        assert!(super::capture(None, None, &blocked).is_err());
    }

    #[test]
    fn una_zona_troppo_piccola_si_rifiuta() {
        let area = |width, height| ScreenArea {
            x: -100,
            y: 0,
            width,
            height,
        };
        assert!(area(2, 300).check().is_err());
        assert!(area(300, 200).check().is_ok());
        assert!(area(40_000, 200).check().is_err());
    }

    #[test]
    fn il_png_si_codifica() {
        let data = encode_png(&[0, 0, 255, 255, 0, 255, 0, 255], 2, 1).unwrap();
        assert!(!data.is_empty());
    }
}
