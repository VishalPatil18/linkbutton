mod app;
mod config;
mod conflicts;
mod hotkey;
mod icon;
mod insert;
mod login_item;
mod permissions;
mod shortcut;
mod tray;
mod ui;

use gpui::{ActivationPolicy, App, QuitMode};
use gpui_component::{Theme, ThemeMode};

use crate::app::AppModel;
use crate::config::ConfigStore;
use crate::tray::TrayAction;

fn main() {
    // Build helper used by scripts/bundle.sh: `linkbutton --write-iconset <dir>`.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--write-iconset") {
        let Some(dir) = args.get(i + 1) else {
            eprintln!("usage: linkbutton --write-iconset <dir>");
            std::process::exit(2);
        };
        if let Err(e) = icon::write_iconset(std::path::Path::new(dir)) {
            eprintln!("cannot write iconset: {e}");
            std::process::exit(1);
        }
        return;
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let store = match ConfigStore::default_location() {
        Ok(store) => store,
        Err(e) => {
            log::error!("{e:#}");
            std::process::exit(1);
        }
    };

    let app = gpui_platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .with_quit_mode(QuitMode::Explicit);
    // Relaunching the app (Finder, Spotlight, `open`) opens Settings.
    app.on_reopen(ui::open_settings);
    app.run(move |cx: &mut App| {
        // Menu bar utility: no Dock icon, no app menu, windows still allowed.
        cx.set_activation_policy(ActivationPolicy::Accessory);
        gpui_component::init(cx);
        Theme::change(ThemeMode::Light, None, cx);
        ui::force_light_appearance();

        let model = AppModel::init(store, cx);
        let first_run = model.read(cx).is_first_run();
        model.update(cx, |m, cx| {
            m.ensure_saved(cx);
            m.sync_login_item(cx);
        });

        if let Err(e) = tray::install(cx, on_tray_action) {
            log::error!("cannot create menu bar icon: {e:#}");
        }

        let trusted = model.read(cx).trusted;
        let asked = std::env::args().any(|a| a == "--settings");
        if first_run || !trusted || asked {
            if !trusted {
                crate::permissions::request();
            }
            ui::open_settings(cx);
        }
        log::info!("LinkButton running");
    });
}

fn on_tray_action(action: TrayAction, cx: &mut App) {
    match action {
        TrayAction::Settings => ui::open_settings(cx),
        TrayAction::TogglePause => {
            let model = AppModel::global(cx);
            let paused = !model.read(cx).config.paused;
            model.update(cx, |m, cx| m.set_paused(paused, cx));
            tray::set_paused(paused, cx);
        }
        TrayAction::Quit => cx.quit(),
    }
}
