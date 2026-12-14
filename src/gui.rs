use crate::config::{Config, FitMode, MAX_FPS_LIMIT, MIN_FPS_LIMIT, MpvSettings, WindowBehavior};
use crate::engine::Engine;
use crate::library::{self, FolderScanResult, LibrarySort, MediaFilter};
use crate::media::{self, EXTENSIONS};
use crate::thumbnail::{self, ThumbnailRequest, ThumbnailResult};
use crate::tray::{TrayController, TrayUpdate};
use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke, vec2};
use rand::RngExt;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(17, 17, 24);
const CARD: Color32 = Color32::from_rgb(28, 28, 40);
const CARD_HOVER: Color32 = Color32::from_rgb(38, 38, 54);
const BORDER: Color32 = Color32::from_rgb(52, 52, 72);
const ACCENT: Color32 = crate::theme::ACCENT;
const VIDEO: Color32 = Color32::from_rgb(56, 189, 248);
const IMAGE: Color32 = Color32::from_rgb(74, 222, 128);
const MUTED: Color32 = Color32::from_rgb(148, 148, 172);
const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
const DEFAULT_ROTATION_INTERVAL_MINUTES: u32 = 5;
const MAX_ROTATION_INTERVAL_MINUTES: u32 = 1440;
const MAX_CACHED_THUMBNAILS: usize = 96;

enum Action {
    Apply(PathBuf),
    Remove(PathBuf),
}

enum ThumbnailState {
    Loading,
    Ready(egui::TextureHandle),
    Unavailable(String),
}

struct App {
    config: Config,
    settings_draft: MpvSettings,
    engine: Arc<Mutex<Engine>>,
    status: String,
    mpv_error: Option<String>,
    thumbnails: HashMap<PathBuf, ThumbnailState>,
    thumbnail_cache_order: VecDeque<PathBuf>,
    thumbnail_requests: Sender<ThumbnailRequest>,
    thumbnail_results: Receiver<ThumbnailResult>,
    watch_folder_requests: Option<Sender<Vec<PathBuf>>>,
    watch_results: Receiver<FolderScanResult>,
    displays: Vec<crate::workerw::DisplayInfo>,
    behavior: Arc<Mutex<crate::workerw::BehaviorConfig>>,
    search_query: String,
    media_filter: MediaFilter,
    library_sort: LibrarySort,
    watched_folders_open: bool,
    pending_removal: Option<PathBuf>,
    start_with_windows: bool,
    settings_open: bool,
    tray: Option<TrayController>,
    tray_updates: Receiver<TrayUpdate>,
    exit_requested: Arc<AtomicBool>,
    window_hidden: bool,
    hide_window_pending: bool,
    hide_window_deadline: Option<Instant>,
    hide_settling: bool,
    hide_settling_frames: u8,
    ui_hidden: Arc<AtomicBool>,
}

impl App {
    fn lock_engine(&self) -> Result<MutexGuard<'_, Engine>, String> {
        self.engine
            .lock()
            .map_err(|_| "Contrôle du moteur mpv indisponible".to_string())
    }

    fn engine_state(&self) -> Result<(bool, bool), String> {
        let mut engine = self.lock_engine()?;
        let running = engine.is_running()?;
        Ok((running, engine.is_paused()))
    }

    fn selected_index(&self) -> Option<usize> {
        self.config
            .selected
            .as_ref()
            .and_then(|selected| self.config.library.iter().position(|path| path == selected))
            .or(if self.config.library.is_empty() {
                None
            } else {
                Some(0)
            })
    }

    fn update_rotation_behavior(&mut self) -> Result<(), String> {
        let rotation = rotation_period(self.config.rotation_interval_minutes)?;
        let mut behavior = self
            .behavior
            .lock()
            .map_err(|_| "Contrôle des comportements indisponible".to_string())?;
        behavior.rotation = rotation;
        Ok(())
    }

    fn play_pause(&mut self) {
        match self
            .lock_engine()
            .and_then(|mut engine| engine.is_running())
        {
            Ok(false) => match self.selected_index() {
                Some(i) => self.apply_index(i),
                None => self.status = "Bibliothèque vide".to_string(),
            },
            Ok(true) => match self.lock_engine().and_then(|mut engine| {
                engine.toggle_pause()?;
                Ok(engine.is_paused())
            }) {
                Ok(paused) => {
                    self.status = if paused {
                        "En pause".to_string()
                    } else {
                        "Lecture".to_string()
                    }
                }
                Err(err) => self.status = err,
            },
            Err(err) => self.status = err,
        }
    }

    fn poll_tray_updates(&mut self, ctx: &egui::Context) {
        while let Ok(update) = self.tray_updates.try_recv() {
            crate::diag::bump(&crate::diag::TRAY_UPDATES_DRAINED);
            match update {
                TrayUpdate::ShowWindow => {
                    self.window_hidden = false;
                    self.hide_window_pending = false;
                    self.hide_window_deadline = None;
                    self.hide_settling = false;
                    self.hide_settling_frames = 0;
                    self.ui_hidden.store(false, Ordering::Release);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayUpdate::Status(status) => self.status = status,
                TrayUpdate::Selected(path) => {
                    self.config.selected = Some(path);
                    if let Err(err) = self.config.save() {
                        self.status = format!(
                            "Fond appliqué, mais sauvegarde de la configuration impossible : {err}"
                        );
                    }
                }
            }
        }

        if self.hide_window_pending
            && self
                .hide_window_deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.hide_window_pending = false;
            self.hide_window_deadline = None;
            self.thumbnails.clear();
            self.thumbnail_cache_order.clear();
            self.window_hidden = true;
            // Ne pas masquer tout de suite : si un repaint est encore en
            // attente, eframe passera la boucle winit en Poll à son
            // échéance, RedrawWindow ne livrera pas de WM_PAINT à une
            // fenêtre masquée, et le thread principal bouclera à vide
            // (P3-00). On laisse d'abord quelques frames de drainage
            // (fin de update) vider les demandes de repaint.
            self.hide_settling = true;
            self.hide_settling_frames = 0;
            // Un champ texte focalisé demande un repaint à chaque frame
            // (clignotement du curseur) et empêcherait le drainage.
            ctx.memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
        } else if self.tray.is_some()
            && !self.window_hidden
            && !self.hide_window_pending
            && !self.exit_requested.load(Ordering::Acquire)
            && ctx.input(|input| input.viewport().close_requested())
        {
            self.status = "Fenêtre masquée dans la zone de notification".to_string();
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ui_hidden.store(true, Ordering::Release);
            self.hide_window_pending = true;
            let delay = Duration::from_millis(250);
            self.hide_window_deadline = Some(Instant::now() + delay);
            ctx.request_repaint_after(delay);
        }
    }

    fn new(ctx: &egui::Context) -> Self {
        let (config, mut status) = match Config::load() {
            Ok(config) => (config, "Prêt".to_string()),
            Err(err) => (
                Config::default(),
                format!("Erreur de configuration : {err}"),
            ),
        };
        let (start_with_windows, startup_error) = match crate::autostart::is_enabled() {
            Ok(enabled) => (enabled, None),
            Err(error) => (false, Some(error)),
        };
        if let Some(error) = startup_error {
            status = format!("{status} — Démarrage Windows indisponible : {error}");
        }
        let rotation = match rotation_period(config.rotation_interval_minutes) {
            Ok(rotation) => rotation,
            Err(error) => {
                status = format!("{status} — {error}");
                None
            }
        };
        let ui_hidden = Arc::new(AtomicBool::new(false));
        let displays = match crate::workerw::available_displays() {
            Ok(displays) => displays,
            Err(error) => {
                status = format!("{status} — Écrans indisponibles : {error}");
                Vec::new()
            }
        };
        let mpv_error = Engine::validate_mpv(&config.mpv_path()).err();
        let settings_draft = config.mpv_settings.clone();
        if let Some(err) = &mpv_error
            && status == "Prêt"
        {
            status = err.clone();
        }
        let mut engine = Engine::default();
        if mpv_error.is_none()
            && let Some(last) = config.selected.clone()
            && last.exists()
            && let Err(err) = engine.apply(
                &last,
                &config.mpv_path(),
                config.display.as_deref(),
                &config.mpv_settings,
            )
        {
            status = err;
        }
        let (thumbnail_requests, request_receiver) = mpsc::channel();
        let (result_sender, thumbnail_results) = mpsc::channel();
        let thumbnail_ctx = ctx.clone();
        let thumbnail_hidden = ui_hidden.clone();
        if let Err(err) = thread::Builder::new()
            .name("livepaper-thumbnails".to_string())
            .spawn(move || {
                thumbnail::run_worker(request_receiver, result_sender, move || {
                    crate::diag::bump(&crate::diag::WAKE_THUMBNAIL);
                    repaint_if_visible(&thumbnail_ctx, &thumbnail_hidden);
                })
            })
        {
            status = format!("{status} — Chargement des miniatures impossible : {err}");
        }
        let watcher_ctx = ctx.clone();
        let watcher_hidden = ui_hidden.clone();
        let (watch_folder_requests, watch_results) =
            match library::start_folder_watcher(move || {
                crate::diag::bump(&crate::diag::WAKE_WATCHER);
                repaint_if_visible(&watcher_ctx, &watcher_hidden);
            }) {
                Ok((requests, results)) => {
                    if requests.send(config.watched_folders.clone()).is_err() {
                        status = format!("{status} — Surveillance des dossiers indisponible");
                    }
                    (Some(requests), results)
                }
                Err(error) => {
                    status = format!("{status} — Surveillance des dossiers indisponible : {error}");
                    let (_sender, results) = mpsc::channel();
                    (None, results)
                }
            };
        let engine = Arc::new(Mutex::new(engine));
        let exit_requested = Arc::new(AtomicBool::new(false));
        let (tray_update_sender, tray_updates) = mpsc::channel();
        let behavior = Arc::new(Mutex::new(crate::workerw::BehaviorConfig {
            fullscreen: config.fullscreen_behavior(),
            maximized: config.maximized_behavior(),
            background: config
                .selected
                .as_ref()
                .filter(|path| path.exists())
                .map(|path| crate::workerw::BackgroundSpec {
                    media: path.clone(),
                    mpv: config.mpv_path(),
                    display: config.display.clone(),
                    settings: config.mpv_settings.clone(),
                }),
            rotation,
            library: config.library.clone(),
        }));
        let behavior_ctx = ctx.clone();
        let behavior_hidden = ui_hidden.clone();
        crate::workerw::spawn_behavior_worker(
            engine.clone(),
            behavior.clone(),
            tray_update_sender.clone(),
            move || {
                crate::diag::bump(&crate::diag::WAKE_BEHAVIOUR);
                repaint_if_visible(&behavior_ctx, &behavior_hidden);
            },
        );
        crate::diag::spawn_logger(ui_hidden.clone());
        let tray = match TrayController::new(
            tray_update_sender,
            ctx.clone(),
            engine.clone(),
            exit_requested.clone(),
            ui_hidden.clone(),
        ) {
            Ok(tray) => Some(tray),
            Err(error) => {
                status = format!("{status} — Icône de zone de notification indisponible : {error}");
                None
            }
        };
        Self {
            config,
            settings_draft,
            engine,
            status,
            mpv_error,
            thumbnails: HashMap::new(),
            thumbnail_cache_order: VecDeque::new(),
            thumbnail_requests,
            thumbnail_results,
            watch_folder_requests,
            watch_results,
            displays,
            behavior,
            search_query: String::new(),
            media_filter: MediaFilter::All,
            library_sort: LibrarySort::NameAscending,
            watched_folders_open: false,
            pending_removal: None,
            start_with_windows,
            settings_open: false,
            tray,
            tray_updates,
            exit_requested,
            window_hidden: false,
            hide_window_pending: false,
            hide_window_deadline: None,
            hide_settling: false,
            hide_settling_frames: 0,
            ui_hidden,
        }
    }

    fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.thumbnail_results.try_recv() {
            if !self.config.library.contains(&result.path) {
                continue;
            }
            let state = match result.result {
                Ok(thumbnail) => {
                    let image =
                        egui::ColorImage::from_rgba_unmultiplied(thumbnail.size, &thumbnail.rgba);
                    let texture = ctx.load_texture(
                        format!("thumbnail:{}", result.path.display()),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    ThumbnailState::Ready(texture)
                }
                Err(error) => ThumbnailState::Unavailable(error),
            };
            if !matches!(state, ThumbnailState::Loading)
                && let Some(evicted) =
                    remember_thumbnail(&mut self.thumbnail_cache_order, result.path.clone())
            {
                self.thumbnails.remove(&evicted);
            }
            self.thumbnails.insert(result.path, state);
        }
    }

    fn request_thumbnail(&mut self, path: PathBuf) {
        self.thumbnails
            .insert(path.clone(), ThumbnailState::Loading);
        let request = ThumbnailRequest {
            path: path.clone(),
            mpv_path: self.config.mpv_path(),
        };
        if let Err(error) = self.thumbnail_requests.send(request) {
            self.thumbnails.insert(
                path,
                ThumbnailState::Unavailable(format!(
                    "Chargement de la miniature impossible : {error}"
                )),
            );
        }
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let added = self.insert_paths(paths);
        self.save_config(format!("{added} fichier(s) ajouté(s)"));
    }

    fn insert_paths(&mut self, paths: Vec<PathBuf>) -> usize {
        let mut added = 0;
        for path in paths {
            if media::is_media(&path) && !self.config.library.contains(&path) {
                self.config.library.push(path);
                added += 1;
            }
        }
        added
    }

    fn poll_watched_folders(&mut self) {
        while let Ok(scan) = self.watch_results.try_recv() {
            if !self.config.watched_folders.contains(&scan.folder) {
                continue;
            }
            match scan.result {
                Ok(paths) => {
                    let added = self.insert_paths(paths);
                    if added > 0 {
                        self.save_config(format!(
                            "{added} nouveau(x) média(s) ajouté(s) depuis {}",
                            scan.folder.display()
                        ));
                    }
                }
                Err(error) => self.status = error,
            }
        }
    }

    fn add_watched_folder(&mut self, folder: PathBuf) {
        if self.config.watched_folders.contains(&folder) {
            self.status = "Ce dossier est déjà surveillé".to_string();
            return;
        }
        self.config.watched_folders.push(folder.clone());
        self.save_config(format!(
            "Dossier ajouté à la surveillance : {}",
            folder.display()
        ));
        self.refresh_watched_folders();
    }

    fn remove_watched_folder(&mut self, folder: &PathBuf) {
        let previous_count = self.config.watched_folders.len();
        self.config.watched_folders.retain(|path| path != folder);
        if self.config.watched_folders.len() == previous_count {
            return;
        }
        self.save_config("Dossier retiré de la surveillance".to_string());
        self.refresh_watched_folders();
    }

    fn refresh_watched_folders(&mut self) {
        let Some(requests) = &self.watch_folder_requests else {
            self.status = "La surveillance des dossiers n'est pas disponible".to_string();
            return;
        };
        if requests.send(self.config.watched_folders.clone()).is_err() {
            self.status = "La surveillance des dossiers n'est plus disponible".to_string();
        }
    }

    fn save_config(&mut self, success_status: String) {
        self.status = match self.config.save() {
            Ok(()) => success_status,
            Err(err) => format!("{success_status}, mais sauvegarde impossible : {err}"),
        };
    }

    fn pick_files(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Choisir des fonds d'écran")
            .add_filter("Vidéos et images", &EXTENSIONS)
            .pick_files()
        {
            self.add_paths(files);
        }
    }

    fn pick_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choisir un dossier de médias à surveiller")
            .pick_folder()
        {
            self.add_watched_folder(folder);
        }
    }

    fn choose_mpv(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choisir mpv.exe")
            .add_filter("Exécutable", &["exe"])
            .pick_file()
        else {
            return;
        };

        if let Err(err) = Engine::validate_mpv(&path) {
            self.status = err.clone();
            self.mpv_error = Some(err);
            return;
        }

        self.config.mpv = Some(path);
        self.mpv_error = None;
        if let Some(selected) = self.config.selected.clone().filter(|path| path.exists()) {
            let mpv_path = self.config.mpv_path();
            let settings = self.config.mpv_settings.clone();
            match self.lock_engine().and_then(|mut engine| {
                engine.apply(
                    &selected,
                    &mpv_path,
                    self.config.display.as_deref(),
                    &settings,
                )
            }) {
                Ok(()) => {
                    self.save_config("Fond appliqué".to_string());
                }
                Err(err) => self.status = err,
            }
        } else {
            self.save_config("Chemin de mpv enregistré".to_string());
        }
    }

    fn apply(&mut self, path: PathBuf) {
        if !self.config.library.contains(&path) {
            self.status = "Ce fond n'est plus dans la bibliothèque".to_string();
            return;
        }

        let mpv_path = self.config.mpv_path();
        let settings = self.config.mpv_settings.clone();
        match self.lock_engine().and_then(|mut engine| {
            engine.apply(&path, &mpv_path, self.config.display.as_deref(), &settings)
        }) {
            Ok(()) => {
                self.config.selected = Some(path.clone());
                if let Ok(mut behavior) = self.behavior.lock() {
                    behavior.background = Some(crate::workerw::BackgroundSpec {
                        media: path.clone(),
                        mpv: mpv_path.clone(),
                        display: self.config.display.clone(),
                        settings: settings.clone(),
                    });
                }
                self.save_config("Fond appliqué".to_string());
            }
            Err(err) => self.status = err,
        }
    }

    fn apply_index(&mut self, index: usize) {
        let Some(path) = self.config.library.get(index).cloned() else {
            return;
        };
        self.apply(path);
    }

    fn remove(&mut self, path: &PathBuf) {
        let Some(index) = self.config.library.iter().position(|item| item == path) else {
            self.status = "Ce fond n'est plus dans la bibliothèque".to_string();
            return;
        };
        let removed = self.config.library.remove(index);
        self.thumbnails.remove(&removed);
        self.thumbnail_cache_order
            .retain(|cached| cached != &removed);
        if self.config.selected.as_ref() == Some(&removed) {
            self.config.selected = None;
        }
        self.save_config("Fond supprimé de la bibliothèque (fichier conservé)".to_string());
    }

    fn random(&mut self) {
        let len = self.config.library.len();
        if len == 0 {
            self.status = "Bibliothèque vide".to_string();
            return;
        }
        let index = rand::rng().random_range(0..len);
        self.apply_index(index);
    }

    fn stop(&mut self) {
        self.status = match self.lock_engine().and_then(|mut engine| engine.stop_all()) {
            Ok(()) => "Lecture arrêtée".to_string(),
            Err(err) => err,
        };
    }
}

fn rotation_period(minutes: Option<u32>) -> Result<Option<Duration>, String> {
    match minutes {
        None => Ok(None),
        Some(minutes) if (1..=MAX_ROTATION_INTERVAL_MINUTES).contains(&minutes) => {
            Ok(Some(Duration::from_secs(u64::from(minutes) * 60)))
        }
        Some(_) => Err(format!(
            "L'intervalle de rotation doit être compris entre 1 et {MAX_ROTATION_INTERVAL_MINUTES} minutes"
        )),
    }
}

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(6.0)
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color).strong());
        });
}

fn window_behavior_selector(ui: &mut egui::Ui, label: &str, behavior: &mut WindowBehavior) -> bool {
    let mut changed = false;
    egui::ComboBox::from_label(label)
        .selected_text(behavior.label())
        .show_ui(ui, |ui| {
            for option in [
                WindowBehavior::Continue,
                WindowBehavior::Stop,
                WindowBehavior::Pause,
            ] {
                changed |= ui
                    .selectable_value(behavior, option, option.label())
                    .changed();
            }
        });
    changed
}

fn remember_thumbnail(order: &mut VecDeque<PathBuf>, path: PathBuf) -> Option<PathBuf> {
    order.retain(|cached| cached != &path);
    order.push_back(path);
    if order.len() > MAX_CACHED_THUMBNAILS {
        order.pop_front()
    } else {
        None
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.selection.bg_fill = ACCENT;
    visuals.widgets.inactive.weak_bg_fill = CARD_HOVER;
    visuals.widgets.inactive.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = ACCENT.gamma_multiply(0.55);
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = 8.0.into();
    }

    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(16.0, 9.0);
        style.spacing.interact_size.y = 36.0;
    });
}

/// Nombre maximal de frames de drainage avant de masquer malgré tout.
const MAX_HIDE_SETTLING_FRAMES: u8 = 90;

/// Le masquage peut se terminer quand la frame courante n'a demandé aucun
/// repaint : son échéance de repaint part alors à l'infini et eframe ne
/// passera pas la boucle winit en Poll fenêtre masquée (P3-00). Le plafond
/// de frames évite de rester visible si des demandes persistent.
fn hide_settled(repaint_requested: bool, settling_frames: u8) -> bool {
    !repaint_requested || settling_frames >= MAX_HIDE_SETTLING_FRAMES
}

fn repaint_if_visible(ctx: &egui::Context, ui_hidden: &AtomicBool) {
    if !ui_hidden.load(Ordering::Acquire) {
        crate::diag::bump(&crate::diag::REPAINT_REQUESTED);
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::diag::bump(&crate::diag::UPDATE_CALLS);
        crate::diag::record_frame_start(ctx);
        crate::diag::WINDOW_HIDDEN.store(self.window_hidden, Ordering::Relaxed);
        crate::diag::HIDE_PENDING.store(
            self.hide_window_pending || self.hide_settling,
            Ordering::Relaxed,
        );
        crate::diag::WINDOW_MINIMIZED.store(
            ctx.input(|input| input.viewport().minimized.unwrap_or(false)),
            Ordering::Relaxed,
        );
        self.poll_tray_updates(ctx);
        if self.exit_requested.load(Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.poll_watched_folders();
        if self.window_hidden && !self.hide_settling && !self.exit_requested.load(Ordering::Acquire)
        {
            crate::diag::bump(&crate::diag::UPDATE_EARLY_RETURNS);
            crate::diag::record_frame_end(ctx);
            return;
        }
        // Pendant le drainage du masquage, ne pas traiter les miniatures :
        // chaque arrivée téléverse une texture et redemande un repaint,
        // ce qui empêcherait le drainage de se terminer (P3-00). Les
        // résultats attendent dans le canal jusqu'à la prochaine ouverture.
        if !self.hide_settling {
            self.poll_thumbnails(ctx);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }

        let (running, paused) = match self.engine_state() {
            Ok(state) => state,
            Err(err) => {
                self.status = err;
                (true, false)
            }
        };
        let shortcuts_enabled = !ctx.wants_keyboard_input()
            && !self.settings_open
            && !self.watched_folders_open
            && self.pending_removal.is_none();
        let (control, shift, key_f, key_o, key_space, key_r, key_s, key_enter) =
            ctx.input(|input| {
                (
                    input.modifiers.ctrl,
                    input.modifiers.shift,
                    input.key_pressed(egui::Key::F),
                    input.key_pressed(egui::Key::O),
                    input.key_pressed(egui::Key::Space),
                    input.key_pressed(egui::Key::R),
                    input.key_pressed(egui::Key::S),
                    input.key_pressed(egui::Key::Enter),
                )
            });
        let focus_search = control
            && key_f
            && !self.settings_open
            && !self.watched_folders_open
            && self.pending_removal.is_none();
        let visible_items = library::filtered_library(
            &self.config.library,
            &self.search_query,
            self.media_filter,
            self.library_sort,
        );
        let mut want_toggle = shortcuts_enabled && control && key_space;
        let mut action: Option<Action> = None;
        let mut want_add = shortcuts_enabled && control && key_o && !shift;
        let mut want_add_folder = shortcuts_enabled && control && shift && key_o;
        let mut want_choose_mpv = false;
        let mut want_random = shortcuts_enabled && control && key_r;
        let mut want_stop = shortcuts_enabled && control && key_s;
        let want_apply = shortcuts_enabled && control && key_enter;
        let mut selected_display = self.config.display.clone();
        let mut display_changed = false;
        let mut rotation_enabled = self.config.rotation_interval_minutes.is_some();
        let mut rotation_minutes = self
            .config
            .rotation_interval_minutes
            .unwrap_or(DEFAULT_ROTATION_INTERVAL_MINUTES)
            .clamp(1, MAX_ROTATION_INTERVAL_MINUTES);
        let mut rotation_changed = false;
        let mut fullscreen_behavior = self.config.fullscreen_behavior();
        let mut maximized_behavior = self.config.maximized_behavior();
        let mut window_behaviors_changed = false;
        let mut start_with_windows = self.start_with_windows;
        let mut autostart_changed = false;
        let mut settings_open = self.settings_open;
        let mut settings_draft = self.settings_draft.clone();
        let mut apply_mpv_settings = false;
        let mut search_query = self.search_query.clone();
        let mut media_filter = self.media_filter;
        let mut library_sort = self.library_sort;
        let mut watched_folders_open = self.watched_folders_open;
        let mut folder_to_remove = None;
        let mut confirm_removal = false;
        let mut cancel_removal = false;
        let mut visible_paths_without_thumbnails = Vec::new();
        let mut queued_thumbnail_paths = HashSet::new();

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(20.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("LivePaper").size(26.0).strong());
                        ui.label(
                            RichText::new(format!(
                                "{} fond(s) affiché(s) sur {}",
                                visible_items.len(),
                                self.config.library.len(),
                            ))
                            .color(MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Réglages mpv").clicked() {
                            settings_open = true;
                        }
                        autostart_changed = ui
                            .checkbox(&mut start_with_windows, "Lancer avec Windows")
                            .changed();
                    });
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_label("Écran cible")
                        .selected_text(
                            selected_display
                                .as_deref()
                                .and_then(|device| {
                                    self.displays
                                        .iter()
                                        .find(|display| display.device.eq_ignore_ascii_case(device))
                                })
                                .map(crate::workerw::DisplayInfo::label)
                                .unwrap_or_else(|| {
                                    if selected_display.is_some() {
                                        "Écran indisponible".to_string()
                                    } else {
                                        "Tous les écrans".to_string()
                                    }
                                }),
                        )
                        .show_ui(ui, |ui| {
                            display_changed |= ui
                                .selectable_value(&mut selected_display, None, "Tous les écrans")
                                .changed();
                            for display in &self.displays {
                                display_changed |= ui
                                    .selectable_value(
                                        &mut selected_display,
                                        Some(display.device.clone()),
                                        display.label(),
                                    )
                                    .changed();
                            }
                        });
                    rotation_changed |= ui
                        .checkbox(&mut rotation_enabled, "Rotation automatique")
                        .changed();
                    if rotation_enabled {
                        rotation_changed |= ui
                            .add(
                                egui::DragValue::new(&mut rotation_minutes)
                                    .range(1..=MAX_ROTATION_INTERVAL_MINUTES)
                                    .suffix(" min"),
                            )
                            .changed();
                    }
                });
                ui.horizontal(|ui| {
                    let search_response = ui.add(
                        egui::TextEdit::singleline(&mut search_query)
                            .desired_width(160.0)
                            .hint_text("Rechercher (Ctrl+F)"),
                    );
                    if focus_search {
                        search_response.request_focus();
                    }
                    egui::ComboBox::from_id_salt("library-media-filter")
                        .selected_text(media_filter.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut media_filter,
                                MediaFilter::All,
                                MediaFilter::All.label(),
                            );
                            ui.selectable_value(
                                &mut media_filter,
                                MediaFilter::Videos,
                                MediaFilter::Videos.label(),
                            );
                            ui.selectable_value(
                                &mut media_filter,
                                MediaFilter::Images,
                                MediaFilter::Images.label(),
                            );
                        });
                    egui::ComboBox::from_id_salt("library-sort")
                        .selected_text(library_sort.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut library_sort,
                                LibrarySort::NameAscending,
                                LibrarySort::NameAscending.label(),
                            );
                            ui.selectable_value(
                                &mut library_sort,
                                LibrarySort::NameDescending,
                                LibrarySort::NameDescending.label(),
                            );
                            ui.selectable_value(
                                &mut library_sort,
                                LibrarySort::RecentlyAdded,
                                LibrarySort::RecentlyAdded.label(),
                            );
                        });
                    if ui
                        .button(format!("Dossiers ({})", self.config.watched_folders.len()))
                        .clicked()
                    {
                        watched_folders_open = true;
                    }
                });
                if let Some(err) = &self.mpv_error {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(err).color(DANGER));
                        if ui.button("Choisir mpv.exe").clicked() {
                            want_choose_mpv = true;
                        }
                        ui.hyperlink_to("Télécharger mpv officiel", "https://mpv.io/installation/");
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(8.0);

                let list_height = (ui.available_height() - 76.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if visible_items.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(if self.config.library.is_empty() {
                                        "Glisse des vidéos ou des images ici"
                                    } else {
                                        "Aucun fond ne correspond à la recherche ou au filtre"
                                    })
                                    .size(16.0)
                                    .color(MUTED),
                                );
                            });
                        }

                        for index in &visible_items {
                            let path = &self.config.library[*index];
                            let active = running && self.config.selected.as_ref() == Some(path);
                            let stroke = if active {
                                Stroke::new(1.5_f32, ACCENT)
                            } else {
                                Stroke::new(1.0_f32, BORDER)
                            };
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("?")
                                .to_string();
                            let folder = path
                                .parent()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();

                            let card = egui::Frame::new()
                                .fill(CARD)
                                .stroke(stroke)
                                .corner_radius(12.0)
                                .inner_margin(14.0)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        show_thumbnail(ui, self.thumbnails.get(path));
                                        if media::is_video(path) {
                                            badge(ui, "VIDÉO", VIDEO);
                                        } else {
                                            badge(ui, "IMAGE", IMAGE);
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(name).size(15.0).strong());
                                            ui.label(RichText::new(folder).size(11.0).color(MUTED));
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let remove = egui::Button::new(
                                                    RichText::new("Supprimer").color(DANGER),
                                                );
                                                if ui.add(remove).clicked() {
                                                    action = Some(Action::Remove(path.clone()));
                                                }
                                                let label =
                                                    if active { "Actif" } else { "Appliquer" };
                                                if ui
                                                    .add_enabled(!active, egui::Button::new(label))
                                                    .on_hover_text(
                                                        "Ctrl+Entrée applique le fond sélectionné.",
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(Action::Apply(path.clone()));
                                                }
                                            },
                                        );
                                    });
                                });
                            if ui.is_rect_visible(card.response.rect)
                                && !self.thumbnails.contains_key(path)
                                && queued_thumbnail_paths.insert(path.clone())
                            {
                                visible_paths_without_thumbnails.push(path.clone());
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.menu_button(
                        RichText::new("+  Ajouter")
                            .size(15.0)
                            .color(Color32::WHITE)
                            .strong(),
                        |ui| {
                            if ui.button("Fichiers…").clicked() {
                                want_add = true;
                                ui.close();
                            }
                            if ui.button("Dossier surveillé…").clicked() {
                                want_add_folder = true;
                                ui.close();
                            }
                        },
                    )
                    .response
                    .on_hover_text("Ctrl+O : fichiers · Ctrl+Maj+O : dossier surveillé");
                    let toggle_label = if !running {
                        "Lecture"
                    } else if paused {
                        "Reprendre"
                    } else {
                        "Pause"
                    };
                    if ui
                        .add(egui::Button::new(toggle_label).min_size(vec2(120.0, 42.0)))
                        .on_hover_text("Ctrl+Espace")
                        .clicked()
                    {
                        want_toggle = true;
                    }
                    if ui
                        .add(egui::Button::new("Aléatoire").min_size(vec2(120.0, 42.0)))
                        .on_hover_text("Ctrl+R")
                        .clicked()
                    {
                        want_random = true;
                    }
                    if ui
                        .add_enabled(
                            running,
                            egui::Button::new("Arrêter").min_size(vec2(120.0, 42.0)),
                        )
                        .on_hover_text("Ctrl+S")
                        .clicked()
                    {
                        want_stop = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&self.status).color(MUTED));
                    });
                });
            });

        if watched_folders_open {
            egui::Window::new("Dossiers surveillés")
                .open(&mut watched_folders_open)
                .resizable(true)
                .show(ctx, |ui| {
                    if self.config.watched_folders.is_empty() {
                        ui.label("Aucun dossier surveillé.");
                    }
                    for folder in &self.config.watched_folders {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(folder.display().to_string());
                            if ui.button("Retirer").clicked() {
                                folder_to_remove = Some(folder.clone());
                            }
                        });
                    }
                });
        }
        self.watched_folders_open = watched_folders_open;
        if let Some(path) = self.pending_removal.as_ref() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("ce fond");
            let mut confirmation_open = true;
            egui::Window::new("Confirmer la suppression")
                .collapsible(false)
                .resizable(false)
                .open(&mut confirmation_open)
                .show(ctx, |ui| {
                    ui.label(format!("Retirer « {name} » de la bibliothèque ?"));
                    ui.label("Le fichier original ne sera pas supprimé.");
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Supprimer").color(DANGER))
                            .clicked()
                        {
                            confirm_removal = true;
                        }
                        if ui.button("Annuler").clicked() {
                            cancel_removal = true;
                        }
                    });
                });
            cancel_removal |= !confirmation_open;
        }
        if cancel_removal {
            self.pending_removal = None;
        } else if confirm_removal && let Some(path) = self.pending_removal.take() {
            self.remove(&path);
        }
        self.search_query = search_query;
        self.media_filter = media_filter;
        self.library_sort = library_sort;

        if settings_open {
            egui::Window::new("Réglages mpv")
                .open(&mut settings_open)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.heading("Comportement des fenêtres");
                    window_behaviors_changed |= window_behavior_selector(
                        ui,
                        "Application en plein écran",
                        &mut fullscreen_behavior,
                    );
                    window_behaviors_changed |= window_behavior_selector(
                        ui,
                        "Application maximisée",
                        &mut maximized_behavior,
                    );
                    ui.separator();
                    ui.checkbox(&mut settings_draft.audio_enabled, "Lire l'audio");
                    let mut volume = settings_draft.volume.min(100);
                    ui.add_enabled_ui(settings_draft.audio_enabled, |ui| {
                        ui.add(
                            egui::Slider::new(&mut volume, 0..=100)
                                .text("Volume")
                                .suffix(" %"),
                        );
                    });
                    settings_draft.volume = volume;

                    egui::ComboBox::from_label("Mode d'ajustement")
                        .selected_text(settings_draft.fit_mode.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings_draft.fit_mode,
                                FitMode::Automatic,
                                "Automatique",
                            );
                            ui.selectable_value(
                                &mut settings_draft.fit_mode,
                                FitMode::Fill,
                                "Remplir",
                            );
                            ui.selectable_value(
                                &mut settings_draft.fit_mode,
                                FitMode::Fit,
                                "Ajuster",
                            );
                            ui.selectable_value(
                                &mut settings_draft.fit_mode,
                                FitMode::Stretch,
                                "Étirer",
                            );
                        });

                    let mut limit_fps = settings_draft.max_fps.is_some();
                    let mut max_fps = settings_draft
                        .max_fps
                        .unwrap_or(30)
                        .clamp(MIN_FPS_LIMIT, MAX_FPS_LIMIT);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut limit_fps, "Limiter les FPS");
                        if limit_fps {
                            ui.add(
                                egui::DragValue::new(&mut max_fps)
                                    .range(MIN_FPS_LIMIT..=MAX_FPS_LIMIT)
                                    .suffix(" FPS"),
                            );
                        }
                    });
                    settings_draft.max_fps = limit_fps.then_some(max_fps);
                    ui.checkbox(
                        &mut settings_draft.hwdec_enabled,
                        "Décodage matériel automatique",
                    );

                    ui.separator();
                    ui.label(
                        RichText::new(format!("mpv : {}", self.config.mpv_path().display()))
                            .size(11.0)
                            .color(MUTED),
                    );
                    if ui.button("Choisir mpv.exe").clicked() {
                        want_choose_mpv = true;
                    }
                    if ui.button("Enregistrer et appliquer").clicked() {
                        apply_mpv_settings = true;
                    }
                });
        }
        self.settings_open = settings_open;
        if let Some(folder) = folder_to_remove {
            self.remove_watched_folder(&folder);
        }

        if autostart_changed {
            match crate::autostart::set_enabled(start_with_windows) {
                Ok(()) => {
                    self.start_with_windows = start_with_windows;
                    self.status = if start_with_windows {
                        "Démarrage avec Windows activé".to_string()
                    } else {
                        "Démarrage avec Windows désactivé".to_string()
                    };
                }
                Err(error) => {
                    self.status = format!("Modification du démarrage Windows impossible : {error}");
                }
            }
        }
        self.settings_draft = settings_draft;
        if apply_mpv_settings {
            self.config.mpv_settings = self.settings_draft.clone();
            match self.config.mpv_settings.validate() {
                Err(error) => self.status = error,
                Ok(()) if running => match self.selected_index() {
                    Some(index) => self.apply_index(index),
                    None => self.save_config("Réglages mpv enregistrés".to_string()),
                },
                Ok(()) => self.save_config("Réglages mpv enregistrés".to_string()),
            }
        }
        if display_changed {
            self.config.display = selected_display;
            if running {
                if let Some(index) = self.selected_index() {
                    self.apply_index(index);
                } else {
                    self.save_config("Écran cible enregistré".to_string());
                }
            } else {
                self.save_config("Écran cible enregistré".to_string());
            }
        }
        if rotation_changed {
            self.config.rotation_interval_minutes = rotation_enabled.then_some(rotation_minutes);
            match self.update_rotation_behavior() {
                Ok(()) => self.save_config(match self.config.rotation_interval_minutes {
                    Some(minutes) => {
                        format!("Rotation automatique activée : toutes les {minutes} min")
                    }
                    None => "Rotation automatique désactivée".to_string(),
                }),
                Err(error) => self.status = error,
            }
        }
        if window_behaviors_changed {
            self.config.fullscreen_behavior = Some(fullscreen_behavior);
            self.config.maximized_behavior = Some(maximized_behavior);
            self.save_config("Comportements des fenêtres enregistrés".to_string());
            if let Ok(mut behavior) = self.behavior.lock() {
                behavior.fullscreen = self.config.fullscreen_behavior();
                behavior.maximized = self.config.maximized_behavior();
                behavior.library = self.config.library.clone();
            }
        }

        for path in visible_paths_without_thumbnails {
            self.request_thumbnail(path);
        }
        match action {
            Some(Action::Apply(path)) => self.apply(path),
            Some(Action::Remove(path)) => self.pending_removal = Some(path),
            None => {}
        }
        if want_add {
            self.pick_files();
        }
        if want_add_folder {
            self.pick_folder();
        }
        if want_choose_mpv {
            self.choose_mpv();
        }
        if want_random {
            self.random();
        }
        if want_apply {
            if let Some(path) = self
                .config
                .selected
                .clone()
                .filter(|path| self.config.library.contains(path))
            {
                self.apply(path);
            } else {
                self.status = "Aucun fond sélectionné à appliquer".to_string();
            }
        }
        if want_stop {
            self.stop();
        }
        if want_toggle {
            self.play_pause();
        }
        if self.hide_settling {
            // Drainage du masquage (P3-00) : l'UI continue de se dessiner
            // pour laisser les demandes de repaint (survol, curseur…)
            // retomber, puis on masque sur une frame sans demande, dont
            // l'échéance de repaint part à l'infini.
            self.hide_settling_frames = self.hide_settling_frames.saturating_add(1);
            if hide_settled(ctx.has_requested_repaint(), self.hide_settling_frames) {
                self.hide_settling = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        crate::diag::record_frame_end(ctx);
    }
}

fn show_thumbnail(ui: &mut egui::Ui, state: Option<&ThumbnailState>) {
    let size = vec2(96.0, 54.0);
    ui.allocate_ui_with_layout(
        size,
        Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| match state {
            Some(ThumbnailState::Ready(texture)) => {
                ui.add(egui::Image::new(texture).max_size(size));
            }
            Some(ThumbnailState::Unavailable(error)) => {
                ui.label(RichText::new("Aperçu indisponible").size(10.0).color(MUTED))
                    .on_hover_text(error);
            }
            Some(ThumbnailState::Loading) | None => {
                ui.label(RichText::new("Chargement…").size(10.0).color(MUTED));
            }
        },
    );
}

fn window_icon_from_bytes(bytes: &[u8]) -> Result<egui::IconData, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|error| format!("icône de l'application illisible : {error}"))?
        .to_rgba8();
    let (width, height) = image.dimensions();
    Ok(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn load_window_icon() -> Option<egui::IconData> {
    match window_icon_from_bytes(include_bytes!("../assets/icon.png")) {
        Ok(icon) => Some(icon),
        Err(error) => {
            eprintln!("{error} — démarrage sans icône de fenêtre");
            None
        }
    }
}

pub fn run() {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LivePaper")
        .with_inner_size([780.0, 540.0])
        .with_min_inner_size([580.0, 380.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let result = eframe::run_native(
        crate::workerw::APP_WINDOW_TITLE,
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    );

    if let Err(err) = result {
        eprintln!("Erreur d'interface : {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_CACHED_THUMBNAILS, MAX_HIDE_SETTLING_FRAMES, MAX_ROTATION_INTERVAL_MINUTES,
        hide_settled, remember_thumbnail, rotation_period, window_icon_from_bytes,
    };
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn hide_waits_for_repaint_drain_before_hiding() {
        // Une frame sans demande de repaint termine le drainage tout de suite.
        assert!(hide_settled(false, 1));
        // Tant qu'un repaint est demandé, on continue de drainer…
        assert!(!hide_settled(true, 1));
        assert!(!hide_settled(true, MAX_HIDE_SETTLING_FRAMES - 1));
        // …mais le plafond de frames force le masquage.
        assert!(hide_settled(true, MAX_HIDE_SETTLING_FRAMES));
    }

    #[test]
    fn rotation_interval_is_optional_and_bounded() {
        assert_eq!(rotation_period(None).expect("disabled interval"), None);
        assert_eq!(
            rotation_period(Some(1)).expect("minimum interval"),
            Some(Duration::from_secs(60))
        );
        assert!(
            rotation_period(Some(MAX_ROTATION_INTERVAL_MINUTES))
                .expect("maximum interval")
                .is_some()
        );
        assert!(rotation_period(Some(0)).is_err());
        assert!(rotation_period(Some(MAX_ROTATION_INTERVAL_MINUTES + 1)).is_err());
    }

    #[test]
    fn window_icon_decoding_accepts_the_embedded_icon_and_rejects_garbage() {
        let icon = window_icon_from_bytes(include_bytes!("../assets/icon.png"))
            .expect("embedded icon should decode");
        assert!(icon.width > 0);
        assert!(icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);

        assert!(window_icon_from_bytes(b"pas une image").is_err());
    }

    #[test]
    fn thumbnail_cache_keeps_only_the_last_96_entries() {
        let mut order = VecDeque::new();
        for index in 0..MAX_CACHED_THUMBNAILS {
            assert_eq!(
                remember_thumbnail(&mut order, PathBuf::from(format!("{index}.png"))),
                None
            );
        }

        assert_eq!(
            remember_thumbnail(&mut order, PathBuf::from("new.png")),
            Some(PathBuf::from("0.png"))
        );
        assert_eq!(order.len(), MAX_CACHED_THUMBNAILS);
        assert_eq!(order.front(), Some(&PathBuf::from("1.png")));
    }
}
