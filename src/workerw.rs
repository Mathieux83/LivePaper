use std::ptr;
use std::time::Duration;
use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, TRUE};
use winapi::shared::windef::{HWND, RECT};
use winapi::um::winuser::{
    EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GetClientRect, GetWindowLongW,
    GetWindowTextW, GetWindowThreadProcessId, LWA_ALPHA, SMTO_NORMAL, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, ShowWindow, WS_EX_LAYERED,
};

pub const APP_WINDOW_TITLE: &str = "LivePaper";

pub struct Target {
    pub parent: HWND,
    pub shell_view: Option<HWND>,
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

pub fn attach_layered(target: &Target) -> Result<(), String> {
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

                let mut rect: RECT = std::mem::zeroed();
                if GetClientRect(target.parent, &mut rect) == 0 {
                    return Err("Impossible de mesurer la zone du bureau".to_string());
                }
                let insert_after = target.shell_view.unwrap_or(ptr::null_mut());
                if SetWindowPos(
                    hwnd,
                    insert_after,
                    0,
                    0,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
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
