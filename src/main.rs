mod config;
mod conflicts;
mod hotkey;
mod insert;
mod permissions;
mod shortcut;

use std::time::Duration;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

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

    let self_test = std::env::args().any(|a| a == "--self-test");
    let (tx, rx) = async_channel::unbounded();
    let engine = hotkey::HotkeyEngine::new(tx);
    engine.set_bindings(cfg.bindings());
    engine.start();
    let inserter = insert::Inserter::spawn();

    while let Ok(event) = rx.recv_blocking() {
        log::info!("hotkey event: {event:?}");
        match event {
            hotkey::HotkeyEvent::StartFailed => break,
            hotkey::HotkeyEvent::Started if self_test => post_test_shortcut(),
            hotkey::HotkeyEvent::Fired(id) if self_test => {
                log::info!("self-test OK: shortcut for {id} detected and swallowed");
                break;
            }
            hotkey::HotkeyEvent::Fired(id) => {
                if let Some(s) = cfg.snippet(&id) {
                    inserter.insert(s.text.clone(), cfg.insert_mode);
                }
            }
            _ => {}
        }
    }
}

/// Posts a synthetic fn+⌘L (as if from hardware) to exercise the tap.
fn post_test_shortcut() {
    std::thread::sleep(Duration::from_millis(100));
    let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState).expect("source");
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(src.clone(), 0x25, down).expect("event");
        ev.set_flags(CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagSecondaryFn);
        ev.post(CGEventTapLocation::HID);
    }
}
