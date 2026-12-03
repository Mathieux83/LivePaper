use std::ptr;
use std::time::Duration;
use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, TRUE};
use winapi::shared::windef::{HWND, RECT};
use winapi::um::winuser::{
    EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GetClientRect, GetWindowLongW, LWA_ALPHA,
    SMTO_NORMAL, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetWindowLongW, SetWindowPos, WS_EX_LAYERED,
};

pub struct Target {
    pub parent: HWND,
    pub shell_view: Option<HWND>,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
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
