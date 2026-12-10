//! User configuration (`config.toml`). Missing fields fall back to defaults,
//! so old config files keep working as options are added.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub hotkeys: Hotkeys,
    pub speech: Speech,
    pub capture: Capture,
    pub text: TextOptions,
    pub linux: LinuxOptions,
}

/// Hotkeys use `Ctrl+Alt+S` style names. An empty string disables a hotkey.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Hotkeys {
    pub speak: String,
    pub stop: String,
    pub pause: String,
    pub faster: String,
    pub slower: String,
    pub read_clipboard: String,
    /// Switch between the featured female and male voice.
    pub toggle_voice: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            speak: "Ctrl+Alt+S".into(),
            stop: "Ctrl+Alt+X".into(),
            pause: "Ctrl+Alt+P".into(),
            faster: "Ctrl+Alt+Equal".into(),
            slower: "Ctrl+Alt+Minus".into(),
            read_clipboard: "Ctrl+Alt+C".into(),
            toggle_voice: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Speech {
    /// Voice in use, e.g. "af_heart". See `hearsay voices`.
    pub voice: String,
    /// The female voice shown first in the tray menu.
    pub featured_female: String,
    /// The male voice shown first in the tray menu.
    pub featured_male: String,
    /// Speaking speed, 0.5 – 2.0. Applied by the model, so pitch stays natural.
    pub speed: f32,
    /// Playback volume, 0.0 – 1.0.
    pub volume: f32,
    /// CPU threads for synthesis. 0 = automatic.
    pub threads: i32,
    /// The first piece of text is kept this short (in words) so speech starts fast.
    pub first_chunk_words: usize,
    /// Near-silent wake-up time (ms) before the first word, so headphones and
    /// audio devices that sleep during silence don't clip it. 200 ms more is
    /// added after idle. Raise it if the first word is still cut off.
    pub lead_in_ms: u32,
    /// Extra wake-up time (ms) when the output is Bluetooth headphones.
    pub bluetooth_lead_in_ms: u32,
    /// Keep the audio output awake (with near-inaudible noise) this many seconds
    /// after reading, so the next reading starts with no wake-up delay.
    /// 0 = off. Costs a little headphone battery.
    pub keep_awake_secs: u32,
    /// Say "No text selected" when nothing could be captured.
    pub announce_nothing_selected: bool,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            voice: "af_heart".into(),
            featured_female: "af_heart".into(),
            featured_male: "am_michael".into(),
            speed: 1.0,
            volume: 1.0,
            threads: 0,
            first_chunk_words: 6,
            lead_in_ms: 150,
            bluetooth_lead_in_ms: 300,
            keep_awake_secs: 120,
            announce_nothing_selected: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Capture {
    /// Ask the app for its selection through the accessibility API
    /// (UI Automation on Windows, AT-SPI on Linux). Never touches the clipboard.
    pub use_accessibility: bool,
    /// Linux: read the PRIMARY selection (what middle-click pastes).
    pub use_primary_selection: bool,
    /// Last resort: press Ctrl+C for you, read the clipboard, then restore it.
    pub allow_simulated_copy: bool,
    /// How long to wait for the app to answer a simulated copy.
    pub copy_timeout_ms: u64,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            use_accessibility: true,
            use_primary_selection: true,
            // On Ubuntu (Wayland) we can't inject keys without a consent prompt.
            allow_simulated_copy: cfg!(windows),
            copy_timeout_ms: 400,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TextOptions {
    /// Read "https://github.com/foo/bar" as "link to github.com".
    pub shorten_urls: bool,
    /// Remove Markdown symbols (#, *, `, [](...)) before reading.
    pub strip_markdown: bool,
    /// Longer selections are cut off here.
    pub max_chars: usize,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self { shorten_urls: true, strip_markdown: true, max_chars: 50_000 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LinuxOptions {
    /// On GNOME, create the keyboard shortcuts (Settings → Keyboard → Custom Shortcuts).
    pub manage_gnome_shortcuts: bool,
    /// Turn on the desktop's accessibility bus so browsers/Electron expose selections.
    pub enable_accessibility: bool,
}

impl Default for LinuxOptions {
    fn default() -> Self {
        Self { manage_gnome_shortcuts: true, enable_accessibility: true }
    }
}

impl Config {
    /// Load the config, creating it with defaults on first run.
    pub fn load() -> Result<Config> {
        let path = paths::config_file();
        if !path.exists() {
            let cfg = Config::default();
            cfg.save()?;
            return Ok(cfg);
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        let path = paths::config_file();
        std::fs::create_dir_all(paths::config_dir())?;
        let body = toml::to_string_pretty(self)?;
        let text = format!(
            "# hearsay settings. Delete this file to restore defaults.\n\
             # Voices: run `hearsay voices`. Hotkeys look like \"Ctrl+Alt+S\"; \"\" disables one.\n\n{body}"
        );
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }
}
