use crate::config::Config;
use crate::engine::Engine;
use crate::media::{self, EXTENSIONS};
use crate::thumbnail::{self, ThumbnailRequest, ThumbnailResult};
use crate::tray::{TrayCommand, TrayController};
use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke, vec2};
use rand::RngExt;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

const BG: Color32 = Color32::from_rgb(17, 17, 24);
const CARD: Color32 = Color32::from_rgb(28, 28, 40);
const CARD_HOVER: Color32 = Color32::from_rgb(38, 38, 54);
const BORDER: Color32 = Color32::from_rgb(52, 52, 72);
const ACCENT: Color32 = crate::theme::ACCENT;
const VIDEO: Color32 = Color32::from_rgb(56, 189, 248);
const IMAGE: Color32 = Color32::from_rgb(74, 222, 128);
const MUTED: Color32 = Color32::from_rgb(148, 148, 172);
const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

enum Action {
    Apply(usize),
    Remove(usize),
}

enum ThumbnailState {
    Loading,
    Ready(egui::TextureHandle),
    Unavailable(String),
}

struct App {
    config: Config,
    engine: Engine,
    status: String,
    mpv_error: Option<String>,
    thumbnails: HashMap<PathBuf, ThumbnailState>,
    thumbnail_requests: Sender<ThumbnailRequest>,
    thumbnail_results: Receiver<ThumbnailResult>,
    tray: Option<TrayController>,
    tray_commands: Receiver<TrayCommand>,
    exit_requested: bool,
}

impl App {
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

    fn play_pause(&mut self) {
        match self.engine.is_running() {
            Ok(false) => match self.selected_index() {
                Some(i) => self.apply(i),
                None => self.status = "Bibliothèque vide".to_string(),
            },
            Ok(true) => match self.engine.toggle_pause() {
                Ok(()) => {
                    self.status = if self.engine.is_paused() {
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

    fn apply_selected(&mut self) {
        match self.selected_index() {
            Some(index) => self.apply(index),
            None => self.status = "Bibliothèque vide".to_string(),
        }
    }

    fn poll_tray_commands(&mut self, ctx: &egui::Context) {
        while let Ok(command) = self.tray_commands.try_recv() {
            match command {
                TrayCommand::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::ApplySelected => self.apply_selected(),
                TrayCommand::TogglePause => self.play_pause(),
                TrayCommand::Random => self.random(),
                TrayCommand::Stop => self.stop(),
                TrayCommand::Quit => match self.engine.stop_all() {
                    Ok(()) => {
                        self.status = "Lecture arrêtée".to_string();
                        self.exit_requested = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        self.status = error;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                },
            }
        }

        if self.tray.is_some()
            && !self.exit_requested
            && ctx.input(|input| input.viewport().close_requested())
        {
            self.status = "Fenêtre masquée dans la zone de notification".to_string();
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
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
        let mpv_error = Engine::validate_mpv(&config.mpv_path()).err();
        if let Some(err) = &mpv_error
            && status == "Prêt"
        {
            status = err.clone();
        }
        let mut engine = Engine::default();
        if mpv_error.is_none()
            && let Some(last) = config.selected.clone()
            && last.exists()
            && let Err(err) = engine.apply(&last, &config.mpv_path())
        {
            status = err;
        }
        let (thumbnail_requests, request_receiver) = mpsc::channel();
        let (result_sender, thumbnail_results) = mpsc::channel();
        if let Err(err) = thread::Builder::new()
            .name("livepaper-thumbnails".to_string())
            .spawn(move || thumbnail::run_worker(request_receiver, result_sender))
        {
            status = format!("{status} — Chargement des miniatures impossible : {err}");
        }
        let (tray_sender, tray_commands) = mpsc::channel();
        let tray = match TrayController::new(tray_sender, ctx.clone()) {
            Ok(tray) => Some(tray),
            Err(error) => {
                status = format!("{status} — Icône de zone de notification indisponible : {error}");
                None
            }
        };
        Self {
            config,
            engine,
            status,
            mpv_error,
            thumbnails: HashMap::new(),
            thumbnail_requests,
            thumbnail_results,
            tray,
            tray_commands,
            exit_requested: false,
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
            self.thumbnails.insert(result.path, state);
        }
        if self
            .thumbnails
            .values()
            .any(|state| matches!(state, ThumbnailState::Loading))
        {
            ctx.request_repaint_after(Duration::from_millis(100));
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
        let mut added = 0;
        for path in paths {
            if media::is_media(&path) && !self.config.library.contains(&path) {
                self.config.library.push(path);
                added += 1;
            }
        }
        self.save_config(format!("{added} fichier(s) ajouté(s)"));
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
            match self.engine.apply(&selected, &self.config.mpv_path()) {
                Ok(()) => self.save_config("Fond appliqué".to_string()),
                Err(err) => self.status = err,
            }
        } else {
            self.save_config("Chemin de mpv enregistré".to_string());
        }
    }

    fn apply(&mut self, index: usize) {
        let Some(path) = self.config.library.get(index).cloned() else {
            return;
        };
        match self.engine.apply(&path, &self.config.mpv_path()) {
            Ok(()) => {
                self.config.selected = Some(path);
                self.save_config("Fond appliqué".to_string());
            }
            Err(err) => self.status = err,
        }
    }

    fn remove(&mut self, index: usize) {
        if index < self.config.library.len() {
            let removed = self.config.library.remove(index);
            self.thumbnails.remove(&removed);
            if self.config.selected.as_ref() == Some(&removed) {
                self.config.selected = None;
            }
            self.save_config("Fond supprimé".to_string());
        }
    }

    fn random(&mut self) {
        let len = self.config.library.len();
        if len == 0 {
            self.status = "Bibliothèque vide".to_string();
            return;
        }
        let index = rand::rng().random_range(0..len);
        self.apply(index);
    }

    fn stop(&mut self) {
        self.status = match self.engine.stop_all() {
            Ok(()) => "Lecture arrêtée".to_string(),
            Err(err) => err,
        };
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

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_tray_commands(ctx);
        self.poll_thumbnails(ctx);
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

        let running = match self.engine.is_running() {
            Ok(running) => running,
            Err(err) => {
                self.status = err;
                true
            }
        };
        let paused = self.engine.is_paused();
        let mut want_toggle = false;
        let mut action: Option<Action> = None;
        let mut want_add = false;
        let mut want_choose_mpv = false;
        let mut want_random = false;
        let mut want_stop = false;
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
                                "{} fond(s) dans la bibliothèque",
                                self.config.library.len()
                            ))
                            .color(MUTED),
                        );
                    });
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
                        if self.config.library.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Glisse des vidéos ou des images ici")
                                        .size(16.0)
                                        .color(MUTED),
                                );
                            });
                        }

                        for (i, path) in self.config.library.iter().enumerate() {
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
                                                    action = Some(Action::Remove(i));
                                                }
                                                let label =
                                                    if active { "Actif" } else { "Appliquer" };
                                                if ui
                                                    .add_enabled(!active, egui::Button::new(label))
                                                    .clicked()
                                                {
                                                    action = Some(Action::Apply(i));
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
                    let add = egui::Button::new(
                        RichText::new("+  Ajouter")
                            .size(15.0)
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(ACCENT)
                    .min_size(vec2(140.0, 42.0));
                    if ui.add(add).clicked() {
                        want_add = true;
                    }
                    let toggle_label = if !running {
                        "Lecture"
                    } else if paused {
                        "Reprendre"
                    } else {
                        "Pause"
                    };
                    if ui
                        .add(egui::Button::new(toggle_label).min_size(vec2(120.0, 42.0)))
                        .clicked()
                    {
                        want_toggle = true;
                    }
                    if ui
                        .add(egui::Button::new("Aléatoire").min_size(vec2(120.0, 42.0)))
                        .clicked()
                    {
                        want_random = true;
                    }
                    if ui
                        .add_enabled(
                            running,
                            egui::Button::new("Arrêter").min_size(vec2(120.0, 42.0)),
                        )
                        .clicked()
                    {
                        want_stop = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&self.status).color(MUTED));
                    });
                });
            });

        for path in visible_paths_without_thumbnails {
            self.request_thumbnail(path);
        }
        match action {
            Some(Action::Apply(i)) => self.apply(i),
            Some(Action::Remove(i)) => self.remove(i),
            None => {}
        }
        if want_add {
            self.pick_files();
        }
        if want_choose_mpv {
            self.choose_mpv();
        }
        if want_random {
            self.random();
        }
        if want_stop {
            self.stop();
        }
        if want_toggle {
            self.play_pause();
        }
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

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LivePaper")
            .with_inner_size([780.0, 540.0])
            .with_min_inner_size([580.0, 380.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "LivePaper",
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
