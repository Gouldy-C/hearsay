//! Linux (Ubuntu) selection capture.
//!
//! Ubuntu 26.04 is Wayland-only and GNOME has no clipboard data-control
//! protocol, so the main path is AT-SPI over D-Bus:
//!
//! 1. AT-SPI: a background task watches focus and text-selection events; on
//!    capture we ask the most recent object for its selected text.
//! 2. PRIMARY selection via `wl-paste --primary` (KDE, Sway, Hyprland…).
//! 3. PRIMARY selection via X11/XWayland (X11 apps; Xorg sessions on 24.04).
//!
//! On an Xorg session PRIMARY comes first, since every X11 app sets it.

use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use atspi::events::object::{StateChangedEvent, TextSelectionChangedEvent};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::text::TextProxy;
use atspi::zbus::proxy::CacheProperties;
use atspi::{AccessibilityConnection, Role, State};
use futures_lite::StreamExt;

use super::Captured;
use crate::config::Capture as CaptureConfig;

#[derive(Clone, Debug)]
struct ObjectId {
    bus: String,
    path: String,
    at: Instant,
}

#[derive(Default)]
struct Tracked {
    focused: Option<ObjectId>,
    selection_changed: Option<ObjectId>,
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}

pub struct Capturer {
    cfg: CaptureConfig,
    rt: tokio::runtime::Runtime,
    conn: Option<Arc<AccessibilityConnection>>,
    tracked: Arc<Mutex<Tracked>>,
}

impl Capturer {
    pub fn new(cfg: CaptureConfig) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        let conn = if cfg.use_accessibility {
            match rt.block_on(AccessibilityConnection::new()) {
                Ok(c) => {
                    let c = Arc::new(c);
                    rt.spawn(track_events(c.clone(), tracked.clone()));
                    Some(c)
                }
                Err(e) => {
                    tracing::warn!("AT-SPI unavailable ({e}); falling back to the PRIMARY selection");
                    None
                }
            }
        } else {
            None
        };
        Self { cfg, rt, conn, tracked }
    }

    pub fn capture(&mut self) -> Captured {
        let app = String::new();
        let wayland = is_wayland();

        if !wayland && self.cfg.use_primary_selection {
            if let Some(t) = x11_selection(Selection::Primary) {
                return Captured { text: Some(t), method: "x11-primary", app, note: None };
            }
        }
        if let Some(conn) = &self.conn {
            let candidates = {
                let t = self.tracked.lock().unwrap();
                let mut c: Vec<ObjectId> = [t.selection_changed.clone(), t.focused.clone()].into_iter().flatten().collect();
                c.sort_by_key(|o| std::cmp::Reverse(o.at));
                c
            };
            for obj in candidates {
                let fut = selected_text(conn.clone(), obj.bus.clone(), obj.path.clone());
                match self.rt.block_on(async { tokio::time::timeout(Duration::from_millis(600), fut).await }) {
                    Ok(Ok(Selected::Text(t))) => return Captured { text: Some(t), method: "at-spi", app, note: None },
                    Ok(Ok(Selected::Password)) => return Captured::none(app, Some("password field")),
                    Ok(Ok(Selected::Nothing)) => {}
                    Ok(Err(e)) => tracing::debug!("at-spi query failed: {e}"),
                    Err(_) => tracing::debug!("at-spi query timed out"),
                }
            }
        }
        if wayland && self.cfg.use_primary_selection {
            if let Some(t) = wl_paste(true) {
                return Captured { text: Some(t), method: "wayland-primary", app, note: None };
            }
            if let Some(t) = x11_selection(Selection::Primary) {
                return Captured { text: Some(t), method: "xwayland-primary", app, note: None };
            }
        }
        if self.cfg.allow_simulated_copy {
            tracing::info!("simulated copy is not implemented on Linux yet");
        }
        Captured::none(app, None)
    }

    pub fn read_clipboard(&mut self) -> Option<String> {
        if is_wayland() {
            wl_paste(false).or_else(|| x11_selection(Selection::Clipboard))
        } else {
            x11_selection(Selection::Clipboard)
        }
    }
}

/// Turn on the session's accessibility support so that toolkits (Chromium,
/// Electron, Firefox) expose their text to AT-SPI.
pub fn enable_accessibility() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
    if let Ok(rt) = rt {
        if let Err(e) = rt.block_on(atspi::connection::set_session_accessibility(true)) {
            tracing::warn!("could not enable session accessibility: {e}");
        }
    }
    // GNOME's switch that Chromium-based apps look at.
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "toolkit-accessibility", "true"])
        .stderr(Stdio::null())
        .status();
}

async fn track_events(conn: Arc<AccessibilityConnection>, tracked: Arc<Mutex<Tracked>>) {
    if let Err(e) = conn.register_event::<StateChangedEvent>().await {
        tracing::warn!("at-spi: cannot watch focus: {e}");
    }
    if let Err(e) = conn.register_event::<TextSelectionChangedEvent>().await {
        tracing::warn!("at-spi: cannot watch selections: {e}");
    }
    let mut events = std::pin::pin!(conn.event_stream());
    while let Some(ev) = events.next().await {
        let Ok(ev) = ev else { continue };
        if let Ok(e) = StateChangedEvent::try_from(ev.clone()) {
            if e.state == State::Focused && e.enabled {
                if let Some(bus) = e.item.name_as_str() {
                    let id = ObjectId { bus: bus.to_string(), path: e.item.path_as_str().to_string(), at: Instant::now() };
                    tracked.lock().unwrap().focused = Some(id);
                }
            }
        } else if let Ok(e) = TextSelectionChangedEvent::try_from(ev) {
            if let Some(bus) = e.item.name_as_str() {
                let id = ObjectId { bus: bus.to_string(), path: e.item.path_as_str().to_string(), at: Instant::now() };
                tracked.lock().unwrap().selection_changed = Some(id);
            }
        }
    }
}

enum Selected {
    Text(String),
    Password,
    Nothing,
}

async fn selected_text(conn: Arc<AccessibilityConnection>, bus: String, path: String) -> atspi::zbus::Result<Selected> {
    let c = conn.connection();
    let accessible = AccessibleProxy::builder(c)
        .destination(bus.as_str())?
        .path(path.as_str())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    if accessible.get_role().await? == Role::PasswordText {
        return Ok(Selected::Password);
    }
    let text = TextProxy::builder(c)
        .destination(bus.as_str())?
        .path(path.as_str())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let n = text.get_n_selections().await?;
    let mut parts = Vec::new();
    for i in 0..n {
        let (start, end) = text.get_selection(i).await?;
        if end > start {
            parts.push(text.get_text(start, end).await?);
        }
    }
    let joined = parts.join("\n");
    Ok(if joined.trim().is_empty() { Selected::Nothing } else { Selected::Text(joined) })
}

/// `wl-paste` (wl-clipboard) works where the compositor offers data-control
/// (KDE Plasma 6, Sway, Hyprland). On GNOME it fails fast.
fn wl_paste(primary: bool) -> Option<String> {
    let mut cmd = Command::new("wl-paste");
    cmd.args(["--no-newline", "--type", "text"]);
    if primary {
        cmd.arg("--primary");
    }
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn().ok()?;
    let deadline = Instant::now() + Duration::from_millis(400);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return None,
        }
    }
    let out = child.wait_with_output().ok()?;
    String::from_utf8(out.stdout).ok().filter(|s| !s.trim().is_empty())
}

#[derive(Clone, Copy)]
enum Selection {
    Primary,
    Clipboard,
}

fn x11_selection(which: Selection) -> Option<String> {
    std::env::var_os("DISPLAY")?;
    let cb = x11_clipboard::Clipboard::new().ok()?;
    let atoms = &cb.getter.atoms;
    let sel = match which {
        Selection::Primary => atoms.primary,
        Selection::Clipboard => atoms.clipboard,
    };
    let data = cb.load(sel, atoms.utf8_string, atoms.property, Duration::from_millis(300)).ok()?;
    String::from_utf8(data).ok().filter(|s| !s.trim().is_empty())
}
