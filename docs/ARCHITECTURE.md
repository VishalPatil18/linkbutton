# LinkButton — Architecture & System Design

LinkButton is a macOS menu bar app. It inserts saved text, such as profile links,
emails, and portfolio URLs, into whatever text field is focused, in any app, when
a global shortcut is pressed (for example `fn ⌘ L`).

## 1. Requirements

### Functional

| # | Requirement |
|---|-------------|
| F1 | User keeps a list of **snippets**: label, text (multi-line allowed), shortcut. |
| F2 | Pressing a snippet's shortcut anywhere inserts its text into the focused field. |
| F3 | The shortcut is **consumed**. The frontmost app never sees it, so `⌘L` does not also jump to the address bar. |
| F4 | Any key plus at least one modifier (`fn`, `⌃`, `⌥`, `⇧`, `⌘`) is allowed. Duplicate shortcuts are rejected. |
| F5 | The settings UI warns when a shortcut clashes with a **standard Google Chrome shortcut**. |
| F6 | Settings window: add, edit, and delete snippets, record shortcuts, and a **test panel** that proves insertion and shortcut detection. |
| F7 | Ships with default snippets (LinkedIn, Portfolio, GitHub, Pitch video, Mail). They can be edited and removed. |
| F8 | Runs from the menu bar only, with no Dock icon. Menu: Settings…, Pause/Resume, Quit. |
| F9 | Opens at login, using a Settings toggle that is on by default. |
| F10 | Light theme only. |

### Non-functional

* **Low memory and CPU at idle.** Native Rust. The GPUI settings window exists only while open.
  The idle footprint is the tray icon plus one event-tap thread.
* **Instant insertion.** A typical link should land in under 20 ms.
* **Never lose user data.** Config writes are atomic (write to a temp file, then rename).
* **Never wedge the keyboard.** The event-tap callback does O(1) work and never blocks.
  If macOS disables the tap for timeout, the app re-enables it.

## 2. Key technical decisions

| Decision | Choice | Why |
|----------|--------|-----|
| Global shortcut capture | **Quartz `CGEventTap`** (session tap, head insert, default/active) | Carbon `RegisterEventHotKey` cannot see `fn`. An active tap can match `fn`, and it can **swallow** the event (F3). |
| Text insertion | **Auto**: synthesized Unicode typing for short text, clipboard paste for long text | Typing leaves the clipboard alone and is instant for links, at about 20 UTF-16 units per event. Text over 200 chars uses paste: the app saves the clipboard, sets it, sends `⌘V`, then restores it. The user can force *Always type* or *Always paste*. |
| UI toolkit | **GPUI** (`gpui-pre 0.3.16`) + **gpui-component 0.13** | GPU-rendered native Rust UI. gpui-component supplies inputs, buttons, and switches. |
| Menu bar | **`tray-icon` + `muda`** | A maintained `NSStatusItem` wrapper that works on the NSApplication run loop GPUI already owns. |
| Launch at login | **`SMAppService.mainApp`** (via `objc2-service-management`) | The modern native API (macOS 13+). It shows in System Settings → Login Items. |
| Config storage | JSON at `~/Library/Application Support/LinkButton/config.json` | Human-readable, versioned (`version` field), written atomically. |
| App activation | `LSUIElement = true` in Info.plist, plus `Accessory` policy at runtime | No Dock icon, so the app is not in ⌘Tab either. Settings windows can still take focus. |
| Single instance | LaunchServices bundle uniqueness, plus GPUI `on_reopen` | Launching the app again opens Settings. |

## 3. Component diagram

```
┌──────────────────────────── LinkButton process ─────────────────────────────┐
│                                                                            │
│  main thread (NSApplication run loop, owned by GPUI)                       │
│  ┌──────────────┐   ┌──────────────────┐   ┌────────────────────────────┐  │
│  │ Tray (muda)  │──▶│  AppController   │◀─▶│ SettingsWindow (GPUI view) │  │
│  └──────────────┘   │  (GPUI Global)   │   │  snippet list / editor     │  │
│                     │  - Config        │   │  shortcut recorder         │  │
│                     │  - ConfigStore   │   │  conflict warnings         │  │
│                     │  - HotkeyHandle  │   │  test panel                │  │
│                     └───┬──────▲───────┘   └────────────────────────────┘  │
│        update bindings  │      │ HotkeyEvent (async channel)               │
│                         ▼      │                                           │
│  tap thread (own CFRunLoop)    │                                           │
│  ┌──────────────────────────────┴─────┐      ┌──────────────────────────┐  │
│  │ HotkeyEngine: CGEventTap callback  │─────▶│ Inserter (worker thread) │  │
│  │  - match (keycode, mods) → id      │ text │  type: CGEvent unicode   │  │
│  │  - swallow matched / recording     │      │  paste: NSPasteboard+⌘V  │  │
│  └────────────────────────────────────┘      └──────────────────────────┘  │
└────────────────────────────────────────────────────────────────────────────┘
```

### Modules (`src/`)

| Module | Responsibility |
|--------|----------------|
| `main.rs` | Boot: logging, load config, start the hotkey engine, start GPUI and the tray, show Settings on first run or when permission is missing. |
| `config.rs` | `Config`, `Snippet`, `InsertMode`, defaults, atomic load and save, validation. |
| `shortcut.rs` | `Shortcut { key_code: u16, mods: Modifiers }`, macOS virtual keycode ↔ name table, display (`fn ⌘ L`), serde as `"fn+cmd+L"`. |
| `conflicts.rs` | Chrome standard shortcut table, duplicate detection, and `check(&Shortcut, &[Snippet]) -> Vec<Conflict>`. |
| `hotkey.rs` | Event tap thread, shared binding table, recording mode, tap re-enable on timeout. |
| `insert.rs` | `insert_text(text, mode)`: Unicode typing, clipboard paste with restore. |
| `permissions.rs` | Accessibility trust check and prompt, deep link to System Settings. |
| `login_item.rs` | `SMAppService` register, unregister, and status. |
| `tray.rs` | Menu bar icon and menu, forwarding menu events into GPUI. |
| `ui/` | GPUI settings window, theme, and components. |

## 4. Data model

```jsonc
// ~/Library/Application Support/LinkButton/config.json
{
  "version": 1,
  "insert_mode": "auto",        // "auto" | "type" | "paste"
  "launch_at_login": true,
  "paused": false,
  "snippets": [
    { "id": "linkedin", "label": "LinkedIn",
      "text": "http://linkedin.com/in/vishalrameshpatil", "shortcut": "fn+cmd+L" }
  ]
}
```

* `Modifiers` is a bitset: `FN | CTRL | OPT | SHIFT | CMD`. Matching is **exact**.
  `fn ⌘ V` does not fire on plain `⌘V`, so normal paste keeps working.
* `key_code` is the hardware virtual keycode (`kVK_ANSI_L = 0x25`). It is independent of
  layout for matching, so the binding survives a layout switch.

## 5. Runtime flows

### 5.1 Shortcut → insertion

1. A keyDown reaches the tap callback on the tap thread.
2. Normalize the flags: `CGEventFlags ∩ {SecondaryFn, Control, Alternate, Shift, Command}`.
   For keys that always carry `fn` in hardware (arrows, F-keys, Home/End), the `fn` bit is
   ignored unless the user bound it explicitly.
3. Look up `(key_code, mods)` in the binding table (`Arc<RwLock<HashMap>>`, O(1)).
4. On a hit (and not paused), **return null** to swallow the keyDown, and remember the keycode
   so the matching keyUp and autorepeat keyDowns are also swallowed.
   Send `Fire(id, text)` to the inserter thread and `HotkeyEvent::Fired(id)` to the UI.
5. The inserter waits until the user releases the modifiers (up to 300 ms),
   so held `⌘` cannot turn typed characters into commands. It then inserts:
   * **type**: split into lines. Each line is posted in ≤ 20 UTF-16-unit chunks with
     `CGEventKeyboardSetUnicodeString` and flags cleared. Newlines become Return keystrokes.
   * **paste**: snapshot every pasteboard item, write the text, post `⌘V`, wait 250 ms,
     then restore the snapshot.

### 5.2 Recording a shortcut (Settings)

1. The user clicks **Record**, and the engine enters recording mode.
2. The next keyDown with ≥ 1 modifier is swallowed and sent as `HotkeyEvent::Recorded(shortcut)`.
   `Esc` without modifiers cancels. Recording works even for combos already bound,
   because the tap sees them first.
3. The UI validates the shortcut (duplicates, Chrome conflicts), then saves and rebinds.

### 5.3 Test panel

* **Test insert**: focuses the panel's text box, then runs the real inserter for the snippet.
  The text should appear in the box.
* **Shortcut check**: with the test box focused, the user presses the shortcut.
  `HotkeyEvent::Fired(id)` marks the snippet "✓ shortcut works", and the text lands in the box.

### 5.4 Permission

An active event tap and posting synthetic events both need **Accessibility** permission.
On launch the app calls `AXIsProcessTrusted()`. If the app is not trusted, Settings opens
with a banner, an *Open System Settings* button, and a poll every 1 s. The tap starts
as soon as the app is trusted, with no restart needed.

### 5.5 Tap health

`kCGEventTapDisabledByTimeout` and `ByUserInput` events re-enable the tap at once and log a warning.

## 6. Chrome conflict detection

There is a static table of standard Chrome (macOS) shortcuts. The `fn`-less form of the
user's combo is compared against it:

* **Exact match** (no `fn` in the binding), for example `⌘L`: **warning**.
  "Overrides Chrome's *Focus address bar* while LinkButton runs."
* **Match except for `fn`**, for example `fn ⌘ L`: **info**.
  "Chrome uses ⌘L for *Focus address bar*. Your shortcut adds fn, so ⌘L keeps working."
* Also flagged: system shortcuts that would break typing (`⌘Q`, `⌘Tab`, `⌘Space`, `⌘C/V/X/Z/A`).

## 7. Security & privacy

* There is no network access. Config is local only.
* The event tap only reads the keycode and modifiers of keyDown and keyUp events.
  It logs nothing typed and stores nothing except the bindings.
* Paste mode restores the user's previous clipboard.

## 8. Build & distribution

* `cargo run` for development. The app still works unbundled, but login-item and LSUIElement need the bundle.
* `scripts/bundle.sh` builds release, assembles `dist/LinkButton.app` (Info.plist and icon),
  ad-hoc signs it, and with `--install` copies it to `/Applications`.
* An ad-hoc signature changes every build, so macOS may ask for Accessibility again after a rebuild.
  To fix this, remove LinkButton from the Accessibility list and re-add it.

## 9. Testing strategy

* Unit tests: shortcut parse and format round-trip, keycode table, conflict detection,
  config default, validation, and serde round-trip.
* Manual QA checklist (README): Chrome, Safari, Notes, Slack, and VS Code. Covers
  multi-line text, paste mode, pause, login item, and re-granting permission.
