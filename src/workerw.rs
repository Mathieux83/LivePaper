use std::ptr;
use std::time::Duration;
use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, TRUE};
use winapi::shared::windef::{HDC, HMONITOR, HWND, LPRECT, POINT};
use winapi::um::winuser::{
    EnumDisplayMonitors, EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GetForegroundWindow,
    GetMonitorInfoW, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, IsZoomed, LWA_ALPHA, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW,
    MONITORINFOF_PRIMARY, MonitorFromWindow, SMTO_NORMAL, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, ScreenToClient, SendMessageTimeoutW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, ShowWindow, WS_EX_LAYERED,
};

pub const APP_WINDOW_TITLE: &str = "LivePaper";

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
        if IsZoomed(hwnd) != 0 {
            return Ok(ForegroundWindowState::Maximized);
        }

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
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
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

#[cfg(test)]
mod tests {
    use super::{
        DisplayInfo, DisplayRect, ForegroundWindowState, available_displays,
        classify_foreground_window, display_bounds, rect_covers_display,
    };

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
