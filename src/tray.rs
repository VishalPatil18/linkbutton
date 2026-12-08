//! Menu bar icon and menu.

use gpui::{App, AsyncApp, Global};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::app::AppModel;
use crate::icon::link_glyph_rgba;

const ICON_PX: u32 = 36; // 18 pt at 2x

/// Keeps the tray alive and lets the app sync the Pause checkmark.
pub struct Tray {
    _icon: TrayIcon,
    pause: CheckMenuItem,
}

impl Global for Tray {}

pub enum TrayAction {
    Settings,
    TogglePause,
    Quit,
}

/// Builds the tray and calls `on_action` on the main thread for each menu click.
pub fn install(cx: &mut App, on_action: impl Fn(TrayAction, &mut App) + 'static) -> anyhow::Result<()> {
    let settings = MenuItem::new("Settings…", true, None);
    let paused = AppModel::global(cx).read(cx).config.paused;
    let pause = CheckMenuItem::new("Pause shortcuts", true, paused, None);
    let quit = MenuItem::new("Quit LinkButton", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &MenuItem::new("LinkButton", false, None),
        &PredefinedMenuItem::separator(),
        &settings,
        &pause,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;

    let icon = Icon::from_rgba(link_glyph_rgba(ICON_PX, true), ICON_PX, ICON_PX)?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon_templated(icon)
        .with_tooltip("LinkButton")
        .build()?;

    let ids: [(MenuId, fn() -> TrayAction); 3] = [
        (settings.id().clone(), || TrayAction::Settings),
        (pause.id().clone(), || TrayAction::TogglePause),
        (quit.id().clone(), || TrayAction::Quit),
    ];
    let (tx, rx) = async_channel::unbounded::<MenuId>();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let _ = tx.try_send(event.id);
    })));
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(id) = rx.recv().await {
            if let Some((_, action)) = ids.iter().find(|(i, _)| *i == id) {
                cx.update(|cx| on_action(action(), cx));
            }
        }
    })
    .detach();

    cx.set_global(Tray { _icon: tray, pause });
    Ok(())
}

/// Syncs the Pause checkmark with the config.
pub fn set_paused(paused: bool, cx: &App) {
    if let Some(tray) = cx.try_global::<Tray>() {
        tray.pause.set_checked(paused);
    }
}
