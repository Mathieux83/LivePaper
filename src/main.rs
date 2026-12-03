#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod engine;
mod gui;
mod workerw;

use clap::Parser;
use config::Config;
use engine::Engine;
use rand::seq::IndexedRandom;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(
    name = "livepaper",
    version,
    about = "Fond d'ecran video/image local via mpv"
)]
struct Args {
    #[arg(long, num_args = 1..)]
    add: Vec<PathBuf>,

    #[arg(long)]
    list: bool,

    #[arg(long)]
    set: Option<String>,

    #[arg(long)]
    random: bool,

    #[arg(long)]
    apply_last: bool,

    #[arg(long)]
    stop: bool,
}

#[cfg(windows)]
fn attach_parent_console() {
    use std::fs::OpenOptions;
    use std::os::windows::io::IntoRawHandle;
    use winapi::um::processenv::SetStdHandle;
    use winapi::um::winbase::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    use winapi::um::wincon::{ATTACH_PARENT_PROCESS, AttachConsole};

    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        if let Ok(out) = OpenOptions::new().write(true).open("CONOUT$") {
            let handle = out.into_raw_handle();
            SetStdHandle(STD_OUTPUT_HANDLE, handle as _);
            SetStdHandle(STD_ERROR_HANDLE, handle as _);
        }
    }
}

fn is_media(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some(
            "mp4"
                | "webm"
                | "mkv"
                | "mov"
                | "avi"
                | "m4v"
                | "jpg"
                | "jpeg"
                | "png"
                | "webp"
                | "bmp"
                | "gif"
        )
    )
}

fn collect(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return if is_media(path) {
            vec![path.to_path_buf()]
        } else {
            vec![]
        };
    }
    if path.is_dir() {
        return walkdir(path);
    }
    vec![]
}

fn walkdir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walkdir(&path));
            } else if is_media(&path) {
                out.push(path);
            }
        }
    }
    out
}

fn resolve_target(cfg: &Config, value: &str) -> Option<PathBuf> {
    if let Ok(index) = value.parse::<usize>() {
        if index >= 1 && index <= cfg.library.len() {
            return Some(cfg.library[index - 1].clone());
        }
    }
    let direct = PathBuf::from(value);
    if direct.exists() {
        return Some(direct);
    }
    cfg.library
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(value))
        .cloned()
}

fn run_cli(args: Args) -> i32 {
    attach_parent_console();
    let mut cfg = Config::load();

    if !args.add.is_empty() {
        let mut added = 0;
        for item in &args.add {
            for path in collect(item) {
                if !cfg.library.contains(&path) {
                    cfg.library.push(path);
                    added += 1;
                }
            }
        }
        let _ = cfg.save();
        println!("{added} fichier(s) ajoute(s).");
    }

    if args.list {
        for (i, path) in cfg.library.iter().enumerate() {
            println!("{:3}  {}", i + 1, path.display());
        }
    }

    let mut target = args.set.as_deref().and_then(|v| resolve_target(&cfg, v));
    if args.random {
        target = cfg.library.choose(&mut rand::rng()).cloned();
    }
    if args.apply_last {
        target = cfg.selected.clone();
    }

    if let Some(path) = target {
        let mpv = cfg.mpv_path();
        let mut engine = Engine::default();
        if let Err(err) = engine.apply(&path, &mpv) {
            eprintln!("Erreur : {err}");
            return 1;
        }
        cfg.selected = Some(path.clone());
        let _ = cfg.save();
        println!("Applique : {}", path.display());
    }

    if args.stop {
        Engine::default().stop_running();
        println!("Arrete.");
    }

    0
}

fn main() {
    let args = Args::parse();
    let has_action = !args.add.is_empty()
        || args.list
        || args.set.is_some()
        || args.random
        || args.apply_last
        || args.stop;

    let code = if has_action {
        run_cli(args)
    } else {
        gui::run();
        0
    };

    std::process::exit(code);
}
