use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Default)]
pub struct Engine {
    child: Option<Child>,
}

impl Engine {
    pub fn apply(&mut self, media: &Path, mpv: &Path) -> Result<(), String> {
        if !media.exists() {
            return Err(format!("Fichier introuvable : {}", media.display()));
        }
        if !mpv.exists() {
            return Err(format!("mpv.exe introuvable : {}", mpv.display()));
        }

        self.stop();
        let target = crate::workerw::find_target()
            .ok_or_else(|| "Impossible de trouver le bureau (Progman)".to_string())?;

        let child = Command::new(mpv)
            .arg(format!("--wid={}", target.parent as usize))
            .args([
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
        crate::workerw::attach_layered(&target)

        let child = Command::new(mpv)
            .arg(format!("--wid={}", workerw as usize))
            .args([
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
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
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
