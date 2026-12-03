use eframe::egui;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    ApplySelected,
    TogglePause,
    Random,
    Stop,
    Quit,
}

type MenuEventHandler = Arc<dyn Fn(MenuEvent) + Send + Sync>;

pub struct TrayController {
    _icon: TrayIcon,
    previous_menu_handler: Option<MenuEventHandler>,
}

impl TrayController {
    pub fn new(sender: Sender<TrayCommand>, ctx: egui::Context) -> Result<Self, String> {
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
        let previous_menu_handler = MenuEvent::set_event_handler(None);
        let fallback_handler = previous_menu_handler.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            if let Some(command) = command_for_id(&event.id, &actions) {
                if let Err(err) = sender.send(command) {
                    eprintln!(
                        "Erreur de transmission d'une action de zone de notification : {err}"
                    );
                }
                ctx.request_repaint();
            } else if let Some(handler) = &fallback_handler {
                handler(event);
            }
        })));

        Ok(Self {
            _icon: tray_icon,
            previous_menu_handler,
        })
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
    use super::{TrayCommand, command_for_id, tray_icon};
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
}
