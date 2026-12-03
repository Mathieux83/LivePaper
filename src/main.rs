mod autostart;
mod config;
mod engine;
mod gui;
mod media;
mod theme;
mod thumbnail;
mod tray;
mod workerw;

use clap::Parser;
use config::Config;
use engine::Engine;
use media::is_media;
use rand::seq::IndexedRandom;
use std::path::PathBuf;
use std::process::ExitCode;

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
fn free_console_for_gui() {
    use winapi::um::wincon::FreeConsole;

    // SAFETY: FreeConsole détache uniquement la console actuellement associée
    // à ce processus avant l'affichage de l'interface graphique.
    unsafe {
        let _ = FreeConsole();
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn collect(path: &std::path::Path) -> Vec<PathBuf> {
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

fn walkdir(dir: &std::path::Path) -> Vec<PathBuf> {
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
    if let Ok(index) = value.parse::<usize>()
        && index >= 1
        && index <= cfg.library.len()
    {
        return Some(cfg.library[index - 1].clone());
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
    let mut cfg = match Config::load() {
        Ok(config) => config,
        Err(err) => {
            eprintln!("Erreur : Impossible de lire la configuration : {err}");
            return 1;
        }
    };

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
        if let Err(err) = cfg.save() {
            eprintln!("Erreur : Impossible de sauvegarder la configuration : {err}");
            return 1;
        }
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
        if let Err(err) = engine.apply(&path, &mpv, cfg.display.as_deref(), &cfg.mpv_settings) {
            eprintln!("Erreur : {err}");
            return 1;
        }
        if let Err(err) = engine.detach() {
            eprintln!("Erreur : {err}");
            return 1;
        }
        cfg.selected = Some(path.clone());
        if let Err(err) = cfg.save() {
            eprintln!("Erreur : Impossible de sauvegarder la configuration : {err}");
            return 1;
        }
        println!("Applique : {}", path.display());
    }

    if args.stop {
        match Engine::stop_running() {
            Ok(()) => println!("Arrete."),
            Err(err) => {
                eprintln!("Erreur : {err}");
                return 1;
            }
        }
    }

    0
}

fn main() -> ExitCode {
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
        #[cfg(windows)]
        free_console_for_gui();
        gui::run();
        0
    };

    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    ExitCode::from(code as u8)
}

#[cfg(test)]
mod tests {
    use super::{collect, resolve_target};
    use crate::config::Config;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(label: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "livepaper-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn collect_accepts_supported_files_and_recurses_into_directories() {
        let root = temp_dir("collect");
        let nested = root.join("nested");
        fs::create_dir_all(&nested).expect("create nested directory");
        let video = root.join("clip.MP4");
        let image = nested.join("image.bmp");
        let ignored = nested.join("notes.txt");
        fs::write(&video, []).expect("create video fixture");
        fs::write(&image, []).expect("create image fixture");
        fs::write(&ignored, []).expect("create ignored fixture");

        assert_eq!(collect(&video), vec![video.clone()]);
        assert!(collect(&ignored).is_empty());

        let mut actual = collect(&root);
        actual.sort();
        let mut expected = vec![video, image];
        expected.sort();
        assert_eq!(actual, expected);

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn resolve_target_accepts_one_based_indices_names_and_existing_paths() {
        let root = temp_dir("resolve");
        fs::create_dir_all(&root).expect("create test directory");
        let direct = root.join("direct.mp4");
        fs::write(&direct, []).expect("create direct target");
        let first = PathBuf::from(r"library\first.jpg");
        let second = PathBuf::from(r"library\second.mp4");
        let config = Config {
            library: vec![first.clone(), second.clone()],
            ..Config::default()
        };

        assert_eq!(resolve_target(&config, "1"), Some(first));
        assert_eq!(resolve_target(&config, "second.mp4"), Some(second));
        assert_eq!(
            resolve_target(&config, direct.to_str().expect("direct path is Unicode")),
            Some(direct)
        );
        assert_eq!(resolve_target(&config, "0"), None);

        fs::remove_dir_all(root).expect("remove test directory");
    }
}
