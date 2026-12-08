# LinkButton

LinkButton is a small macOS menu bar app. It types your saved links and text into any
focused input box, in any app, when you press a shortcut.

Filling in job applications usually means copying and pasting the same LinkedIn, portfolio,
GitHub, and email over and over. LinkButton does it with one keystroke:

| Shortcut | Inserts |
|----------|---------|
| `fn ⌘ L` | `http://linkedin.com/in/vishalrameshpatil` |
| `fn ⌘ P` | `https://vishalpatil.tech/` |
| `fn ⌘ G` | `https://github.com/VishalPatil18/` |
| `fn ⌘ V` | pitch video link |
| `fn ⌘ M` | `hire.vishalpatil@gmail.com` |

These are the defaults. You can edit or remove them in Settings.

## Features

- Global shortcuts that work in every app, including `fn` combos.
- LinkButton consumes the shortcut, so the app underneath does not react to it.
- Warns when a shortcut clashes with a standard Google Chrome shortcut.
- Fast insertion: short text is typed, long text is pasted. Pasting restores your previous clipboard.
- Settings window with a shortcut recorder and a built-in test panel.
- Lives in the menu bar, with no Dock icon, and opens at login.
- Built in Rust with [GPUI](https://gpui.rs) to keep memory use low.

## Requirements

- macOS 13 Ventura or later
- Rust (stable). Install it from <https://rustup.rs>.
- Xcode Command Line Tools (`xcode-select --install`)

## Build & run

```sh
# development
cargo run

# release .app bundle in dist/
./scripts/bundle.sh

# build and install to /Applications
./scripts/bundle.sh --install
open /Applications/LinkButton.app
```

## First launch: Accessibility permission

LinkButton needs **Accessibility** permission to see global shortcuts and type text.

1. Launch LinkButton. Settings opens with a banner.
2. Click **Open System Settings**. Then go to **Privacy & Security → Accessibility** and
   switch LinkButton on.
3. The banner turns green as soon as the permission is granted. No restart is needed.

> Local builds are ad-hoc signed. After a rebuild, macOS may treat the app as new.
> If shortcuts stop working, remove LinkButton from the Accessibility list and add it again.

## Using it

- Click into any text field and press a shortcut. The text is typed in place.
- Open Settings from the menu bar icon → **Settings…**, or launch LinkButton again.
- In Settings, pick a snippet to change its name, text, or shortcut. Click **Change**,
  then press the new key combination (Esc cancels).
- Use the **Try it** box to check a shortcut before you rely on it.
- **Pause shortcuts** (menu bar) or **Shortcuts on** (General) lets every key reach the
  current app again.

Default snippets: fn ⌘ L LinkedIn, fn ⌘ P portfolio, fn ⌘ G GitHub, fn ⌘ V pitch video,
fn ⌘ M email. Edit or delete any of them; **General → Restore defaults** adds back
the ones you deleted.

Idle memory use (release build, menu bar only) is about 14 MB physical footprint.

## Development notes

- `cargo run -- --settings` opens the Settings window on launch.
- `cargo test` runs the unit tests (shortcut parsing, config, conflicts, icon encoding).
- Open at login works only from the bundled app, because `SMAppService` registers the
  running bundle. `cargo run` shows an error for that toggle instead.

## Configuration

Settings are stored at `~/Library/Application Support/LinkButton/config.json`. Usually you
edit them in the Settings window, from the menu bar icon → **Settings…**.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full system design.

## Project layout

```
src/
  main.rs         app boot
  app.rs          shared app model (config, engine, inserter)
  icon.rs         menu bar and app icon drawing, PNG export
  config.rs       config model and storage
  shortcut.rs     shortcut model and keycode table
  conflicts.rs    Chrome and system shortcut conflicts
  hotkey.rs       global event tap
  insert.rs       text insertion
  permissions.rs  Accessibility permission
  login_item.rs   open at login
  tray.rs         menu bar icon
  ui/             GPUI settings window
scripts/bundle.sh build the .app
docs/             design docs
```

## License

MIT
