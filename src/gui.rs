use crate::config::Config;
use crate::engine::Engine;
use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke, vec2};
use rand::RngExt;
use std::path::{Path, PathBuf};

const BG: Color32 = Color32::from_rgb(17, 17, 24);
const CARD: Color32 = Color32::from_rgb(28, 28, 40);
const CARD_HOVER: Color32 = Color32::from_rgb(38, 38, 54);
const BORDER: Color32 = Color32::from_rgb(52, 52, 72);
const ACCENT: Color32 = Color32::from_rgb(99, 102, 241);
const VIDEO: Color32 = Color32::from_rgb(56, 189, 248);
const IMAGE: Color32 = Color32::from_rgb(74, 222, 128);
const MUTED: Color32 = Color32::from_rgb(148, 148, 172);
const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

const EXTENSIONS: [&str; 11] = [
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "jpg", "jpeg", "png", "webp", "gif",
];

enum Action {
    Apply(usize),
    Remove(usize),
}

struct App {
    config: Config,
    engine: Engine,
    status: String,
}

impl App {
    fn play_pause(&mut self) {
        if !self.engine.is_running() {
            let index = self
                .config
                .selected
                .as_ref()
                .and_then(|s| self.config.library.iter().position(|p| p == s))
                .or(if self.config.library.is_empty() {
                    None
                } else {
                    Some(0)
                });
            match index {
                Some(i) => self.apply(i),
                None => self.status = "Bibliothèque vide".to_string(),
            }
        } else {
            match self.engine.toggle_pause() {
                Ok(()) => {
                    self.status = if self.engine.is_paused() {
                        "En pause".to_string()
                    } else {
                        "Lecture".to_string()
                    };
                }
                Err(err) => self.status = err,
            }
        }
    }

    fn new() -> Self {
        let config = Config::load();
        let mut engine = Engine::default();
        if let Some(last) = config.selected.clone() {
            if last.exists() {
                let _ = engine.apply(&last, &config.mpv_path());
            }
        }
        Self {
            config,
            engine,
            status: "Prêt".to_string(),
        }
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        for path in paths {
            let is_media = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            if is_media && !self.config.library.contains(&path) {
                self.config.library.push(path);
                added += 1;
            }
        }
        let _ = self.config.save();
        self.status = format!("{added} fichier(s) ajouté(s)");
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

    fn apply(&mut self, index: usize) {
        let Some(path) = self.config.library.get(index).cloned() else {
            return;
        };
        match self.engine.apply(&path, &self.config.mpv_path()) {
            Ok(()) => {
                self.config.selected = Some(path);
                let _ = self.config.save();
                self.status = "Fond appliqué".to_string();
            }
            Err(err) => self.status = err,
        }
    }

    fn remove(&mut self, index: usize) {
        if index < self.config.library.len() {
            let removed = self.config.library.remove(index);
            if self.config.selected.as_ref() == Some(&removed) {
                self.config.selected = None;
            }
            let _ = self.config.save();
            self.status = "Fond supprimé".to_string();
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
        self.engine.stop();
        self.status = "Lecture arrêtée".to_string();
    }
}

fn is_video(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "gif")
    )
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

        let running = self.engine.is_running();
        let paused = self.engine.is_paused();
        let mut want_toggle = false;
        let mut action: Option<Action> = None;
        let mut want_add = false;
        let mut want_random = false;
        let mut want_stop = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(20.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("LocalWallpaper").size(26.0).strong());
                        ui.label(
                            RichText::new(format!(
                                "{} fond(s) dans la bibliothèque",
                                self.config.library.len()
                            ))
                            .color(MUTED),
                        );
                    });
                });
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

                            egui::Frame::new()
                                .fill(CARD)
                                .stroke(stroke)
                                .corner_radius(12.0)
                                .inner_margin(14.0)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let add = egui::Button::new(
                                            RichText::new("+  Ajouter")
                                                .size(15.0)
                                                .color(Color32::WHITE)
                                                .strong(),
                                        )
                                        .fill(ACCENT)
                                        .min_size(vec2(130.0, 42.0));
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
                                            .add(
                                                egui::Button::new(toggle_label)
                                                    .min_size(vec2(110.0, 42.0)),
                                            )
                                            .clicked()
                                        {
                                            want_toggle = true;
                                        }

                                        if ui
                                            .add(
                                                egui::Button::new("Aléatoire")
                                                    .min_size(vec2(110.0, 42.0)),
                                            )
                                            .clicked()
                                        {
                                            want_random = true;
                                        }
                                        if ui
                                            .add_enabled(
                                                running,
                                                egui::Button::new("Arrêter")
                                                    .min_size(vec2(110.0, 42.0)),
                                            )
                                            .clicked()
                                        {
                                            want_stop = true;
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(RichText::new(&self.status).color(MUTED));
                                            },
                                        );
                                    });
                                });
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
                    if ui
                        .add(egui::Button::new("Aléatoire").min_size(vec2(120.0, 42.0)))
                        .clicked()
                    {
                        want_random = true;
                    }
                    if ui
                        .add(egui::Button::new("Arrêter").min_size(vec2(120.0, 42.0)))
                        .clicked()
                    {
                        want_stop = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&self.status).color(MUTED));
                    });
                });
            });

        match action {
            Some(Action::Apply(i)) => self.apply(i),
            Some(Action::Remove(i)) => self.remove(i),
            None => {}
        }
        if want_add {
            self.pick_files();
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

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LocalWallpaper")
            .with_inner_size([780.0, 540.0])
            .with_min_inner_size([580.0, 380.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "LocalWallpaper",
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );

    if let Err(err) = result {
        eprintln!("Erreur d'interface : {err}");
    }
}
