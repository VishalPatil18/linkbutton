//! Inserts text into the focused field of the frontmost app, either by
//! synthesizing Unicode keystrokes or by pasting through the clipboard.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString};

use crate::config::InsertMode;
use crate::hotkey::{SYNTHETIC_EVENT_MARKER, modifiers_from_flags};

/// Max UTF-16 units per synthetic key event. Quartz truncates longer strings.
const CHUNK_UTF16: usize = 20;
const KEY_RETURN: CGKeyCode = 0x24;
const KEY_V: CGKeyCode = 0x09;
/// How long to wait for the user to release the shortcut's modifiers.
const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(400);
/// How long the pasted text stays on the clipboard before the old contents return.
const CLIPBOARD_RESTORE_DELAY: Duration = Duration::from_millis(300);

unsafe extern "C" {
    fn CGEventSourceFlagsState(state: CGEventSourceStateID) -> CGEventFlags;
}

struct Job {
    text: String,
    mode: InsertMode,
}

/// Serial insertion queue on a dedicated thread, so events never interleave.
#[derive(Clone)]
pub struct Inserter {
    tx: mpsc::Sender<Job>,
}

impl Inserter {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("linkbutton-insert".into())
            .spawn(move || {
                for job in rx {
                    let started = Instant::now();
                    match insert_now(&job.text, job.mode) {
                        Ok(how) => log::info!(
                            "inserted {} chars by {how} in {:?}",
                            job.text.chars().count(),
                            started.elapsed()
                        ),
                        Err(e) => log::error!("insertion failed: {e}"),
                    }
                }
            })
            .expect("spawn insert thread");
        Self { tx }
    }

    /// Queues `text` for insertion. Returns immediately.
    pub fn insert(&self, text: impl Into<String>, mode: InsertMode) {
        let _ = self.tx.send(Job {
            text: text.into(),
            mode,
        });
    }
}

/// Inserts `text` synchronously. Returns how it was inserted.
fn insert_now(text: &str, mode: InsertMode) -> Result<&'static str, String> {
    if text.is_empty() {
        return Ok("nothing");
    }
    wait_for_modifier_release();
    if mode.should_paste(text) {
        paste(text).map(|()| "paste")
    } else {
        type_text(text).map(|()| "typing")
    }
}

/// Typed characters would combine with held ⌘/⌃/⌥ (⌘ + "l" = address bar), so wait
/// until the user lets go of the shortcut, up to a short timeout.
fn wait_for_modifier_release() {
    let deadline = Instant::now() + MODIFIER_RELEASE_TIMEOUT;
    while Instant::now() < deadline {
        // SAFETY: plain query of the hardware modifier state.
        let flags = unsafe { CGEventSourceFlagsState(CGEventSourceStateID::HIDSystemState) };
        if modifiers_from_flags(flags).is_empty() {
            return;
        }
        thread::sleep(Duration::from_millis(4));
    }
    log::debug!("modifiers still held; inserting anyway with cleared flags");
}

fn source() -> Result<CGEventSource, String> {
    // A private source ignores the physical modifier state.
    CGEventSource::new(CGEventSourceStateID::Private).map_err(|()| "cannot create event source".into())
}

fn key_event(
    src: &CGEventSource,
    code: CGKeyCode,
    down: bool,
    flags: CGEventFlags,
) -> Result<CGEvent, String> {
    let ev = CGEvent::new_keyboard_event(src.clone(), code, down).map_err(|()| "cannot create key event")?;
    ev.set_flags(flags);
    ev.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, SYNTHETIC_EVENT_MARKER);
    Ok(ev)
}

fn tap_key(src: &CGEventSource, code: CGKeyCode, flags: CGEventFlags) -> Result<(), String> {
    key_event(src, code, true, flags)?.post(CGEventTapLocation::HID);
    key_event(src, code, false, flags)?.post(CGEventTapLocation::HID);
    Ok(())
}

/// Splits UTF-16 text into chunks of at most `max` units without splitting a
/// surrogate pair.
pub fn utf16_chunks(text: &str, max: usize) -> Vec<Vec<u16>> {
    let mut chunks = Vec::new();
    let mut current: Vec<u16> = Vec::with_capacity(max);
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        if current.len() + units.len() > max {
            chunks.push(std::mem::take(&mut current));
        }
        current.extend_from_slice(units);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn type_text(text: &str) -> Result<(), String> {
    let src = source()?;
    let normalized = text.replace("\r\n", "\n");
    for (i, line) in normalized.split('\n').enumerate() {
        if i > 0 {
            // ⇧↩ inserts a line break in chat apps instead of sending, and acts
            // like ↩ in plain text areas.
            tap_key(&src, KEY_RETURN, CGEventFlags::CGEventFlagShift)?;
        }
        for chunk in utf16_chunks(line, CHUNK_UTF16) {
            let down = key_event(&src, 0, true, CGEventFlags::CGEventFlagNull)?;
            down.set_string_from_utf16_unchecked(&chunk);
            down.post(CGEventTapLocation::HID);
            let up = key_event(&src, 0, false, CGEventFlags::CGEventFlagNull)?;
            up.set_string_from_utf16_unchecked(&chunk);
            up.post(CGEventTapLocation::HID);
            // A breath between chunks keeps slow apps from dropping characters.
            thread::sleep(Duration::from_millis(2));
        }
    }
    Ok(())
}

/// One saved pasteboard item: every (type, data) pair it carried.
type SavedItem = Vec<(Retained<NSString>, Retained<NSData>)>;

fn snapshot(pb: &NSPasteboard) -> Vec<SavedItem> {
    let Some(items) = pb.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            item.types()
                .iter()
                .filter_map(|ty| item.dataForType(&ty).map(|data| (ty.clone(), data)))
                .collect()
        })
        .collect()
}

fn restore(pb: &NSPasteboard, saved: Vec<SavedItem>) {
    pb.clearContents();
    if saved.is_empty() {
        return;
    }
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = saved
        .into_iter()
        .map(|pairs| {
            let item = NSPasteboardItem::new();
            for (ty, data) in pairs {
                item.setData_forType(&data, &ty);
            }
            ProtocolObject::from_retained(item)
        })
        .collect();
    pb.writeObjects(&NSArray::from_retained_slice(&items));
}

fn paste(text: &str) -> Result<(), String> {
    let pb = NSPasteboard::generalPasteboard();
    let saved = snapshot(&pb);

    pb.clearContents();
    let item = NSPasteboardItem::new();
    // SAFETY: reading an immutable AppKit constant.
    let string_type = unsafe { NSPasteboardTypeString };
    item.setString_forType(&NSString::from_str(text), string_type);
    // nspasteboard.org markers ask clipboard managers not to record this entry.
    let empty = NSString::from_str("");
    item.setString_forType(&empty, &NSString::from_str("org.nspasteboard.TransientType"));
    item.setString_forType(&empty, &NSString::from_str("org.nspasteboard.AutoGeneratedType"));
    pb.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::from_retained(
        item,
    )]));
    let our_change = pb.changeCount();

    let src = source()?;
    tap_key(&src, KEY_V, CGEventFlags::CGEventFlagCommand)?;

    thread::sleep(CLIPBOARD_RESTORE_DELAY);
    // If something else wrote to the clipboard meanwhile, keep it.
    if pb.changeCount() == our_change {
        restore(&pb, saved);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_respect_limit_and_surrogates() {
        let text = "a".repeat(19) + "😀" + "bc";
        let chunks = utf16_chunks(&text, 20);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 19, "emoji must not be split");
        assert_eq!(String::from_utf16(&chunks[1]).unwrap(), "😀bc");
        let joined: Vec<u16> = chunks.concat();
        assert_eq!(String::from_utf16(&joined).unwrap(), text);
    }

    #[test]
    fn chunks_of_empty_text() {
        assert!(utf16_chunks("", 20).is_empty());
    }
}
