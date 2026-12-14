//! Instrumentation temporaire de diagnostic (P3-00).
//!
//! Activée uniquement si la variable d'environnement `LIVEPAPER_DIAG`
//! vaut `1` : un thread écrit toutes les 5 secondes les deltas des
//! compteurs ci-dessous dans `diag.log`, à côté du fichier de
//! configuration. Objectif : attribuer la consommation CPU en tray à un
//! sous-système (boucle UI, miniatures, comportements, IPC mpv,
//! surveillance de dossiers) avant tout correctif. À retirer avant merge.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub static UPDATE_CALLS: AtomicU64 = AtomicU64::new(0);
pub static UPDATE_EARLY_RETURNS: AtomicU64 = AtomicU64::new(0);
pub static REPAINT_REQUESTED: AtomicU64 = AtomicU64::new(0);
pub static WAKE_THUMBNAIL: AtomicU64 = AtomicU64::new(0);
pub static WAKE_WATCHER: AtomicU64 = AtomicU64::new(0);
pub static WAKE_BEHAVIOUR: AtomicU64 = AtomicU64::new(0);
pub static THUMBNAIL_JOBS: AtomicU64 = AtomicU64::new(0);
pub static BEHAVIOUR_ITERS: AtomicU64 = AtomicU64::new(0);
pub static IPC_COMMANDS: AtomicU64 = AtomicU64::new(0);
pub static WATCHER_SCANS: AtomicU64 = AtomicU64::new(0);
pub static TRAY_UPDATES_DRAINED: AtomicU64 = AtomicU64::new(0);
pub static WINDOW_HIDDEN: AtomicBool = AtomicBool::new(false);
pub static HIDE_PENDING: AtomicBool = AtomicBool::new(false);
pub static WINDOW_MINIMIZED: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("LIVEPAPER_DIAG").is_ok_and(|value| value == "1"))
}

pub fn bump(counter: &AtomicU64) {
    if enabled() {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

fn snapshot(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::Relaxed)
}

pub fn spawn_logger(ui_hidden: Arc<AtomicBool>) {
    if !enabled() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("livepaper-diag".to_string())
        .spawn(move || {
            let path = crate::config::Config::path()
                .parent()
                .map(|parent| parent.join("diag.log"))
                .unwrap_or_else(|| std::path::PathBuf::from("diag.log"));
            let mut previous = [0u64; 11];
            loop {
                std::thread::sleep(Duration::from_secs(5));
                let current = [
                    snapshot(&UPDATE_CALLS),
                    snapshot(&UPDATE_EARLY_RETURNS),
                    snapshot(&REPAINT_REQUESTED),
                    snapshot(&WAKE_THUMBNAIL),
                    snapshot(&WAKE_WATCHER),
                    snapshot(&WAKE_BEHAVIOUR),
                    snapshot(&THUMBNAIL_JOBS),
                    snapshot(&BEHAVIOUR_ITERS),
                    snapshot(&IPC_COMMANDS),
                    snapshot(&WATCHER_SCANS),
                    snapshot(&TRAY_UPDATES_DRAINED),
                ];
                let mut deltas = [0u64; 11];
                for index in 0..11 {
                    deltas[index] = current[index] - previous[index];
                }
                previous = current;
                let line = format!(
                    "update={} early={} repaint_req={} wake_thumb={} wake_watch={} wake_behav={} thumb_jobs={} behav_iters={} ipc={} scans={} tray_updates={} ui_hidden={} window_hidden={} hide_pending={} minimized={}\n",
                    deltas[0],
                    deltas[1],
                    deltas[2],
                    deltas[3],
                    deltas[4],
                    deltas[5],
                    deltas[6],
                    deltas[7],
                    deltas[8],
                    deltas[9],
                    deltas[10],
                    ui_hidden.load(Ordering::Acquire),
                    WINDOW_HIDDEN.load(Ordering::Acquire),
                    HIDE_PENDING.load(Ordering::Acquire),
                    WINDOW_MINIMIZED.load(Ordering::Acquire),
                );
                if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
                    let _ = file.write_all(line.as_bytes());
                }
            }
        });
}
