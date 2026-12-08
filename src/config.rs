//! Persistent configuration: snippets, insertion mode, and app preferences.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::shortcut::Shortcut;

pub const CONFIG_VERSION: u32 = 1;

/// Text longer than this is pasted instead of typed in [`InsertMode::Auto`].
pub const AUTO_PASTE_THRESHOLD: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InsertMode {
    /// Type short text and paste long text.
    #[default]
    Auto,
    /// Always synthesize keystrokes. The clipboard is never touched.
    Type,
    /// Always paste via the clipboard. The previous clipboard is restored.
    Paste,
}

impl InsertMode {
    pub const ALL: [InsertMode; 3] = [InsertMode::Auto, InsertMode::Type, InsertMode::Paste];

    pub fn label(self) -> &'static str {
        match self {
            InsertMode::Auto => "Auto",
            InsertMode::Type => "Always type",
            InsertMode::Paste => "Always paste",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            InsertMode::Auto => "Types short text instantly. Pastes long or multi-line text.",
            InsertMode::Type => "Types every snippet and never touches the clipboard.",
            InsertMode::Paste => "Pastes every snippet, then restores your clipboard.",
        }
    }

    /// Whether `text` should be pasted (true) or typed (false).
    pub fn should_paste(self, text: &str) -> bool {
        match self {
            InsertMode::Auto => text.contains('\n') || text.chars().count() > AUTO_PASTE_THRESHOLD,
            InsertMode::Type => false,
            InsertMode::Paste => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub label: String,
    pub text: String,
    /// `None` until the user records one.
    #[serde(default)]
    pub shortcut: Option<Shortcut>,
}

impl Snippet {
    pub fn new(label: impl Into<String>, text: impl Into<String>, shortcut: Option<Shortcut>) -> Self {
        Self {
            id: new_id(),
            label: label.into(),
            text: text.into(),
            shortcut,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub insert_mode: InsertMode,
    pub launch_at_login: bool,
    pub paused: bool,
    pub snippets: Vec<Snippet>,
}

impl Default for Config {
    fn default() -> Self {
        let sc = |s: &str| Some(s.parse::<Shortcut>().expect("valid default shortcut"));
        let snippet = |id: &str, label: &str, text: &str, shortcut: &str| Snippet {
            id: id.into(),
            label: label.into(),
            text: text.into(),
            shortcut: sc(shortcut),
        };
        Self {
            version: CONFIG_VERSION,
            insert_mode: InsertMode::Auto,
            launch_at_login: true,
            paused: false,
            snippets: vec![
                snippet(
                    "linkedin",
                    "LinkedIn",
                    "http://linkedin.com/in/vishalrameshpatil",
                    "fn+cmd+L",
                ),
                snippet("portfolio", "Portfolio", "https://vishalpatil.tech/", "fn+cmd+P"),
                snippet(
                    "github",
                    "GitHub",
                    "https://github.com/VishalPatil18/",
                    "fn+cmd+G",
                ),
                snippet(
                    "pitch-video",
                    "Pitch video",
                    "https://res.cloudinary.com/dbjdu0hvl/video/upload/v1787159863/Portfolio4.0/vishals_pitch_jweflz.mp4",
                    "fn+cmd+V",
                ),
                snippet("mail", "Mail", "hire.vishalpatil@gmail.com", "fn+cmd+M"),
            ],
        }
    }
}

impl Config {
    pub fn snippet(&self, id: &str) -> Option<&Snippet> {
        self.snippets.iter().find(|s| s.id == id)
    }

    pub fn snippet_mut(&mut self, id: &str) -> Option<&mut Snippet> {
        self.snippets.iter_mut().find(|s| s.id == id)
    }

    /// Active (shortcut, snippet id) bindings. If shortcuts are duplicated, the first one wins.
    pub fn bindings(&self) -> Vec<(Shortcut, String)> {
        let mut out: Vec<(Shortcut, String)> = Vec::new();
        for s in &self.snippets {
            if let Some(sc) = s.shortcut
                && !s.text.is_empty()
                && !out.iter().any(|(o, _)| *o == sc)
            {
                out.push((sc, s.id.clone()));
            }
        }
        out
    }
}

/// Loads and saves [`Config`] as JSON.
#[derive(Clone, Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `~/Library/Application Support/LinkButton/config.json`
    pub fn default_location() -> Result<Self> {
        let dir = dirs::config_dir()
            .context("cannot locate Application Support directory")?
            .join("LinkButton");
        Ok(Self::new(dir.join("config.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    /// Loads the config. A missing file returns defaults. A corrupt file is backed
    /// up as `config.json.bak`, and defaults are returned so the app still starts.
    pub fn load(&self) -> Result<Config> {
        let raw = match fs::read_to_string(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(e).with_context(|| format!("reading {}", self.path.display())),
        };
        match serde_json::from_str::<Config>(&raw) {
            Ok(cfg) => Ok(cfg),
            Err(e) => {
                log::error!("config is corrupt ({e}); backing it up and using defaults");
                let _ = fs::copy(&self.path, self.path.with_extension("json.bak"));
                Ok(Config::default())
            }
        }
    }

    /// Atomic save: write a temp file in the same directory, fsync, then rename.
    pub fn save(&self, cfg: &Config) -> Result<()> {
        let dir = self.path.parent().context("config path has no parent")?;
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let tmp = self.path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(cfg)?;
        {
            let mut f = fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
            f.write_all(&json)?;
            f.write_all(b"\n")?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &self.path).with_context(|| format!("replacing {}", self.path.display()))?;
        Ok(())
    }
}

/// Unique, sortable-enough id for a new snippet.
pub fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("s{nanos:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> ConfigStore {
        let dir = std::env::temp_dir().join(format!("linkbutton-test-{name}-{}", new_id()));
        ConfigStore::new(dir.join("config.json"))
    }

    #[test]
    fn defaults_have_five_unique_bound_snippets() {
        let cfg = Config::default();
        assert_eq!(cfg.snippets.len(), 5);
        assert_eq!(cfg.bindings().len(), 5);
        assert!(cfg.launch_at_login);
        assert_eq!(
            cfg.snippet("linkedin").unwrap().shortcut.unwrap().to_string(),
            "fn+cmd+L"
        );
    }

    #[test]
    fn save_then_load_round_trips() {
        let store = temp_store("roundtrip");
        let mut cfg = Config {
            insert_mode: InsertMode::Paste,
            ..Config::default()
        };
        cfg.snippets.push(Snippet::new("Note", "line 1\nline 2", None));
        store.save(&cfg).unwrap();
        assert_eq!(store.load().unwrap(), cfg);
    }

    #[test]
    fn missing_file_gives_defaults_and_corrupt_file_is_backed_up() {
        let store = temp_store("corrupt");
        assert_eq!(store.load().unwrap(), Config::default());
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), "{not json").unwrap();
        assert_eq!(store.load().unwrap(), Config::default());
        assert!(store.path().with_extension("json.bak").exists());
    }

    #[test]
    fn partial_config_fills_defaults() {
        let cfg: Config = serde_json::from_str(r#"{"paused": true}"#).unwrap();
        assert!(cfg.paused);
        assert_eq!(cfg.insert_mode, InsertMode::Auto);
    }

    #[test]
    fn bindings_skip_unbound_empty_and_duplicates() {
        let mut cfg = Config::default();
        cfg.snippets
            .push(Snippet::new("dup", "x", "fn+cmd+L".parse().ok()));
        cfg.snippets.push(Snippet::new("unbound", "x", None));
        cfg.snippets
            .push(Snippet::new("empty", "", "fn+cmd+E".parse().ok()));
        let b = cfg.bindings();
        assert_eq!(b.len(), 5);
        assert_eq!(b[0].1, "linkedin");
    }

    #[test]
    fn auto_mode_threshold() {
        assert!(!InsertMode::Auto.should_paste("https://example.com"));
        assert!(InsertMode::Auto.should_paste(&"x".repeat(AUTO_PASTE_THRESHOLD + 1)));
        assert!(InsertMode::Auto.should_paste("line 1\nline 2"));
        assert!(InsertMode::Paste.should_paste("x"));
        assert!(!InsertMode::Type.should_paste(&"x".repeat(1000)));
    }
}
