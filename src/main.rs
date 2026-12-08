mod config;
mod conflicts;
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
}
