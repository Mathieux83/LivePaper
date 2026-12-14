use std::path::PathBuf;
use std::ptr;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, TRUE};
use winapi::shared::windef::{HDC, HMONITOR, HWND, LPRECT, POINT};
use winapi::um::winuser::{
    EnumDisplayMonitors, EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GWL_STYLE,
    GetClassNameW, GetForegroundWindow, GetMonitorInfoW, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, LWA_ALPHA,
    MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MONITORINFOF_PRIMARY, MonitorFromWindow, SMTO_NORMAL,
    SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, ScreenToClient,
    SendMessageTimeoutW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongW,
    SetWindowPos, ShowWindow, WS_CAPTION, WS_EX_LAYERED,
};

use crate::config::{MpvSettings, WindowBehavior};
use crate::engine::Engine;
use crate::tray::TrayUpdate;

pub const APP_WINDOW_TITLE: &str = "LivePaper";
const BEHAVIOR_POLL_INTERVAL: Duration = Duration::from_secs(1);

pub struct Target {
    pub parent: HWND,
    pub shell_view: Option<HWND>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForegroundWindowState {
    Normal,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DisplayRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl DisplayRect {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub device: String,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
    rect: DisplayRect,
}

impl DisplayInfo {
    pub fn label(&self) -> String {
        let primary = if self.primary { " · principal" } else { "" };
        format!(
            "{}{} — {} × {}",
            self.device, primary, self.width, self.height
        )
    }
}

struct DisplayEnumeration {
    displays: Vec<DisplayInfo>,
    error: Option<std::io::Error>,
}

unsafe extern "system" fn enum_display_proc(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: LPRECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: EnumDisplayMonitors synchronously passes the state owned by
    // available_displays for the duration of this callback.
    unsafe {
        let enumeration = &mut *(lparam as *mut DisplayEnumeration);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()) == 0 {
            enumeration.error = Some(std::io::Error::last_os_error());
            return FALSE;
        }
        let name_len = info
            .szDevice
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(info.szDevice.len());
        let rect = DisplayRect {
            left: info.rcMonitor.left,
            top: info.rcMonitor.top,
            right: info.rcMonitor.right,
            bottom: info.rcMonitor.bottom,
        };
        enumeration.displays.push(DisplayInfo {
            device: String::from_utf16_lossy(&info.szDevice[..name_len]),
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            rect,
        });
        TRUE
    }
}

pub fn available_displays() -> Result<Vec<DisplayInfo>, String> {
    let mut enumeration = DisplayEnumeration {
        displays: Vec::new(),
        error: None,
    };
    // SAFETY: the callback only accesses enumeration during this synchronous call.
    let success = unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(enum_display_proc),
            &mut enumeration as *mut _ as LPARAM,
        )
    };
    if let Some(error) = enumeration.error {
        return Err(format!("Impossible d'énumérer les écrans : {error}"));
    }
    if success == 0 {
        return Err(format!(
            "Impossible d'énumérer les écrans : {}",
            std::io::Error::last_os_error()
        ));
    }
    if enumeration.displays.is_empty() {
        return Err("Aucun écran détecté".to_string());
    }
    Ok(enumeration.displays)
}

pub fn validate_display(selected_display: Option<&str>) -> Result<(), String> {
    display_bounds(&available_displays()?, selected_display).map(|_| ())
}

pub fn foreground_window_state() -> Result<ForegroundWindowState, String> {
    // SAFETY: the foreground HWND and monitor are queried synchronously and
    // all output pointers reference initialized local values.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return Ok(ForegroundWindowState::Normal);
        }

        let mut process_id = 0;
        if GetWindowThreadProcessId(hwnd, &mut process_id) == 0 {
            return Err(format!(
                "Impossible d'identifier la fenêtre active : {}",
                std::io::Error::last_os_error()
            ));
        }
        if process_id == std::process::id() {
            return Ok(ForegroundWindowState::Normal);
        }

        // Le bureau, la barre des tâches et la vue du bureau couvrent tout
        // l'écran sans être des applications plein écran.
        let mut class = [0u16; 64];
        let class_len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..class_len]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return Ok(ForegroundWindowState::Normal);
        }

        let zoomed = IsZoomed(hwnd) != 0;

        let mut window_rect = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut window_rect) == 0 {
            return Err(format!(
                "Impossible de lire la fenêtre active : {}",
                std::io::Error::last_os_error()
            ));
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return Err(format!(
                "Impossible de trouver l'écran de la fenêtre active : {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut monitor_info: MONITORINFOEXW = std::mem::zeroed();
        monitor_info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&mut monitor_info as *mut MONITORINFOEXW).cast()) == 0 {
            return Err(format!(
                "Impossible de lire l'écran de la fenêtre active : {}",
                std::io::Error::last_os_error()
            ));
        }

        let window_rect = DisplayRect {
            left: window_rect.left,
            top: window_rect.top,
            right: window_rect.right,
            bottom: window_rect.bottom,
        };
        let monitor_rect = DisplayRect {
            left: monitor_info.rcMonitor.left,
            top: monitor_info.rcMonitor.top,
            right: monitor_info.rcMonitor.right,
            bottom: monitor_info.rcMonitor.bottom,
        };
        if zoomed {
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            if style & WS_CAPTION == WS_CAPTION {
                return Ok(ForegroundWindowState::Maximized);
            }
        }
        Ok(classify_foreground_window(window_rect, monitor_rect, false))
    }
}

fn classify_foreground_window(
    window: DisplayRect,
    display: DisplayRect,
    maximized: bool,
) -> ForegroundWindowState {
    if maximized {
        ForegroundWindowState::Maximized
    } else if rect_covers_display(window, display) {
        ForegroundWindowState::Fullscreen
    } else {
        ForegroundWindowState::Normal
    }
}

fn rect_covers_display(window: DisplayRect, display: DisplayRect) -> bool {
    window.left <= display.left + 1
        && window.top <= display.top + 1
        && window.right >= display.right - 1
        && window.bottom >= display.bottom - 1
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

struct OwnWindowSearch {
    pid: u32,
    found: HWND,
}

unsafe extern "system" fn find_own_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: EnumWindows passes the pointer supplied by find_main_window for
    // the duration of this synchronous callback.
    unsafe {
        let search = &mut *(lparam as *mut OwnWindowSearch);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != search.pid {
            return TRUE;
        }

        let mut title = [0u16; 256];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        if len > 0 && String::from_utf16_lossy(&title[..len as usize]) == APP_WINDOW_TITLE {
            search.found = hwnd;
            return FALSE;
        }
        TRUE
    }
}

pub fn find_main_window() -> Option<HWND> {
    // SAFETY: EnumWindows reads the search state only during this call.
    unsafe {
        let mut search = OwnWindowSearch {
            pid: std::process::id(),
            found: ptr::null_mut(),
        };
        EnumWindows(Some(find_own_window_proc), &mut search as *mut _ as LPARAM);
        (!search.found.is_null()).then_some(search.found)
    }
}

pub fn show_main_window() -> bool {
    let Some(hwnd) = find_main_window() else {
        return false;
    };
    // SAFETY: the HWND belongs to this process and was found by title.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd) != 0
    }
}

pub fn wake_main_window() -> bool {
    let Some(hwnd) = find_main_window() else {
        return false;
    };
    // SAFETY: the HWND belongs to this process and was found by title.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if style & (WS_EX_LAYERED as i32) == 0 {
            SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as i32);
        }
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
    }
    true
}

pub fn find_target() -> Option<Target> {
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), ptr::null());
        if progman.is_null() {
            return None;
        }

        let mut result = 0usize;
        SendMessageTimeoutW(progman, 0x052C, 0xD, 1, SMTO_NORMAL, 1000, &mut result);
        SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, &mut result);

        // Windows 11 24H2+ : les icônes restent dans Progman
        let view = FindWindowExW(
            progman,
            ptr::null_mut(),
            wide("SHELLDLL_DefView").as_ptr(),
            ptr::null(),
        );
        if !view.is_null() {
            return Some(Target {
                parent: progman,
                shell_view: Some(view),
            });
        }

        // Structure classique : WorkerW de premier niveau
        let mut found: Option<HWND> = None;
        EnumWindows(Some(enum_proc), &mut found as *mut _ as LPARAM);
        if let Some(worker) = found {
            return Some(Target {
                parent: worker,
                shell_view: None,
            });
        }

        // Dernier recours : WorkerW enfant de Progman
        let worker = FindWindowExW(
            progman,
            ptr::null_mut(),
            wide("WorkerW").as_ptr(),
            ptr::null(),
        );
        if !worker.is_null() {
            return Some(Target {
                parent: worker,
                shell_view: None,
            });
        }
        None
    }
}

fn display_bounds(
    displays: &[DisplayInfo],
    selected_display: Option<&str>,
) -> Result<DisplayRect, String> {
    if let Some(selected_display) = selected_display {
        return displays
            .iter()
            .find(|display| display.device.eq_ignore_ascii_case(selected_display))
            .map(|display| display.rect)
            .ok_or_else(|| {
                format!("L'écran sélectionné n'est plus disponible : {selected_display}")
            });
    }
    displays
        .iter()
        .map(|display| display.rect)
        .reduce(DisplayRect::union)
        .ok_or_else(|| "Aucun écran détecté".to_string())
}

pub fn attach_layered(target: &Target, selected_display: Option<&str>) -> Result<(), String> {
    // SAFETY: target HWNDs originate from desktop enumeration and hwnd is found
    // as a child of target.parent before Win32 style/geometry APIs are called.
    unsafe {
        for _ in 0..40 {
            let hwnd = FindWindowExW(
                target.parent,
                ptr::null_mut(),
                wide("mpv").as_ptr(),
                ptr::null(),
            );
            if !hwnd.is_null() {
                if target.shell_view.is_some() {
                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
                    SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as i32);
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                }

                let displays = available_displays()?;
                let bounds = display_bounds(&displays, selected_display)?;
                let mut top_left = POINT {
                    x: bounds.left,
                    y: bounds.top,
                };
                let mut bottom_right = POINT {
                    x: bounds.right,
                    y: bounds.bottom,
                };
                if ScreenToClient(target.parent, &mut top_left) == 0
                    || ScreenToClient(target.parent, &mut bottom_right) == 0
                {
                    return Err("Impossible de positionner le fond sur l'écran choisi".to_string());
                }
                let insert_after = target.shell_view.unwrap_or(ptr::null_mut());
                if SetWindowPos(
                    hwnd,
                    insert_after,
                    top_left.x,
                    top_left.y,
                    bottom_right.x - top_left.x,
                    bottom_right.y - top_left.y,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) == 0
                {
                    return Err("Impossible d'ajuster la fenêtre mpv à l'écran".to_string());
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Err("Fenêtre mpv introuvable dans le bureau".to_string())
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let found = &mut *(lparam as *mut Option<HWND>);

        let shell = FindWindowExW(
            hwnd,
            ptr::null_mut(),
            wide("SHELLDLL_DefView").as_ptr(),
            ptr::null(),
        );

        if !shell.is_null() {
            let worker =
                FindWindowExW(ptr::null_mut(), hwnd, wide("WorkerW").as_ptr(), ptr::null());
            if !worker.is_null() {
                *found = Some(worker);
                return FALSE;
            }
        }
        TRUE
    }
}

#[derive(Clone, Debug)]
pub struct BackgroundSpec {
    pub media: PathBuf,
    pub mpv: PathBuf,
    pub display: Option<String>,
    pub settings: MpvSettings,
}

#[derive(Clone, Debug)]
pub struct BehaviorConfig {
    pub fullscreen: WindowBehavior,
    pub maximized: WindowBehavior,
    pub background: Option<BackgroundSpec>,
    pub rotation: Option<Duration>,
    pub library: Vec<PathBuf>,
}

impl Default for BehaviorConfig {
    fn default() -> Self {
        Self {
            fullscreen: WindowBehavior::Continue,
            maximized: WindowBehavior::Continue,
            background: None,
            rotation: None,
            library: Vec::new(),
        }
    }
}

fn next_media(library: &[PathBuf], current: &std::path::Path) -> Option<PathBuf> {
    if library.len() < 2 {
        return None;
    }
    let index = library
        .iter()
        .position(|path| path == current)
        .unwrap_or(library.len() - 1);
    Some(library[(index + 1) % library.len()].clone())
}

fn rotation_media_changed(
    last: Option<&std::path::Path>,
    current: Option<&std::path::Path>,
) -> bool {
    last != current
}

fn behavior_message(state: ForegroundWindowState, behavior: WindowBehavior) -> Option<String> {
    match behavior {
        WindowBehavior::Stop => Some(
            match state {
                ForegroundWindowState::Fullscreen => "Lecture arrêtée pendant le plein écran",
                ForegroundWindowState::Maximized => "Lecture arrêtée pendant la maximisation",
                ForegroundWindowState::Normal => "Lecture arrêtée selon le comportement configuré",
            }
            .to_string(),
        ),
        WindowBehavior::Pause => {
            Some("Pause automatique selon le comportement configuré".to_string())
        }
        WindowBehavior::Continue => None,
    }
}

pub fn spawn_behavior_worker(
    engine: Arc<Mutex<Engine>>,
    state: Arc<Mutex<BehaviorConfig>>,
    updates: Sender<TrayUpdate>,
    wake_ui: impl Fn() + Send + Sync + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("livepaper-window-behavior".to_string())
        .spawn(move || {
            let mut stopped_by_behavior = false;
            let mut window_behavior_was_enabled = false;
            let mut last_rotation = std::time::Instant::now();
            let mut last_rotation_period = None;
            let mut last_rotation_media = None;
            loop {
                std::thread::sleep(BEHAVIOR_POLL_INTERVAL);
                crate::diag::bump(&crate::diag::BEHAVIOUR_ITERS);
                // Ne clone le chemin du fond que lorsqu'il a changé : ce
                // sondage tourne chaque seconde, même en tray.
                let (fullscreen, maximized, rotation, media_changed, rotation_media) =
                    match state.lock() {
                        Ok(state) => {
                            let current = state
                                .background
                                .as_ref()
                                .map(|background| background.media.as_path());
                            let changed =
                                rotation_media_changed(last_rotation_media.as_deref(), current);
                            (
                                state.fullscreen,
                                state.maximized,
                                state.rotation,
                                changed,
                                if changed {
                                    current.map(|path| path.to_path_buf())
                                } else {
                                    None
                                },
                            )
                        }
                        Err(_) => return,
                    };
                if rotation != last_rotation_period || media_changed {
                    last_rotation = std::time::Instant::now();
                    last_rotation_period = rotation;
                    if media_changed {
                        last_rotation_media = rotation_media;
                    }
                }
                let window_behavior_enabled =
                    fullscreen != WindowBehavior::Continue || maximized != WindowBehavior::Continue;
                if !window_behavior_enabled
                    && !window_behavior_was_enabled
                    && !stopped_by_behavior
                    && rotation.is_none()
                {
                    continue;
                }
                let foreground = if window_behavior_enabled {
                    match foreground_window_state() {
                        Ok(foreground) => foreground,
                        Err(error) => {
                            if updates
                                .send(TrayUpdate::Status(format!(
                                    "Détection des fenêtres indisponible : {error}"
                                )))
                                .is_ok()
                            {
                                wake_ui();
                            }
                            continue;
                        }
                    }
                } else {
                    ForegroundWindowState::Normal
                };
                let behavior = match foreground {
                    ForegroundWindowState::Fullscreen => fullscreen,
                    ForegroundWindowState::Maximized => maximized,
                    ForegroundWindowState::Normal => WindowBehavior::Continue,
                };
                let mut message = None;

                if behavior != WindowBehavior::Continue {
                    match engine.lock() {
                        Ok(mut engine) => match behavior {
                            WindowBehavior::Stop => match engine.is_running() {
                                Ok(true) => match engine.stop_all() {
                                    Ok(()) => {
                                        stopped_by_behavior = true;
                                        message = behavior_message(foreground, behavior);
                                    }
                                    Err(error) => {
                                        message = Some(format!(
                                            "Arrêt automatique de mpv impossible : {error}"
                                        ));
                                    }
                                },
                                Ok(false) => {}
                                Err(error) => message = Some(error),
                            },
                            WindowBehavior::Pause => match engine.update_smart_pause(true) {
                                Ok(Some(true)) => message = behavior_message(foreground, behavior),
                                Ok(_) => {}
                                Err(error) => {
                                    message =
                                        Some(format!("Pause intelligente impossible : {error}"));
                                }
                            },
                            WindowBehavior::Continue => {}
                        },
                        Err(_) => return,
                    }
                } else {
                    if window_behavior_enabled || window_behavior_was_enabled {
                        if let Ok(mut engine) = engine.lock() {
                            match engine.update_smart_pause(false) {
                                Ok(Some(false)) => {
                                    message = Some("Reprise automatique".to_string())
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    message =
                                        Some(format!("Reprise automatique impossible : {error}"));
                                }
                            }
                        } else {
                            return;
                        }
                    }
                    if stopped_by_behavior {
                        stopped_by_behavior = false;
                        let background = match state.lock() {
                            Ok(state) => state.background.clone(),
                            Err(_) => return,
                        };
                        match background.as_ref() {
                            Some(spec) => match engine.lock() {
                                Ok(mut engine) => match engine.apply(
                                    &spec.media,
                                    &spec.mpv,
                                    spec.display.as_deref(),
                                    &spec.settings,
                                ) {
                                    Ok(()) => {
                                        message =
                                            Some("Fond réappliqué automatiquement".to_string())
                                    }
                                    Err(error) => {
                                        message = Some(format!(
                                            "Réapplication du fond impossible : {error}"
                                        ));
                                    }
                                },
                                Err(_) => return,
                            },
                            None => {
                                message = Some(
                                    "Aucun fond sélectionné à réappliquer après l'arrêt automatique"
                                        .to_string(),
                                );
                            }
                        }
                    }
                }
                window_behavior_was_enabled = window_behavior_enabled;
                if let Some(period) = rotation
                    && last_rotation.elapsed() >= period
                {
                    last_rotation = std::time::Instant::now();
                    let (library, background) = match state.lock() {
                        Ok(state) => (state.library.clone(), state.background.clone()),
                        Err(_) => return,
                    };
                    if let Some(spec) = background.as_ref()
                        && let Some(next) = next_media(&library, &spec.media)
                        && let Ok(mut engine) = engine.lock()
                    {
                        let running = engine.is_running().unwrap_or(false);
                        if running && !engine.is_paused() {
                            match engine.apply(
                                &next,
                                &spec.mpv,
                                spec.display.as_deref(),
                                &spec.settings,
                            ) {
                                Ok(()) => {
                                    message =
                                        Some(format!("Rotation automatique : {}", next.display()));
                                    if updates.send(TrayUpdate::Selected(next.clone())).is_ok() {
                                        wake_ui();
                                    }
                                    if let Ok(mut state) = state.lock()
                                        && let Some(background) = state.background.as_mut()
                                    {
                                        background.media = next;
                                    }
                                }
                                Err(error) => {
                                    message =
                                        Some(format!("Rotation automatique impossible : {error}"));
                                }
                            }
                        }
                    }
                }

                if let Some(message) = message
                    && updates.send(TrayUpdate::Status(message)).is_ok()
                {
                    wake_ui();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{
        DisplayInfo, DisplayRect, ForegroundWindowState, available_displays,
        classify_foreground_window, display_bounds, next_media, rect_covers_display,
        rotation_media_changed,
    };
    use std::path::PathBuf;

    fn display(device: &str, rect: DisplayRect) -> DisplayInfo {
        DisplayInfo {
            device: device.to_string(),
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            primary: false,
            rect,
        }
    }

    #[test]
    fn rotation_advances_to_the_next_media_and_wraps() {
        let library = [
            PathBuf::from("first.mp4"),
            PathBuf::from("second.mp4"),
            PathBuf::from("third.mp4"),
        ];

        assert_eq!(
            next_media(&library, &library[0]),
            Some(PathBuf::from("second.mp4"))
        );
        assert_eq!(
            next_media(&library, &library[2]),
            Some(PathBuf::from("first.mp4"))
        );
        assert_eq!(next_media(&library[..1], &library[0]), None);
    }

    #[test]
    fn rotation_media_change_detection_handles_appearance_and_removal() {
        let first = PathBuf::from("first.mp4");
        let second = PathBuf::from("second.mp4");

        assert!(!rotation_media_changed(
            Some(first.as_path()),
            Some(first.as_path())
        ));
        assert!(rotation_media_changed(
            Some(first.as_path()),
            Some(second.as_path())
        ));
        assert!(rotation_media_changed(None, Some(first.as_path())));
        assert!(rotation_media_changed(Some(first.as_path()), None));
        assert!(!rotation_media_changed(None, None));
    }

    #[test]
    fn all_displays_include_negative_origins_in_the_virtual_bounds() {
        let displays = [
            display(
                r"\\.\DISPLAY1",
                DisplayRect {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
            ),
            display(
                r"\\.\DISPLAY2",
                DisplayRect {
                    left: -1600,
                    top: -200,
                    right: 0,
                    bottom: 700,
                },
            ),
        ];

        assert_eq!(
            display_bounds(&displays, None).expect("all display bounds"),
            DisplayRect {
                left: -1600,
                top: -200,
                right: 1920,
                bottom: 1080,
            }
        );
    }

    #[test]
    fn selected_display_uses_its_own_bounds_case_insensitively() {
        let displays = [display(
            r"\\.\DISPLAY2",
            DisplayRect {
                left: -1600,
                top: 0,
                right: 0,
                bottom: 900,
            },
        )];

        assert_eq!(
            display_bounds(&displays, Some(r"\\.\display2")).expect("selected display"),
            displays[0].rect
        );
        assert!(display_bounds(&displays, Some(r"\\.\DISPLAY3")).is_err());
    }

    #[test]
    fn fullscreen_detection_requires_covering_the_entire_display() {
        let display = DisplayRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(rect_covers_display(
            DisplayRect {
                left: 1,
                top: 0,
                right: 1919,
                bottom: 1080,
            },
            display
        ));
        assert!(!rect_covers_display(
            DisplayRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            display
        ));
    }

    #[test]
    fn foreground_state_distinguishes_maximized_from_fullscreen() {
        let display = DisplayRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(
            classify_foreground_window(display, display, true),
            ForegroundWindowState::Maximized
        );
        assert_eq!(
            classify_foreground_window(display, display, false),
            ForegroundWindowState::Fullscreen
        );
        assert_eq!(
            classify_foreground_window(
                DisplayRect {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                display,
                false
            ),
            ForegroundWindowState::Normal
        );
    }

    #[test]
    fn monitor_enumeration_returns_valid_display_geometry() {
        let displays = available_displays().expect("enumerate connected displays");

        assert!(!displays.is_empty());
        assert!(displays.iter().any(|display| display.primary));
        assert!(
            displays
                .iter()
                .all(|display| display.width > 0 && display.height > 0)
        );
    }
}
