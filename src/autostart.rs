use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use winapi::shared::winerror::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use winapi::um::winnt::{KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
use winapi::um::winreg::{
    HKEY_CURRENT_USER, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "LivePaper";

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn startup_command(executable: &Path) -> Vec<u16> {
    let mut command = vec![b'"' as u16];
    command.extend(executable.as_os_str().encode_wide());
    command.extend("\" --apply-last".encode_utf16());
    command.push(0);
    command
}

fn registry_result(status: i32) -> io::Result<()> {
    if status == ERROR_SUCCESS as i32 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

fn open_run_key(run_key: &str, access: u32) -> io::Result<Option<winapi::shared::minwindef::HKEY>> {
    let path = wide(run_key);
    let mut key = ptr::null_mut();
    // SAFETY: path is null-terminated and key points to writable storage.
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) };
    if status == ERROR_FILE_NOT_FOUND as i32 || status == ERROR_PATH_NOT_FOUND as i32 {
        return Ok(None);
    }
    registry_result(status)?;
    Ok(Some(key))
}

pub fn is_enabled() -> io::Result<bool> {
    is_enabled_at(RUN_KEY, VALUE_NAME)
}

fn is_enabled_at(run_key: &str, value_name: &str) -> io::Result<bool> {
    let Some(key) = open_run_key(run_key, KEY_QUERY_VALUE)? else {
        return Ok(false);
    };
    let name = wide(value_name);
    let mut length = 0;
    // SAFETY: key and name are valid; a null data pointer requests only the
    // value's size, which is sufficient to determine whether it exists.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut length,
        )
    };
    // SAFETY: key was opened successfully by this module.
    let close_status = unsafe { RegCloseKey(key) };
    if status == ERROR_FILE_NOT_FOUND as i32 {
        registry_result(close_status)?;
        return Ok(false);
    }
    registry_result(status)?;
    registry_result(close_status)?;
    Ok(true)
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    set_enabled_at(RUN_KEY, VALUE_NAME, enabled)
}

fn set_enabled_at(run_key: &str, value_name: &str, enabled: bool) -> io::Result<()> {
    let path = wide(run_key);
    let name = wide(value_name);
    if enabled {
        let executable = std::env::current_exe()?;
        let command = startup_command(&executable);
        let byte_count = u32::try_from(command.len() * size_of::<u16>())
            .map_err(|_| io::Error::other("Chemin d'exécutable trop long"))?;
        let mut key = ptr::null_mut();
        // SAFETY: all strings are null-terminated and key points to writable storage.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                ptr::null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                ptr::null_mut(),
                &mut key,
                ptr::null_mut(),
            )
        };
        registry_result(status)?;
        // SAFETY: the key is open and command contains valid UTF-16 including NUL.
        let status = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                byte_count,
            )
        };
        // SAFETY: key was opened successfully by RegCreateKeyExW.
        let close_status = unsafe { RegCloseKey(key) };
        registry_result(status)?;
        registry_result(close_status)
    } else {
        let Some(key) = open_run_key(run_key, KEY_SET_VALUE)? else {
            return Ok(());
        };
        // SAFETY: key is open and name is null-terminated.
        let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        // SAFETY: key was opened successfully by open_run_key.
        let close_status = unsafe { RegCloseKey(key) };
        if status != ERROR_FILE_NOT_FOUND as i32 {
            registry_result(status)?;
        }
        registry_result(close_status)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HKEY_CURRENT_USER, is_enabled_at, set_enabled_at,
        startup_command, wide,
    };
    use std::path::Path;
    use winapi::um::winreg::RegDeleteKeyW;

    #[test]
    fn startup_command_quotes_unicode_executable_path_and_applies_last() {
        let command = startup_command(Path::new(r"C:\Program Files\LivePaper\LivePaper é.exe"));

        assert_eq!(command.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&command[..command.len() - 1])
                .expect("startup command is valid UTF-16"),
            r#""C:\Program Files\LivePaper\LivePaper é.exe" --apply-last"#
        );
    }

    #[test]
    fn registry_startup_toggle_round_trips_without_touching_user_run_key() {
        let run_key = format!(r"Software\LivePaper-Autostart-Test-{}", std::process::id());
        let value_name = "LivePaper";
        let result = (|| {
            if is_enabled_at(&run_key, value_name)? {
                return Err(std::io::Error::other(
                    "Temporary startup test value already exists",
                ));
            }
            set_enabled_at(&run_key, value_name, true)?;
            if !is_enabled_at(&run_key, value_name)? {
                return Err(std::io::Error::other("Startup test value was not created"));
            }
            set_enabled_at(&run_key, value_name, false)?;
            if is_enabled_at(&run_key, value_name)? {
                return Err(std::io::Error::other("Startup test value was not removed"));
            }
            Ok(())
        })();

        let path = wide(&run_key);
        // SAFETY: this test created the temporary key under the current user's
        // Software hive and removes only that uniquely named key.
        let cleanup_status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, path.as_ptr()) };
        assert!(result.is_ok(), "registry toggle failed: {result:?}");
        assert!(
            cleanup_status == ERROR_SUCCESS as i32 || cleanup_status == ERROR_FILE_NOT_FOUND as i32,
            "temporary registry key cleanup failed: {}",
            std::io::Error::from_raw_os_error(cleanup_status)
        );
    }
}
