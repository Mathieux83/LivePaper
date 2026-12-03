use crate::config::Config;
use crate::engine::Engine;
use eframe::egui;
use rand::seq::IndexedRandom;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    ApplySelected,
    TogglePause,
    Random,
    Stop,
    Quit,
}

pub enum TrayUpdate {
    ShowWindow,
    Status(String),
    Selected(PathBuf),
}

type MenuEventHandler = Arc<dyn Fn(MenuEvent) + Send + Sync>;

pub struct TrayController {
    _icon: TrayIcon,
    previous_menu_handler: Option<MenuEventHandler>,
    command_thread: Option<JoinHandle<()>>,
}

impl TrayController {
    pub fn new(
        updates: mpsc::Sender<TrayUpdate>,
        ctx: egui::Context,
        engine: Arc<Mutex<Engine>>,
        exit_requested: Arc<AtomicBool>,
        ui_hidden: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let show = MenuItem::with_id("livepaper-show", "Ouvrir LivePaper", true, None);
        let apply = MenuItem::with_id("livepaper-apply", "Appliquer le fond actuel", true, None);
        let pause = MenuItem::with_id("livepaper-pause", "Lecture / pause", true, None);
        let random = MenuItem::with_id("livepaper-random", "Fond aléatoire", true, None);
        let stop = MenuItem::with_id("livepaper-stop", "Arrêter le fond", true, None);
        let separator = PredefinedMenuItem::separator();
        let quit = MenuItem::with_id("livepaper-quit", "Quitter et arrêter le fond", true, None);
        let menu = Menu::with_items(&[&show, &apply, &pause, &random, &stop, &separator, &quit])
            .map_err(|err| {
                format!("Création du menu de zone de notification impossible : {err}")
            })?;

        let icon =
            tray_icon().map_err(|err| format!("Icône de zone de notification invalide : {err}"))?;
        let tray_icon = TrayIconBuilder::new()
            .with_tooltip("LivePaper")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(icon)
            .build()
            .map_err(|err| {
                format!("Création de l'icône de zone de notification impossible : {err}")
            })?;

        let actions = [
            (show.id().clone(), TrayCommand::ShowWindow),
            (apply.id().clone(), TrayCommand::ApplySelected),
            (pause.id().clone(), TrayCommand::TogglePause),
            (random.id().clone(), TrayCommand::Random),
            (stop.id().clone(), TrayCommand::Stop),
            (quit.id().clone(), TrayCommand::Quit),
        ];
        let (command_sender, command_receiver) = mpsc::channel();
        let worker_updates = updates.clone();
        let worker_ctx = ctx.clone();
        let worker_engine = engine.clone();
        let worker_exit_requested = exit_requested.clone();
        let worker_ui_hidden = ui_hidden.clone();
        let command_thread = match thread::Builder::new()
            .name("livepaper-tray-commands".to_string())
            .spawn(move || {
                while let Ok(command) = command_receiver.recv() {
                    handle_command(
                        command,
                        &worker_engine,
                        &worker_updates,
                        &worker_ctx,
                        &worker_exit_requested,
                    );
                    if !worker_ui_hidden.load(Ordering::Acquire) {
                        worker_ctx.request_repaint();
                    }
                }
            }) {
            Ok(thread) => thread,
            Err(err) => return Err(format!("Démarrage du contrôle du tray impossible : {err}")),
        };

        let previous_menu_handler = MenuEvent::set_event_handler(None);
        let fallback_handler = previous_menu_handler.clone();
        let menu_ctx = ctx.clone();
        let menu_updates = updates.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            if let Some(command) = command_for_id(&event.id, &actions) {
                if command == TrayCommand::ShowWindow {
                    show_window(&menu_ctx, &menu_updates);
                } else if let Err(err) = command_sender.send(command) {
                    eprintln!("Transmission d'une commande du tray impossible : {err}");
                }
            } else if let Some(handler) = &fallback_handler {
                handler(event);
            }
        })));

        TrayIconEvent::set_event_handler(Some({
            let click_ctx = ctx.clone();
            let click_updates = updates.clone();
            move |event| {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                ) {
                    show_window(&click_ctx, &click_updates);
                }
            }
        }));

        Ok(Self {
            _icon: tray_icon,
            previous_menu_handler,
            command_thread: Some(command_thread),
        })
    }
}

fn show_window(ctx: &egui::Context, updates: &mpsc::Sender<TrayUpdate>) {
    if !crate::workerw::show_main_window() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    send_update(updates, TrayUpdate::ShowWindow);
    ctx.request_repaint();
}

fn handle_command(
    command: TrayCommand,
    engine: &Mutex<Engine>,
    updates: &mpsc::Sender<TrayUpdate>,
    ctx: &egui::Context,
    exit_requested: &AtomicBool,
) {
    match command {
        TrayCommand::ShowWindow => show_window(ctx, updates),
        TrayCommand::ApplySelected => match Config::load() {
            Ok(mut config) => {
                if let Some(path) = selected_path(&config) {
                    apply_path(&mut config, path, engine, updates);
                } else {
                    send_update(updates, TrayUpdate::Status("Bibliothèque vide".to_string()));
                }
            }
            Err(err) => send_update(
                updates,
                TrayUpdate::Status(format!("Erreur de configuration : {err}")),
            ),
        },
        TrayCommand::TogglePause => toggle_pause(engine, updates),
        TrayCommand::Random => match Config::load() {
            Ok(mut config) => {
                if let Some(path) = config.library.choose(&mut rand::rng()).cloned() {
                    apply_path(&mut config, path, engine, updates);
                } else {
                    send_update(updates, TrayUpdate::Status("Bibliothèque vide".to_string()));
                }
            }
            Err(err) => send_update(
                updates,
                TrayUpdate::Status(format!("Erreur de configuration : {err}")),
            ),
        },
        TrayCommand::Stop => match engine.lock() {
            Ok(mut engine) => match engine.stop_all() {
                Ok(()) => send_update(updates, TrayUpdate::Status("Lecture arrêtée".to_string())),
                Err(err) => send_update(updates, TrayUpdate::Status(err)),
            },
            Err(_) => send_update(
                updates,
                TrayUpdate::Status("Contrôle du moteur mpv indisponible".to_string()),
            ),
        },
        TrayCommand::Quit => match engine.lock() {
            Ok(mut engine) => match engine.stop_all() {
                Ok(()) => {
                    exit_requested.store(true, Ordering::Release);
                    let _ = thread::Builder::new()
                        .name("livepaper-exit-watchdog".to_string())
                        .spawn(|| {
                            thread::sleep(Duration::from_secs(2));
                            std::process::exit(0);
                        });
                    if !crate::workerw::wake_main_window() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx.request_repaint();
                }
                Err(err) => {
                    send_update(updates, TrayUpdate::Status(err));
                    show_window(ctx, updates);
                }
            },
            Err(_) => {
                send_update(
                    updates,
                    TrayUpdate::Status("Contrôle du moteur mpv indisponible".to_string()),
                );
                show_window(ctx, updates);
            }
        },
    }
}

fn toggle_pause(engine: &Mutex<Engine>, updates: &mpsc::Sender<TrayUpdate>) {
    let result = engine
        .lock()
        .map_err(|_| "Contrôle du moteur mpv indisponible".to_string())
        .and_then(|mut engine| match engine.is_running()? {
            true => {
                engine.toggle_pause()?;
                Ok(Some(if engine.is_paused() {
                    "En pause"
                } else {
                    "Lecture"
                }))
            }
            false => Ok(None),
        });

    match result {
        Ok(Some(status)) => send_update(updates, TrayUpdate::Status(status.to_string())),
        Ok(None) => match Config::load() {
            Ok(mut config) => {
                if let Some(path) = selected_path(&config) {
                    apply_path(&mut config, path, engine, updates);
                } else {
                    send_update(updates, TrayUpdate::Status("Bibliothèque vide".to_string()));
                }
            }
            Err(err) => send_update(
                updates,
                TrayUpdate::Status(format!("Erreur de configuration : {err}")),
            ),
        },
        Err(err) => send_update(updates, TrayUpdate::Status(err)),
    }
}

fn selected_path(config: &Config) -> Option<PathBuf> {
    config
        .selected
        .as_ref()
        .filter(|selected| config.library.contains(selected))
        .cloned()
        .or_else(|| config.library.first().cloned())
}

fn apply_path(
    config: &mut Config,
    path: PathBuf,
    engine: &Mutex<Engine>,
    updates: &mpsc::Sender<TrayUpdate>,
) {
    let mpv_path = config.mpv_path();
    let result = engine
        .lock()
        .map_err(|_| "Contrôle du moteur mpv indisponible".to_string())
        .and_then(|mut engine| {
            engine.apply(
                &path,
                &mpv_path,
                config.display.as_deref(),
                &config.mpv_settings,
            )
        });
    if let Err(err) = result {
        send_update(updates, TrayUpdate::Status(err));
        return;
    }

    config.selected = Some(path.clone());
    send_update(updates, TrayUpdate::Selected(path));
    match config.save() {
        Ok(()) => send_update(updates, TrayUpdate::Status("Fond appliqué".to_string())),
        Err(err) => send_update(
            updates,
            TrayUpdate::Status(format!(
                "Fond appliqué, mais sauvegarde de la configuration impossible : {err}"
            )),
        ),
    }
}

fn send_update(updates: &mpsc::Sender<TrayUpdate>, update: TrayUpdate) {
    if let Err(err) = updates.send(update) {
        eprintln!("Transmission d'une mise à jour du tray impossible : {err}");
    }
}

fn command_for_id(id: &MenuId, actions: &[(MenuId, TrayCommand)]) -> Option<TrayCommand> {
    actions
        .iter()
        .find(|(menu_id, _)| menu_id == id)
        .map(|(_, command)| *command)
}

impl Drop for TrayController {
    fn drop(&mut self) {
        let _ = MenuEvent::set_event_handler(self.previous_menu_handler.take());
        if let Some(thread) = self.command_thread.take()
            && thread.join().is_err()
        {
            eprintln!("Le traitement des commandes du tray s'est arrêté anormalement");
        }
    }
}

fn tray_icon() -> Result<Icon, tray_icon::BadIcon> {
    const SIZE: usize = 16;
    let accent = crate::theme::ACCENT.to_array();
    let glyph = crate::theme::TRAY_GLYPH;
    let mut rgba = vec![0; SIZE * SIZE * 4];

    for y in 2..14 {
        for x in 2..14 {
            let color = if (y == 5 || y == 10) && (4..12).contains(&x) {
                glyph
            } else {
                accent
            };
            let index = (y * SIZE + x) * 4;
            rgba[index..index + 4].copy_from_slice(&color);
        }
    }

    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)
}

#[cfg(test)]
mod tests {
    use super::{TrayCommand, command_for_id, selected_path, tray_icon};
    use crate::config::Config;
    use std::path::PathBuf;
    use tray_icon::menu::MenuItem;

    #[test]
    fn tray_menu_ids_map_to_commands() {
        let item = MenuItem::with_id("livepaper-apply", "Appliquer", true, None);
        let actions = [(item.id().clone(), TrayCommand::ApplySelected)];

        assert_eq!(
            command_for_id(item.id(), &actions),
            Some(TrayCommand::ApplySelected)
        );
    }

    #[test]
    fn tray_icon_has_valid_rgba_dimensions() {
        assert!(tray_icon().is_ok());
    }

    #[test]
    fn selected_path_falls_back_to_first_library_item() {
        let config = Config {
            library: vec![PathBuf::from("first.mp4"), PathBuf::from("second.mp4")],
            selected: Some(PathBuf::from("missing.mp4")),
            ..Config::default()
        };

        assert_eq!(selected_path(&config), Some(PathBuf::from("first.mp4")));
    }
}
