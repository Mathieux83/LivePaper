use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MIN_FPS_LIMIT: u32 = 10;
pub const MAX_FPS_LIMIT: u32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    #[default]
    Automatic,
    Fill,
    Fit,
    Stretch,
}

impl FitMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatique",
            Self::Fill => "Remplir",
            Self::Fit => "Ajuster",
            Self::Stretch => "Étirer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WindowBehavior {
    #[default]
    Continue,
    Stop,
    Pause,
}

impl WindowBehavior {
    pub fn label(self) -> &'static str {
        match self {
            Self::Continue => "Continuer",
            Self::Stop => "Arrêter",
            Self::Pause => "Mettre en pause",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MpvSettings {
    pub audio_enabled: bool,
    pub volume: u8,
    pub fit_mode: FitMode,
    pub max_fps: Option<u32>,
    pub hwdec_enabled: bool,
}

impl Default for MpvSettings {
    fn default() -> Self {
        Self {
            audio_enabled: false,
            volume: 100,
            fit_mode: FitMode::Automatic,
            max_fps: None,
            hwdec_enabled: true,
        }
    }
}

impl MpvSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.volume > 100 {
            return Err("Le volume doit être compris entre 0 et 100 %".to_string());
        }
        if let Some(fps) = self.max_fps
            && !(MIN_FPS_LIMIT..=MAX_FPS_LIMIT).contains(&fps)
        {
            return Err(format!(
                "La limite de FPS doit être comprise entre {MIN_FPS_LIMIT} et {MAX_FPS_LIMIT}"
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub library: Vec<PathBuf>,
    pub selected: Option<PathBuf>,
    pub mpv: Option<PathBuf>,
    pub display: Option<String>,
    pub rotation_interval_minutes: Option<u32>,
    #[serde(default)]
    pub pause_on_fullscreen: bool,
    #[serde(default)]
    pub fullscreen_behavior: Option<WindowBehavior>,
    #[serde(default)]
    pub maximized_behavior: Option<WindowBehavior>,
    pub watched_folders: Vec<PathBuf>,
    pub mpv_settings: MpvSettings,
}

impl Config {
    pub fn fullscreen_behavior(&self) -> WindowBehavior {
        self.fullscreen_behavior
            .unwrap_or(if self.pause_on_fullscreen {
                WindowBehavior::Stop
            } else {
                WindowBehavior::Continue
            })
    }

    pub fn maximized_behavior(&self) -> WindowBehavior {
        self.maximized_behavior
            .unwrap_or(if self.pause_on_fullscreen {
                WindowBehavior::Pause
            } else {
                WindowBehavior::Continue
            })
    }

    pub fn path() -> PathBuf {
        app_data_dir().join("LivePaper").join("config.json")
    }

    pub fn state_path() -> PathBuf {
        app_data_dir().join("LivePaper").join("livepaper.pid")
    }

    pub fn load() -> Result<Self, std::io::Error> {
        let config_path = Self::path();
        let legacy_dir = app_data_dir().join("LocalWallpaper");
        migrate_file(&legacy_dir.join("config.json"), &config_path)?;
        migrate_file(&legacy_dir.join("livepaper.pid"), &Self::state_path())?;

        load_config_file(&config_path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        save_config_file(self, &Self::path())
    }

    pub fn mpv_path(&self) -> PathBuf {
        let candidate = self.mpv.clone().unwrap_or_else(|| PathBuf::from("mpv.exe"));
        if candidate.is_absolute() {
            candidate
        } else {
            exe_dir().join(candidate)
        }
    }
}

fn load_config_file(path: &Path) -> std::io::Result<Config> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(err) => return Err(err),
    };
    match serde_json::from_str(&text) {
        Ok(config) => Ok(config),
        Err(parse_error) => {
            let backup = backup_path(path);
            if let Err(backup_error) = backup_file(path) {
                return Err(std::io::Error::other(format!(
                    "Configuration invalide : {parse_error}; sauvegarde impossible : {backup_error}"
                )));
            }
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Configuration invalide : {parse_error}; copie conservée dans {}",
                    backup.display()
                ),
            ))
        }
    }
}

fn save_config_file(config: &Config, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(config).map_err(std::io::Error::other)?;
    if path.try_exists()? {
        backup_file(path)?;
    }
    std::fs::write(path, text)
}

fn backup_file(path: &Path) -> std::io::Result<()> {
    let backup = backup_path(path);
    std::fs::copy(path, backup)?;
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    let mut backup = path.as_os_str().to_os_string();
    backup.push(".bak");
    PathBuf::from(backup)
}

fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn migrate_file(legacy_path: &Path, new_path: &Path) -> std::io::Result<()> {
    if new_path.exists() || !legacy_path.exists() {
        return Ok(());
    }
    if let Some(parent) = new_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(legacy_path, new_path)?;
    Ok(())
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::{
        Config, FitMode, MAX_FPS_LIMIT, MIN_FPS_LIMIT, MpvSettings, WindowBehavior, backup_path,
        exe_dir, load_config_file, migrate_file, save_config_file,
    };
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn deserialization_defaults_missing_config_fields() {
        let config: Config = serde_json::from_str(
            r#"{"library":[],"selected":null,"mpv":null,"display":null,"rotation_interval_minutes":null}"#,
        )
        .expect("deserialize config without new mpv settings");

        assert!(config.library.is_empty());
        assert!(config.selected.is_none());
        assert!(config.mpv.is_none());
        assert!(config.display.is_none());
        assert!(config.rotation_interval_minutes.is_none());
        assert!(!config.pause_on_fullscreen);
        assert!(config.watched_folders.is_empty());
        assert_eq!(config.mpv_settings, MpvSettings::default());
        assert_eq!(config.fullscreen_behavior(), WindowBehavior::Continue);
        assert_eq!(config.maximized_behavior(), WindowBehavior::Continue);
    }

    #[test]
    fn legacy_fullscreen_setting_and_new_window_behaviors_are_preserved() {
        let legacy: Config = serde_json::from_str(r#"{"pause_on_fullscreen":true}"#)
            .expect("deserialize legacy fullscreen setting");
        assert_eq!(legacy.fullscreen_behavior(), WindowBehavior::Stop);
        assert_eq!(legacy.maximized_behavior(), WindowBehavior::Pause);

        let configured: Config = serde_json::from_str(
            r#"{"pause_on_fullscreen":true,"fullscreen_behavior":"continue","maximized_behavior":"stop"}"#,
        )
        .expect("deserialize window behaviors");
        assert_eq!(configured.fullscreen_behavior(), WindowBehavior::Continue);
        assert_eq!(configured.maximized_behavior(), WindowBehavior::Stop);
    }

    #[test]
    fn config_defaults_and_json_round_trip() {
        let defaults = Config::default();
        assert!(defaults.library.is_empty());
        assert!(defaults.selected.is_none());
        assert!(defaults.mpv.is_none());
        assert!(defaults.display.is_none());
        assert!(defaults.rotation_interval_minutes.is_none());
        assert!(!defaults.pause_on_fullscreen);
        assert_eq!(defaults.fullscreen_behavior(), WindowBehavior::Continue);
        assert_eq!(defaults.maximized_behavior(), WindowBehavior::Continue);
        assert!(defaults.watched_folders.is_empty());
        assert_eq!(defaults.mpv_settings, MpvSettings::default());

        let config = Config {
            library: vec![PathBuf::from(r"C:\Wallpapers\fond 1.jpg")],
            selected: Some(PathBuf::from(r"C:\Wallpapers\fond 1.jpg")),
            mpv: Some(PathBuf::from(r"tools\mpv.exe")),
            display: Some(r"\\.\DISPLAY2".to_string()),
            rotation_interval_minutes: Some(10),
            pause_on_fullscreen: true,
            fullscreen_behavior: Some(WindowBehavior::Pause),
            maximized_behavior: Some(WindowBehavior::Stop),
            watched_folders: vec![PathBuf::from(r"C:\Wallpapers")],
            mpv_settings: MpvSettings {
                audio_enabled: true,
                volume: 45,
                fit_mode: FitMode::Fill,
                max_fps: Some(30),
                hwdec_enabled: false,
            },
        };
        let serialized = serde_json::to_string(&config).expect("serialize config");
        let deserialized: Config = serde_json::from_str(&serialized).expect("deserialize config");

        assert_eq!(deserialized.library, config.library);
        assert_eq!(deserialized.selected, config.selected);
        assert_eq!(deserialized.mpv, config.mpv);
        assert_eq!(deserialized.display, config.display);
        assert_eq!(
            deserialized.rotation_interval_minutes,
            config.rotation_interval_minutes
        );
        assert_eq!(deserialized.pause_on_fullscreen, config.pause_on_fullscreen);
        assert_eq!(deserialized.fullscreen_behavior, config.fullscreen_behavior);
        assert_eq!(deserialized.maximized_behavior, config.maximized_behavior);
        assert_eq!(deserialized.watched_folders, config.watched_folders);
        assert_eq!(deserialized.mpv_settings, config.mpv_settings);
    }

    #[test]
    fn mpv_settings_validate_volume_and_fps_ranges() {
        let defaults = MpvSettings::default();
        assert!(defaults.validate().is_ok());

        assert!(
            MpvSettings {
                volume: 101,
                ..defaults.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            MpvSettings {
                max_fps: Some(MIN_FPS_LIMIT - 1),
                ..defaults.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            MpvSettings {
                max_fps: Some(MAX_FPS_LIMIT + 1),
                ..defaults
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn mpv_path_resolves_relative_and_preserves_absolute_paths() {
        let relative = Config {
            mpv: Some(PathBuf::from(r"tools\mpv.exe")),
            ..Config::default()
        };
        assert_eq!(relative.mpv_path(), exe_dir().join(r"tools\mpv.exe"));

        let absolute_path = std::env::temp_dir().join("mpv.exe");
        let absolute = Config {
            mpv: Some(absolute_path.clone()),
            ..Config::default()
        };
        assert_eq!(absolute.mpv_path(), absolute_path);
    }

    #[test]
    fn save_backs_up_the_existing_config_before_overwriting() {
        let dir =
            std::env::temp_dir().join(format!("livepaper-config-backup-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create test directory");
        let path = dir.join("config.json");
        let previous = r#"{"library":[],"selected":null,"mpv":null}"#;
        fs::write(&path, previous).expect("write previous config");

        save_config_file(&Config::default(), &path).expect("save config");

        assert_eq!(
            fs::read_to_string(backup_path(&path)).expect("read backup"),
            previous
        );
        assert!(
            serde_json::from_str::<Config>(
                &fs::read_to_string(&path).expect("read updated config")
            )
            .is_ok()
        );
        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[test]
    fn corrupt_config_is_preserved_in_backup_and_reported() {
        let dir =
            std::env::temp_dir().join(format!("livepaper-config-corrupt-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create test directory");
        let path = dir.join("config.json");
        let corrupt = "{ invalid json";
        fs::write(&path, corrupt).expect("write corrupt config");

        let error = load_config_file(&path).expect_err("corrupt config must be reported");

        assert_eq!(
            fs::read_to_string(backup_path(&path)).expect("read backup"),
            corrupt
        );
        assert_eq!(
            fs::read_to_string(&path).expect("read original config"),
            corrupt
        );
        assert!(error.to_string().contains("Configuration invalide"));
        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[test]
    fn migration_copies_legacy_file_without_removing_it() {
        let dir =
            std::env::temp_dir().join(format!("livepaper-config-migration-{}", std::process::id()));
        let legacy = dir.join("legacy").join("config.json");
        let current = dir.join("LivePaper").join("config.json");
        fs::create_dir_all(legacy.parent().expect("legacy parent")).expect("create legacy dir");
        fs::write(&legacy, r#"{"library":[]}"#).expect("write legacy config");

        migrate_file(&legacy, &current).expect("migrate config");

        assert_eq!(
            fs::read(&current).expect("read new config"),
            fs::read(&legacy).expect("read legacy config")
        );
        assert!(legacy.exists());
        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[test]
    fn migration_does_not_replace_existing_current_file() {
        let dir =
            std::env::temp_dir().join(format!("livepaper-config-existing-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create test dir");
        let legacy = dir.join("legacy.json");
        let current = dir.join("current.json");
        fs::write(&legacy, "legacy").expect("write legacy");
        fs::write(&current, "current").expect("write current");

        migrate_file(&legacy, &current).expect("migration should be skipped");

        assert_eq!(
            fs::read_to_string(&current).expect("read current"),
            "current"
        );
        fs::remove_dir_all(dir).expect("remove test directory");
    }
}
