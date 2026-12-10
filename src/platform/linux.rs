use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::Hotkeys;

pub fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

pub fn is_wayland() -> bool {
    crate::selection::is_wayland()
}

pub fn is_gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("GNOME")))
}

pub fn describe_session() -> String {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown desktop".into());
    let session = if is_wayland() { "Wayland" } else { "X11" };
    format!("Linux, {desktop} on {session}")
}

fn autostart_file() -> PathBuf {
    crate::paths::config_dir().parent().expect("config dir has a parent").join("autostart/hearsay.desktop")
}

pub fn autostart_enabled() -> bool {
    autostart_file().is_file()
}

pub fn set_autostart(enable: bool) -> Result<()> {
    let file = autostart_file();
    if enable {
        let exe = super::service_exe()?;
        let exec = if exe.file_stem().is_some_and(|s| s == "hearsay") {
            format!("\"{}\" run", exe.display())
        } else {
            format!("\"{}\"", exe.display())
        };
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(
            &file,
            format!(
                "[Desktop Entry]\nType=Application\nName=Hearsay\n\
                 Comment=Read selected text aloud (Ctrl+Alt+S)\nExec={exec}\n\
                 Icon=audio-speakers\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
            ),
        )
        .with_context(|| format!("writing {}", file.display()))?;
    } else if file.exists() {
        std::fs::remove_file(&file)?;
    }
    Ok(())
}

pub fn open_file(path: &Path) {
    let _ = Command::new("xdg-open").arg(path).stderr(Stdio::null()).spawn();
}

// ---------------------------------------------------------------- install

fn home() -> PathBuf {
    directories::BaseDirs::new().expect("home dir").home_dir().to_path_buf()
}

/// Per-user install location: `~/.local/bin` (on PATH by default on Ubuntu).
pub fn install_dir() -> PathBuf {
    home().join(".local/bin")
}

fn menu_entry() -> PathBuf {
    directories::BaseDirs::new().expect("home dir").data_dir().join("applications/hearsay.desktop")
}

/// App-menu entry, so Hearsay can be started from Activities.
pub fn post_install(dir: &Path) -> Result<()> {
    let file = menu_entry();
    std::fs::create_dir_all(file.parent().unwrap())?;
    std::fs::write(
        &file,
        format!(
            "[Desktop Entry]\nType=Application\nName=Hearsay\n\
             Comment=Highlight text anywhere and press Ctrl+Alt+S to hear it read aloud\n\
             Exec=\"{}\"\nIcon=audio-speakers\nTerminal=false\nCategories=Utility;Accessibility;\n",
            dir.join("hearsayw").display()
        ),
    )?;
    let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|x| x == dir));
    if !on_path {
        println!("Note: {} is not on your PATH yet; it will be after you log out and back in.", dir.display());
    }
    Ok(())
}

pub fn pre_uninstall(_dir: &Path) -> Result<()> {
    let _ = std::fs::remove_file(menu_entry());
    if is_gnome() {
        let _ = set_gnome_shortcuts(None);
    }
    Ok(())
}

/// Linux can delete a running binary, so remove our files right away.
pub fn remove_dir_after_exit(dir: &Path) -> Result<()> {
    for name in ["hearsay", "hearsayw"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    Ok(())
}

// ------------------------------------------------------ GNOME custom shortcuts
//
// Wayland doesn't let apps grab global keys, and GNOME 46 (Ubuntu 24.04) has
// no GlobalShortcuts portal. GNOME's own custom shortcuts work on every
// version: each one runs `hearsay <command>`, which tells the running
// service what to do over IPC.

const LIST_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const ITEM_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
const PREFIX: &str = "hearsay-";

fn gsettings(args: &[&str]) -> Result<String> {
    let out = Command::new("gsettings").args(args).stderr(Stdio::piped()).output().context("running gsettings")?;
    if !out.status.success() {
        bail!("gsettings {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// GVariant string literal.
fn gv_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn parse_list(s: &str) -> Vec<String> {
    let inner = s.trim().trim_start_matches("@as").trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .map(|p| p.trim().trim_matches('\'').to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// "Ctrl+Alt+S" → "<Control><Alt>s"
pub fn to_gnome_accel(hotkey: &str) -> Option<String> {
    let mut out = String::new();
    let parts: Vec<&str> = hotkey.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let (key, mods) = parts.split_last()?;
    for m in mods {
        out.push_str(match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "<Control>",
            "alt" | "option" => "<Alt>",
            "shift" => "<Shift>",
            "super" | "meta" | "cmd" | "win" => "<Super>",
            _ => return None,
        });
    }
    let k = key.to_ascii_lowercase();
    let k = k.strip_prefix("key").filter(|s| s.len() == 1).unwrap_or(&k);
    let k = k.strip_prefix("digit").filter(|s| s.len() == 1).unwrap_or(k);
    out.push_str(match k {
        "=" | "equal" => "equal",
        "-" | "minus" => "minus",
        "space" => "space",
        "up" | "arrowup" => "Up",
        "down" | "arrowdown" => "Down",
        other if other.len() > 1 && other.starts_with('f') => return Some(format!("{out}{}", other.to_uppercase())),
        other => other,
    });
    Some(out)
}

pub fn shortcut_entries(h: &Hotkeys) -> Vec<(&'static str, String, &'static str)> {
    vec![
        ("speak", h.speak.clone(), "Hearsay: read selection"),
        ("stop", h.stop.clone(), "Hearsay: stop"),
        ("pause", h.pause.clone(), "Hearsay: pause or resume"),
        ("faster", h.faster.clone(), "Hearsay: faster"),
        ("slower", h.slower.clone(), "Hearsay: slower"),
        ("read-clipboard", h.read_clipboard.clone(), "Hearsay: read clipboard"),
        ("toggle-voice", h.toggle_voice.clone(), "Hearsay: switch voice"),
    ]
}

/// Create (or update) our GNOME custom shortcuts; `None` removes them.
pub fn set_gnome_shortcuts(hotkeys: Option<&Hotkeys>) -> Result<()> {
    let current = gsettings(&["get", LIST_SCHEMA, "custom-keybindings"])?;
    let mut list: Vec<String> = parse_list(&current).into_iter().filter(|p| !p.contains(PREFIX)).collect();
    if let Some(h) = hotkeys {
        let exe = std::env::current_exe()?;
        let exe = if exe.file_stem().is_some_and(|s| s == "hearsayw") {
            exe.with_file_name("hearsay")
        } else {
            exe
        };
        for (cmd, binding, name) in shortcut_entries(h) {
            let Some(accel) = to_gnome_accel(&binding) else { continue };
            let path = format!("{BASE}{PREFIX}{cmd}/");
            let schema = format!("{ITEM_SCHEMA}:{path}");
            let command = format!("\"{}\" {cmd}", exe.display());
            gsettings(&["set", &schema, "name", &gv_str(name)])?;
            gsettings(&["set", &schema, "command", &gv_str(&command)])?;
            gsettings(&["set", &schema, "binding", &gv_str(&accel)])?;
            list.push(path);
        }
    }
    let value = format!("[{}]", list.iter().map(|p| gv_str(p)).collect::<Vec<_>>().join(", "));
    gsettings(&["set", LIST_SCHEMA, "custom-keybindings", &value])?;
    Ok(())
}

pub fn gnome_shortcuts_installed() -> bool {
    gsettings(&["get", LIST_SCHEMA, "custom-keybindings"]).is_ok_and(|s| s.contains(PREFIX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators() {
        assert_eq!(to_gnome_accel("Ctrl+Alt+S").as_deref(), Some("<Control><Alt>s"));
        assert_eq!(to_gnome_accel("Ctrl+Alt+Equal").as_deref(), Some("<Control><Alt>equal"));
        assert_eq!(to_gnome_accel("Super+Shift+F5").as_deref(), Some("<Super><Shift>F5"));
        assert_eq!(to_gnome_accel("Ctrl+Alt+Up").as_deref(), Some("<Control><Alt>Up"));
        assert_eq!(to_gnome_accel("Ctrl+Shift+Space").as_deref(), Some("<Control><Shift>space"));
        assert_eq!(to_gnome_accel(""), None);
    }

    #[test]
    fn list_parsing() {
        assert!(parse_list("@as []").is_empty());
        assert_eq!(parse_list("['/a/', '/b/']"), vec!["/a/", "/b/"]);
    }
}
