mod config;
mod conflicts;
mod hotkey;
mod permissions;
mod shortcut;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let store = config::ConfigStore::default_location().expect("config location");
    let cfg = store.load().expect("load config");
    log::info!(
        "loaded {} snippets from {}",
        cfg.snippets.len(),
        store.path().display()
    );

    if !permissions::is_trusted() {
        log::warn!("Accessibility permission missing; requesting");
        permissions::request();
    }

    let (tx, rx) = async_channel::unbounded();
    let engine = hotkey::HotkeyEngine::new(tx);
    engine.set_bindings(cfg.bindings());
    engine.start();
    while let Ok(event) = rx.recv_blocking() {
        log::info!("hotkey event: {event:?}");
        if event == hotkey::HotkeyEvent::StartFailed {
            break;
        }
    }
}
