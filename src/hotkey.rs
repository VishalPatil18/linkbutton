//! Global shortcut engine built on a Quartz `CGEventTap`.
//!
//! The tap runs on its own thread with its own `CFRunLoop`. The callback is O(1):
//! it normalizes the event, looks it up in the binding table, and swallows matches.
//! Matches are reported over an async channel, and the heavy work happens elsewhere.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use async_channel::Sender;
use core_foundation::base::TCFType;
use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, EventField,
};

use crate::shortcut::{KEY_ESCAPE, Modifiers, Shortcut, is_modifier_key};

/// Marker stored in `EVENT_SOURCE_USER_DATA` on events LinkButton synthesizes,
/// so the tap never reacts to its own typing.
pub const SYNTHETIC_EVENT_MARKER: i64 = 0x004C_4255_5454_4F4E; // "LBUTTON"

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// A bound shortcut was pressed. Holds the snippet id.
    Fired(String),
    /// Recording mode captured a shortcut.
    Recorded(Shortcut),
    /// Recording was cancelled with Esc.
    RecordCancelled,
    /// The tap is live.
    Started,
    /// The tap could not be created, usually because Accessibility permission is missing.
    StartFailed,
}

#[derive(Default)]
struct Shared {
    bindings: RwLock<HashMap<Shortcut, String>>,
    paused: AtomicBool,
    recording: AtomicBool,
    running: AtomicBool,
    /// Keycodes whose keyDown was swallowed. Their keyUp is swallowed too.
    swallowed: Mutex<HashSet<u16>>,
    /// `CFMachPortRef` of the live tap, used to re-enable it after a timeout.
    tap_port: AtomicPtr<c_void>,
}

/// Cheap, cloneable handle to the engine.
#[derive(Clone)]
pub struct HotkeyEngine {
    shared: Arc<Shared>,
    events: Sender<HotkeyEvent>,
}

impl HotkeyEngine {
    pub fn new(events: Sender<HotkeyEvent>) -> Self {
        Self {
            shared: Arc::default(),
            events,
        }
    }

    /// Replaces the binding table. Takes effect on the next key event.
    pub fn set_bindings(&self, bindings: impl IntoIterator<Item = (Shortcut, String)>) {
        let map = bindings.into_iter().collect();
        *self.shared.bindings.write().expect("bindings lock") = map;
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn start_recording(&self) {
        self.shared.recording.store(true, Ordering::Relaxed);
    }

    pub fn cancel_recording(&self) {
        self.shared.recording.store(false, Ordering::Relaxed);
    }

    pub fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Relaxed)
    }

    /// Starts the tap thread. Does nothing if the tap is already running. The result
    /// arrives as [`HotkeyEvent::Started`] or [`HotkeyEvent::StartFailed`].
    pub fn start(&self) {
        if self.shared.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let shared = self.shared.clone();
        let events = self.events.clone();
        let spawned = thread::Builder::new()
            .name("linkbutton-hotkeys".into())
            .spawn(move || run_tap(shared, events));
        if let Err(e) = spawned {
            log::error!("cannot spawn hotkey thread: {e}");
            self.shared.running.store(false, Ordering::SeqCst);
        }
    }
}

unsafe extern "C" {
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
}

fn run_tap(shared: Arc<Shared>, events: Sender<HotkeyEvent>) {
    let cb_shared = shared.clone();
    let cb_events = events.clone();
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![CGEventType::KeyDown, CGEventType::KeyUp],
        move |_proxy, etype, event| {
            handle_event(&cb_shared, &cb_events, etype, event);
            None
        },
    );

    let tap = match tap {
        Ok(tap) => tap,
        Err(()) => {
            log::warn!("CGEventTapCreate failed (Accessibility permission missing?)");
            shared.running.store(false, Ordering::SeqCst);
            let _ = events.try_send(HotkeyEvent::StartFailed);
            return;
        }
    };

    let Ok(source) = tap.mach_port.create_runloop_source(0) else {
        log::error!("cannot create run loop source for event tap");
        shared.running.store(false, Ordering::SeqCst);
        let _ = events.try_send(HotkeyEvent::StartFailed);
        return;
    };
    shared.tap_port.store(
        tap.mach_port.as_concrete_TypeRef() as *mut c_void,
        Ordering::SeqCst,
    );
    let run_loop = CFRunLoop::get_current();
    // SAFETY: the static mode string is a valid CFRunLoopMode.
    unsafe { run_loop.add_source(&source, kCFRunLoopCommonModes) };
    tap.enable();
    log::info!("event tap running");
    let _ = events.try_send(HotkeyEvent::Started);
    CFRunLoop::run_current();

    // Only reached if the run loop is stopped.
    shared.tap_port.store(std::ptr::null_mut(), Ordering::SeqCst);
    shared.running.store(false, Ordering::SeqCst);
    drop(tap);
}

/// Converts Quartz event flags to [`Modifiers`].
pub fn modifiers_from_flags(flags: CGEventFlags) -> Modifiers {
    let mut m = Modifiers::NONE;
    for (flag, modifier) in [
        (CGEventFlags::CGEventFlagSecondaryFn, Modifiers::FN),
        (CGEventFlags::CGEventFlagControl, Modifiers::CTRL),
        (CGEventFlags::CGEventFlagAlternate, Modifiers::OPT),
        (CGEventFlags::CGEventFlagShift, Modifiers::SHIFT),
        (CGEventFlags::CGEventFlagCommand, Modifiers::CMD),
    ] {
        if flags.contains(flag) {
            m.insert(modifier);
        }
    }
    m
}

/// Marks `event` as consumed. The core-graphics wrapper cannot return NULL from
/// the callback, but an event retyped to `Null` is dropped by the window server.
fn swallow(event: &CGEvent) {
    event.set_type(CGEventType::Null);
}

fn handle_event(shared: &Shared, events: &Sender<HotkeyEvent>, etype: CGEventType, event: &CGEvent) {
    match etype {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            let port = shared.tap_port.load(Ordering::SeqCst);
            if !port.is_null() {
                log::warn!("event tap was disabled by the system; re-enabling");
                // SAFETY: `port` is the live tap's mach port, kept alive by `run_tap`.
                unsafe { CGEventTapEnable(port, true) };
            }
            return;
        }
        CGEventType::KeyDown | CGEventType::KeyUp => {}
        _ => return,
    }

    if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == SYNTHETIC_EVENT_MARKER {
        return;
    }

    let key_code = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
    if is_modifier_key(key_code) {
        return;
    }

    if matches!(etype, CGEventType::KeyUp) {
        if shared.swallowed.lock().expect("swallowed lock").remove(&key_code) {
            swallow(event);
        }
        return;
    }

    let shortcut = Shortcut::new(key_code, modifiers_from_flags(event.get_flags()));
    let is_repeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;

    if shared.recording.load(Ordering::Relaxed) {
        // While recording, every non-modifier keyDown is consumed so nothing leaks.
        swallow(event);
        shared.swallowed.lock().expect("swallowed lock").insert(key_code);
        if is_repeat {
            return;
        }
        if key_code == KEY_ESCAPE && shortcut.mods.is_empty() {
            shared.recording.store(false, Ordering::Relaxed);
            let _ = events.try_send(HotkeyEvent::RecordCancelled);
        } else if shortcut.is_valid() {
            shared.recording.store(false, Ordering::Relaxed);
            let _ = events.try_send(HotkeyEvent::Recorded(shortcut));
        }
        return;
    }

    if shared.paused.load(Ordering::Relaxed) {
        return;
    }

    let id = shared
        .bindings
        .read()
        .expect("bindings lock")
        .get(&shortcut)
        .cloned();
    if let Some(id) = id {
        swallow(event);
        shared.swallowed.lock().expect("swallowed lock").insert(key_code);
        if !is_repeat {
            let _ = events.try_send(HotkeyEvent::Fired(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_map_to_modifiers() {
        let flags = CGEventFlags::CGEventFlagSecondaryFn
            | CGEventFlags::CGEventFlagCommand
            | CGEventFlags::CGEventFlagAlphaShift;
        assert_eq!(modifiers_from_flags(flags), Modifiers::FN | Modifiers::CMD);
        assert_eq!(
            modifiers_from_flags(CGEventFlags::CGEventFlagNull),
            Modifiers::NONE
        );
    }
}
