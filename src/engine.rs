use crate::config::{FitMode, MpvSettings};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use winapi::shared::minwindef::FALSE;
use winapi::shared::ntdef::HANDLE;
use winapi::um::handleapi::CloseHandle;
use winapi::um::processthreadsapi::{OpenProcess, TerminateProcess};
use winapi::um::synchapi::WaitForSingleObject;
use winapi::um::winbase::INFINITE;
use winapi::um::winnt::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, SYNCHRONIZE};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;
const ERROR_NOT_SUPPORTED: i32 = 50;
const ERROR_INVALID_PARAMETER: i32 = 87;
const LEGACY_PIPE: &str = r"\\.\pipe\livepaper-mpv";
const PIPE_PREFIX: &str = r"\\.\pipe\livepaper-mpv-";
static NEXT_PIPE_ID: AtomicUsize = AtomicUsize::new(0);

pub struct Engine {
    child: Option<Child>,
    paused: bool,
    smart_pause_owned: bool,
    pipe_id: String,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            child: None,
            paused: false,
            smart_pause_owned: false,
            pipe_id: format!(
                "{}-{}",
                std::process::id(),
                NEXT_PIPE_ID.fetch_add(1, Ordering::Relaxed)
            ),
        }
    }
}

impl Engine {
    pub fn validate_mpv(mpv: &Path) -> Result<(), String> {
        if !mpv.is_file() {
            return Err(format!("mpv.exe introuvable : {}", mpv.display()));
        }
        let name = mpv
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if name.contains("mpvnet") || name.contains("mpv.net") {
            return Err("mpv.net n'est pas compatible : utilise le mpv.exe officiel".to_string());
        }
        Ok(())
    }

    pub fn apply(
        &mut self,
        media: &Path,
        mpv: &Path,
        selected_display: Option<&str>,
        settings: &MpvSettings,
    ) -> Result<(), String> {
        if !media.exists() {
            return Err(format!("Fichier introuvable : {}", media.display()));
        }
        Self::validate_mpv(mpv)?;
        settings.validate()?;
        let target = crate::workerw::find_target()
            .ok_or_else(|| "Impossible de trouver le bureau (Progman)".to_string())?;
        crate::workerw::validate_display(selected_display)?;
        self.stop_all()?;

        let args = mpv_args(
            media,
            target.parent as usize,
            &pipe_path(&self.pipe_id),
            settings,
        );
        let spawn_mpv = |flags| {
            let mut command = Command::new(mpv);
            command
                .args(&args)
                .arg(media)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags);
            command.spawn()
        };
        let child = match spawn_mpv(CREATE_NO_WINDOW) {
            Ok(child) => child,
            Err(err) if err.raw_os_error() == Some(ERROR_NOT_SUPPORTED) => {
                spawn_mpv(DETACHED_PROCESS).map_err(|fallback_err| {
                    format!(
                        "Lancement de mpv impossible (mode normal : {err}; mode détaché : {fallback_err})"
                    )
                })?
            }
            Err(err) => return Err(format!("Lancement de mpv impossible : {err}")),
        };

        self.child = Some(child);
        self.paused = false;
        self.smart_pause_owned = false;

        if let Err(err) = crate::workerw::attach_layered(&target, selected_display) {
            return match self.stop() {
                Ok(()) => Err(err),
                Err(stop_err) => Err(format!("{err}; arrêt de mpv impossible : {stop_err}")),
            };
        }
        Ok(())
    }

    pub fn is_running(&mut self) -> Result<bool, String> {
        match self.child.as_mut() {
            Some(child) => child
                .try_wait()
                .map(|status| status.is_none())
                .map_err(|err| format!("Vérification de mpv impossible : {err}")),
            None => persisted_pid_running()
                .map_err(|err| format!("Vérification de mpv impossible : {err}")),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn toggle_pause(&mut self) -> Result<(), String> {
        if !self.is_running()? {
            return Err("mpv n'est plus en cours d'exécution".to_string());
        }

        let next_paused = !self.read_pause_state()?;
        self.set_pause_state(next_paused)?;
        self.smart_pause_owned = false;
        Ok(())
    }

    pub fn update_smart_pause(&mut self, should_pause: bool) -> Result<Option<bool>, String> {
        if !self.is_running()? {
            self.smart_pause_owned = false;
            return Ok(None);
        }
        if !should_pause && !self.smart_pause_owned {
            return Ok(None);
        }
        if should_pause && self.smart_pause_owned && self.paused {
            // Déjà en pause intelligente : inutile de rouvrir le canal IPC
            // chaque seconde tant que l'état demandé ne change pas. Une
            // pause manuelle passe par `toggle_pause`, qui rend la main en
            // remettant `smart_pause_owned` à `false`.
            return Ok(None);
        }

        let paused = self.read_pause_state()?;
        let Some(next_paused) = smart_pause_decision(should_pause, paused, self.smart_pause_owned)
        else {
            return Ok(None);
        };
        self.set_pause_state(next_paused)?;
        self.smart_pause_owned = next_paused;
        Ok(Some(next_paused))
    }

    fn read_pause_state(&self) -> Result<bool, String> {
        let pipe_name = if self.child.is_some() {
            pipe_path(&self.pipe_id)
        } else {
            persisted_pipe_path().map_err(|err| format!("Canal IPC de mpv indisponible : {err}"))?
        };
        let pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)
            .map_err(|e| format!("Contrôle de mpv impossible : {e}"))?;
        let mut pipe = BufReader::new(pipe);
        let state = send_ipc_command(&mut pipe, 1, serde_json::json!(["get_property", "pause"]))?;
        let paused = state
            .get("data")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| "mpv a renvoyé un état de pause invalide".to_string())?;
        Ok(paused)
    }

    fn set_pause_state(&mut self, paused: bool) -> Result<(), String> {
        let pipe_name = if self.child.is_some() {
            pipe_path(&self.pipe_id)
        } else {
            persisted_pipe_path().map_err(|err| format!("Canal IPC de mpv indisponible : {err}"))?
        };
        let pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)
            .map_err(|e| format!("Contrôle de mpv impossible : {e}"))?;
        let mut pipe = BufReader::new(pipe);
        send_ipc_command(
            &mut pipe,
            1,
            serde_json::json!(["set_property", "pause", paused]),
        )?;
        self.paused = paused;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), String> {
        if let Some(mut child) = self.child.take() {
            match child.try_wait() {
                Ok(Some(_)) => {}
                Ok(None) => {
                    if let Err(kill_err) = child.kill() {
                        match child.try_wait() {
                            Ok(Some(_)) => {}
                            Ok(None) => {
                                self.child = Some(child);
                                return Err(format!("Arrêt de mpv impossible : {kill_err}"));
                            }
                            Err(wait_err) => {
                                self.child = Some(child);
                                return Err(format!(
                                    "Arrêt de mpv impossible : {kill_err}; vérification impossible : {wait_err}"
                                ));
                            }
                        }
                    } else if let Err(err) = child.wait() {
                        self.child = Some(child);
                        return Err(format!("Attente de l'arrêt de mpv impossible : {err}"));
                    }
                }
                Err(err) => {
                    self.child = Some(child);
                    return Err(format!(
                        "Vérification de mpv avant arrêt impossible : {err}"
                    ));
                }
            }
        }
        self.paused = false;
        self.smart_pause_owned = false;
        Ok(())
    }

    pub fn stop_all(&mut self) -> Result<(), String> {
        self.stop()?;
        match stop_persisted_pid() {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!(
                "Arrêt du processus mpv mémorisé impossible : {err}"
            )),
        }
    }

    pub fn detach(&mut self) -> Result<u32, String> {
        let Some(child) = self.child.as_ref() else {
            return Err("Aucun processus mpv à détacher".to_string());
        };
        let pid = child.id();
        let state_path = crate::config::Config::state_path();
        if let Some(parent) = state_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Impossible de créer le dossier d'état de mpv : {e}"))?;
        }
        std::fs::write(state_path, format!("{pid}\n{}", self.pipe_id))
            .map_err(|e| format!("Impossible de mémoriser le PID de mpv : {e}"))?;
        self.child.take();
        self.paused = false;
        self.smart_pause_owned = false;
        Ok(pid)
    }

    pub fn stop_running() -> Result<(), String> {
        match stop_persisted_pid() {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!("Arrêt de mpv impossible : {err}")),
        }
    }
}

fn smart_pause_decision(
    should_pause: bool,
    currently_paused: bool,
    smart_pause_owned: bool,
) -> Option<bool> {
    if should_pause && !currently_paused && !smart_pause_owned {
        Some(true)
    } else if !should_pause && smart_pause_owned {
        Some(false)
    } else {
        None
    }
}

fn mpv_args(media: &Path, target: usize, pipe: &str, settings: &MpvSettings) -> Vec<String> {
    let mut args = vec![
        format!("--wid={target}"),
        format!("--input-ipc-server={pipe}"),
    ];
    match settings.fit_mode {
        FitMode::Automatic if is_still_image(media) => {
            args.push("--panscan=1".to_string());
        }
        FitMode::Fill => {
            args.push("--panscan=1".to_string());
        }
        FitMode::Fit => args.push("--panscan=0".to_string()),
        FitMode::Stretch => args.push("--keepaspect=no".to_string()),
        FitMode::Automatic => {}
    }
    args.extend(
        [
            "--no-config",
            "--no-osc",
            "--no-osd-bar",
            "--no-input-default-bindings",
            "--loop-playlist=inf",
            "--image-display-duration=inf",
            "--vo=gpu-next",
            "--really-quiet",
        ]
        .map(str::to_string),
    );
    if settings.audio_enabled {
        args.push(format!("--volume={}", settings.volume));
    } else {
        args.push("--no-audio".to_string());
    }
    args.push(if settings.hwdec_enabled {
        "--hwdec=auto-safe".to_string()
    } else {
        "--hwdec=no".to_string()
    });
    if let Some(fps) = settings.max_fps
        && !is_still_image(media)
    {
        args.push(format!("--vf=lavfi=[fps=fps={fps}]"));
    }
    args
}

fn is_still_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp" | "bmp")
    )
}

fn pipe_path(pipe_id: &str) -> String {
    format!("{PIPE_PREFIX}{pipe_id}")
}

struct PersistedProcess {
    pid: u32,
    pipe_id: Option<String>,
}

fn read_persisted_process() -> std::io::Result<PersistedProcess> {
    let text = std::fs::read_to_string(crate::config::Config::state_path())?;
    parse_persisted_process(&text)
}

fn parse_persisted_process(text: &str) -> std::io::Result<PersistedProcess> {
    let mut lines = text.lines();
    let pid_line = lines
        .next()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    let pid = pid_line
        .trim()
        .parse::<u32>()
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let pipe_id = lines
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if pipe_id.as_deref().is_some_and(|id| {
        !id.chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    }) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "identifiant de canal IPC invalide",
        ));
    }
    Ok(PersistedProcess { pid, pipe_id })
}

fn persisted_pipe_path() -> std::io::Result<String> {
    Ok(match read_persisted_process()?.pipe_id {
        Some(pipe_id) => pipe_path(&pipe_id),
        None => LEGACY_PIPE.to_string(),
    })
}

fn send_ipc_command(
    pipe: &mut BufReader<File>,
    request_id: u64,
    command: serde_json::Value,
) -> Result<serde_json::Value, String> {
    crate::diag::bump(&crate::diag::IPC_COMMANDS);
    let message = serde_json::json!({
        "command": command,
        "request_id": request_id
    });
    let mut bytes = serde_json::to_vec(&message)
        .map_err(|err| format!("Préparation de la commande IPC impossible : {err}"))?;
    bytes.push(b'\n');
    pipe.get_mut()
        .write_all(&bytes)
        .map_err(|err| format!("Envoi de la commande IPC à mpv impossible : {err}"))?;
    pipe.get_mut()
        .flush()
        .map_err(|err| format!("Envoi de la commande IPC à mpv impossible : {err}"))?;

    let response = loop {
        let mut line = String::new();
        if pipe
            .read_line(&mut line)
            .map_err(|err| format!("Lecture de la réponse IPC de mpv impossible : {err}"))?
            == 0
        {
            return Err("mpv a fermé le canal IPC sans répondre".to_string());
        }
        let response: serde_json::Value = serde_json::from_str(&line)
            .map_err(|err| format!("Réponse IPC de mpv invalide : {err}"))?;
        if response
            .get("request_id")
            .and_then(serde_json::Value::as_u64)
            == Some(request_id)
        {
            break response;
        }
        if response.get("event").is_none() {
            return Err("Réponse IPC de mpv inattendue".to_string());
        }
    };
    let result = response
        .get("error")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Réponse IPC de mpv incomplète".to_string())?;
    if result != "success" {
        return Err(format!("mpv a refusé la commande IPC : {result}"));
    }
    Ok(response)
}

fn persisted_pid_running() -> std::io::Result<bool> {
    let process_state = match read_persisted_process() {
        Ok(process_state) => process_state,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };

    // SAFETY: le handle est ouvert pour consulter l'état du PID mémorisé par LivePaper.
    unsafe {
        let process = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
            FALSE,
            process_state.pid,
        );
        if process.is_null() {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_INVALID_PARAMETER) {
                return Ok(false);
            }
            return Err(err);
        }
        let result = WaitForSingleObject(process, 0);
        if result == u32::MAX {
            let err = std::io::Error::last_os_error();
            CloseHandle(process);
            return Err(err);
        }
        CloseHandle(process);
        match result {
            0 => Ok(false),
            258 => Ok(true),
            _ => Err(std::io::Error::other(format!(
                "résultat inattendu de WaitForSingleObject : {result}"
            ))),
        }
    }
}

fn stop_persisted_pid() -> std::io::Result<()> {
    let path = crate::config::Config::state_path();
    let process_state = read_persisted_process()?;

    // SAFETY: le handle est créé pour cet identifiant PID lu depuis notre fichier d'état.
    unsafe {
        let process: HANDLE = OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
            FALSE,
            process_state.pid,
        );
        if process.is_null() {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_INVALID_PARAMETER) {
                return match std::fs::remove_file(&path) {
                    Ok(()) => Ok(()),
                    Err(remove_err) if remove_err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(remove_err) => Err(remove_err),
                };
            }
            return Err(err);
        }
        if TerminateProcess(process, 1) == 0 {
            let err = std::io::Error::last_os_error();
            CloseHandle(process);
            return Err(err);
        }
        if WaitForSingleObject(process, INFINITE) == u32::MAX {
            let err = std::io::Error::last_os_error();
            CloseHandle(process);
            return Err(err);
        }
        CloseHandle(process);
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Err(err) = self.stop() {
            eprintln!("Erreur à la fermeture de mpv : {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Engine, mpv_args, parse_persisted_process, pipe_path, smart_pause_decision};
    use crate::config::{FitMode, MpvSettings};
    use std::fs;
    use std::path::Path;

    #[test]
    fn still_images_fill_the_target_without_stretching() {
        let args = mpv_args(
            Path::new("fond.JPG"),
            123,
            &pipe_path("test"),
            &MpvSettings::default(),
        );

        assert!(args.contains(&"--panscan=1".to_string()));
        assert!(args.contains(&"--no-audio".to_string()));
        assert!(args.contains(&"--hwdec=auto-safe".to_string()));
    }

    #[test]
    fn videos_keep_their_existing_framing() {
        let args = mpv_args(
            Path::new("fond.mp4"),
            123,
            &pipe_path("test"),
            &MpvSettings::default(),
        );

        assert!(!args.iter().any(|arg| arg.starts_with("--panscan=")));
    }

    #[test]
    fn mpv_args_apply_audio_fit_fps_and_hwdec_settings() {
        let settings = MpvSettings {
            audio_enabled: true,
            volume: 45,
            fit_mode: FitMode::Stretch,
            max_fps: Some(30),
            hwdec_enabled: false,
        };
        let args = mpv_args(Path::new("fond.mp4"), 123, &pipe_path("test"), &settings);

        assert!(args.contains(&"--volume=45".to_string()));
        assert!(args.contains(&"--keepaspect=no".to_string()));
        assert!(args.contains(&"--vf=lavfi=[fps=fps=30]".to_string()));
        assert!(args.contains(&"--hwdec=no".to_string()));
        assert!(!args.contains(&"--no-audio".to_string()));
    }

    #[test]
    fn mpv_args_fill_or_fit_without_changing_aspect_ratio() {
        let fill = MpvSettings {
            fit_mode: FitMode::Fill,
            ..MpvSettings::default()
        };
        let fit = MpvSettings {
            fit_mode: FitMode::Fit,
            ..MpvSettings::default()
        };

        assert!(
            mpv_args(Path::new("fond.mp4"), 123, &pipe_path("test"), &fill)
                .contains(&"--panscan=1".to_string())
        );
        assert!(
            mpv_args(Path::new("fond.mp4"), 123, &pipe_path("test"), &fit)
                .contains(&"--panscan=0".to_string())
        );
    }

    #[test]
    fn mpv_args_skip_fps_filter_for_still_images() {
        let settings = MpvSettings {
            max_fps: Some(30),
            ..MpvSettings::default()
        };
        let args = mpv_args(Path::new("fond.png"), 123, &pipe_path("test"), &settings);

        assert!(!args.iter().any(|arg| arg.starts_with("--vf=")));
    }

    #[test]
    fn mpv_validation_reports_missing_and_incompatible_executables() {
        let dir =
            std::env::temp_dir().join(format!("livepaper-mpv-validation-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create test directory");
        let missing = dir.join("missing.exe");
        let incompatible = dir.join("mpv.net.exe");
        let valid = dir.join("mpv.exe");
        fs::write(&incompatible, []).expect("create incompatible fixture");
        fs::write(&valid, []).expect("create valid fixture");

        assert!(Engine::validate_mpv(&missing).is_err());
        assert!(Engine::validate_mpv(&incompatible).is_err());
        assert!(Engine::validate_mpv(&valid).is_ok());

        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[test]
    fn engine_instances_receive_distinct_ipc_pipes() {
        let first = Engine::default();
        let second = Engine::default();

        assert_ne!(first.pipe_id, second.pipe_id);
        assert_ne!(pipe_path(&first.pipe_id), pipe_path(&second.pipe_id));
    }

    #[test]
    fn smart_pause_respects_manual_pause_and_only_resumes_its_own_pause() {
        assert_eq!(smart_pause_decision(true, false, false), Some(true));
        assert_eq!(smart_pause_decision(true, true, false), None);
        assert_eq!(smart_pause_decision(true, true, true), None);
        assert_eq!(smart_pause_decision(false, true, true), Some(false));
        assert_eq!(smart_pause_decision(false, true, false), None);
    }

    #[test]
    fn persisted_process_supports_legacy_pid_and_validates_pipe_ids() {
        let legacy = parse_persisted_process("1234").expect("parse legacy PID");
        assert_eq!(legacy.pid, 1234);
        assert!(legacy.pipe_id.is_none());

        let current = parse_persisted_process("5678\n123-0").expect("parse PID and pipe ID");
        assert_eq!(current.pid, 5678);
        assert_eq!(current.pipe_id.as_deref(), Some("123-0"));

        assert!(parse_persisted_process("5678\n..\\outside").is_err());
    }
}
