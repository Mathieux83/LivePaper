use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const PIPE: &str = r"\\.\pipe\livepaper-mpv";

#[derive(Default)]
pub struct Engine {
    child: Option<Child>,
    paused: bool,
}

impl Engine {
    pub fn apply(&mut self, media: &Path, mpv: &Path) -> Result<(), String> {
        if !media.exists() {
            return Err(format!("Fichier introuvable : {}", media.display()));
        }
        if !mpv.exists() {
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

        self.stop();
        let target = crate::workerw::find_target()
            .ok_or_else(|| "Impossible de trouver le bureau (Progman)".to_string())?;

        let child = Command::new(mpv)
            .arg(format!("--wid={}", target.parent as usize))
            .arg(format!("--input-ipc-server={PIPE}"))
            .args([
                "--no-config",
                "--no-audio",
                "--no-osc",
                "--no-osd-bar",
                "--no-input-default-bindings",
                "--loop-playlist=inf",
                "--image-display-duration=inf",
                "--hwdec=auto-safe",
                "--vo=gpu-next",
                "--really-quiet",
            ])
            .arg(media)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Lancement de mpv impossible : {e}"))?;

        self.child = Some(child);
        self.paused = false;

        if let Err(err) = crate::workerw::attach_layered(&target) {
            self.stop();
            return Err(err);
        }
        Ok(())
    }

    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn toggle_pause(&mut self) -> Result<(), String> {
        let paused = !self.paused;
        let mut pipe = OpenOptions::new()
            .write(true)
            .open(PIPE)
            .map_err(|e| format!("Contrôle de mpv impossible : {e}"))?;
        let command = format!("{{\"command\":[\"set_property\",\"pause\",{paused}]}}\n");
        pipe.write_all(command.as_bytes())
            .map_err(|e| format!("Envoi à mpv impossible : {e}"))?;
        self.paused = paused;
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.paused = false;
    }

    pub fn stop_running(&self) {
        let _ = Command::new("taskkill")
            .args(["/F", "/IM", "mpv.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}