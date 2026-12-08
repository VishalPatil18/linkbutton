//! Application model: the single source of truth shared by the tray, the hotkey
//! engine, and the settings window.

use std::time::Duration;

use gpui::{App, AppContext, AsyncApp, Context, Entity, EventEmitter, Global};

use crate::config::{Config, ConfigStore, InsertMode, Snippet};
use crate::hotkey::{HotkeyEngine, HotkeyEvent};
use crate::insert::Inserter;
use crate::shortcut::Shortcut;
use crate::{login_item, permissions};

/// Events for views. The model itself is observed for plain state changes.
#[derive(Clone, Debug)]
pub enum AppEvent {
    /// A shortcut fired for this snippet id (used by the test panel).
    Fired(String),
    Recorded(Shortcut),
    RecordCancelled,
}

pub struct AppModel {
    pub config: Config,
    store: ConfigStore,
    engine: HotkeyEngine,
    inserter: Inserter,
    /// Accessibility permission granted.
    pub trusted: bool,
    /// Event tap is live.
    pub tap_running: bool,
    /// Last save error, shown in the settings window.
    pub save_error: Option<String>,
    pub login_item_error: Option<String>,
}

impl EventEmitter<AppEvent> for AppModel {}

/// Global handle to the model entity.
pub struct AppHandle(pub Entity<AppModel>);
impl Global for AppHandle {}

impl AppModel {
    /// Builds the model, starts the hotkey engine, and begins pumping its events.
    pub fn init(store: ConfigStore, cx: &mut App) -> Entity<AppModel> {
        let config = store.load().unwrap_or_else(|e| {
            log::error!("cannot load config: {e:#}");
            Config::default()
        });
        let (tx, rx) = async_channel::unbounded();
        let engine = HotkeyEngine::new(tx);
        engine.set_bindings(config.bindings());
        engine.set_paused(config.paused);

        let trusted = permissions::is_trusted();
        let model = cx.new(|_| AppModel {
            config,
            store,
            engine: engine.clone(),
            inserter: Inserter::spawn(),
            trusted,
            tap_running: false,
            save_error: None,
            login_item_error: None,
        });
        cx.set_global(AppHandle(model.clone()));

        if trusted {
            engine.start();
        }

        // Pump hotkey events into the model on the main thread.
        let pump_model = model.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(event) = rx.recv().await {
                pump_model.update(cx, |m, cx| m.on_hotkey(event, cx));
            }
        })
        .detach();

        // Poll the permission until it is granted, then start the tap.
        let poll_model = model.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let done = poll_model.update(cx, |m, cx| m.refresh_permission(cx));
                if done {
                    break;
                }
            }
        })
        .detach();

        model
    }

    pub fn global(cx: &App) -> Entity<AppModel> {
        cx.global::<AppHandle>().0.clone()
    }

    /// Returns true once the app is trusted and the tap is running.
    fn refresh_permission(&mut self, cx: &mut Context<Self>) -> bool {
        let trusted = permissions::is_trusted();
        if trusted != self.trusted {
            log::info!(
                "Accessibility permission is now {}",
                if trusted { "granted" } else { "missing" }
            );
            self.trusted = trusted;
            cx.notify();
        }
        if trusted && !self.engine.is_running() && !self.tap_running {
            self.engine.start();
        }
        trusted && self.tap_running
    }

    fn on_hotkey(&mut self, event: HotkeyEvent, cx: &mut Context<Self>) {
        match event {
            HotkeyEvent::Started => {
                self.tap_running = true;
                cx.notify();
            }
            HotkeyEvent::StartFailed => {
                self.tap_running = false;
                cx.notify();
            }
            HotkeyEvent::Fired(id) => {
                if let Some(snippet) = self.config.snippet(&id) {
                    self.inserter
                        .insert(snippet.text.clone(), self.config.insert_mode);
                }
                cx.emit(AppEvent::Fired(id));
            }
            HotkeyEvent::Recorded(sc) => cx.emit(AppEvent::Recorded(sc)),
            HotkeyEvent::RecordCancelled => cx.emit(AppEvent::RecordCancelled),
        }
    }

    /// Persists the config and pushes bindings to the engine.
    fn commit(&mut self, cx: &mut Context<Self>) {
        self.engine.set_bindings(self.config.bindings());
        self.engine.set_paused(self.config.paused);
        self.save_error = self.store.save(&self.config).err().map(|e| format!("{e:#}"));
        if let Some(e) = &self.save_error {
            log::error!("saving config failed: {e}");
        }
        cx.notify();
    }

    /// Saves the current config. Call once on first run so the file exists.
    pub fn ensure_saved(&mut self, cx: &mut Context<Self>) {
        if !self.store.exists() {
            self.commit(cx);
        }
    }

    pub fn config_path(&self) -> &std::path::Path {
        self.store.path()
    }

    pub fn is_first_run(&self) -> bool {
        !self.store.exists()
    }

    pub fn set_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        self.config.paused = paused;
        self.commit(cx);
    }

    pub fn set_insert_mode(&mut self, mode: InsertMode, cx: &mut Context<Self>) {
        self.config.insert_mode = mode;
        self.commit(cx);
    }

    pub fn set_launch_at_login(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.config.launch_at_login = enabled;
        self.login_item_error = login_item::apply(enabled).err();
        self.commit(cx);
    }

    /// Applies the login-item preference at startup.
    pub fn sync_login_item(&mut self, cx: &mut Context<Self>) {
        self.login_item_error = login_item::apply(self.config.launch_at_login).err();
        cx.notify();
    }

    pub fn add_snippet(&mut self, cx: &mut Context<Self>) -> String {
        let snippet = Snippet::new("New snippet", "", None);
        let id = snippet.id.clone();
        self.config.snippets.push(snippet);
        self.commit(cx);
        id
    }

    pub fn update_snippet(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Snippet)) {
        if let Some(s) = self.config.snippet_mut(id) {
            f(s);
            self.commit(cx);
        }
    }

    pub fn delete_snippet(&mut self, id: &str, cx: &mut Context<Self>) {
        self.config.snippets.retain(|s| s.id != id);
        self.commit(cx);
    }

    pub fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        let defaults = Config::default();
        for d in defaults.snippets {
            if !self.config.snippets.iter().any(|s| s.id == d.id) {
                self.config.snippets.push(d);
            }
        }
        self.commit(cx);
    }

    pub fn start_recording(&mut self) {
        self.engine.start_recording();
    }

    pub fn cancel_recording(&mut self) {
        self.engine.cancel_recording();
    }

    /// Inserts a snippet into whatever is focused, after `delay` (lets the
    /// caller move focus first).
    pub fn insert_snippet_after(&self, id: &str, delay: Duration, cx: &mut Context<Self>) {
        let Some(snippet) = self.config.snippet(id) else {
            return;
        };
        let text = snippet.text.clone();
        let mode = self.config.insert_mode;
        let inserter = self.inserter.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(delay).await;
            inserter.insert(text, mode);
        })
        .detach();
    }
}
