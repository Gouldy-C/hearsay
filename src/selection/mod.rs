//! Getting the highlighted text out of whatever app has focus.
//!
//! Each platform tries an ordered chain of strategies (see PLAN.md §3):
//! * Windows: UI Automation → simulated copy (clipboard saved and restored).
//! * Linux:   AT-SPI → PRIMARY selection (Wayland data-control, then XWayland).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{Capturer, enable_accessibility, is_wayland};
#[cfg(windows)]
pub use windows::Capturer;

use std::sync::mpsc::{Sender, channel};

use crate::config::Capture as CaptureConfig;

#[derive(Debug, Clone)]
pub struct Captured {
    pub text: Option<String>,
    /// Which strategy produced the text, for the log and `doctor`.
    pub method: &'static str,
    /// The focused application (process name on Windows), if known.
    pub app: String,
    /// Why nothing was captured, if there's a specific reason.
    pub note: Option<String>,
}

impl Captured {
    pub fn none(app: String, note: Option<&str>) -> Self {
        Self { text: None, method: "none", app, note: note.map(str::to_string) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Selection,
    Clipboard,
}

/// Runs captures on a dedicated thread (UI Automation needs COM initialized
/// on the calling thread, and captures must not block the UI loop).
pub struct CaptureWorker {
    tx: Sender<Source>,
}

impl CaptureWorker {
    pub fn start(cfg: CaptureConfig, on_result: impl Fn(Source, Captured) + Send + 'static) -> Self {
        let (tx, rx) = channel::<Source>();
        std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                let mut capturer = Capturer::new(cfg);
                while let Ok(mut source) = rx.recv() {
                    // Collapse repeated presses that queued up while we were busy.
                    while let Ok(next) = rx.try_recv() {
                        source = next;
                    }
                    let started = std::time::Instant::now();
                    let result = match source {
                        Source::Selection => capturer.capture(),
                        Source::Clipboard => Captured {
                            text: capturer.read_clipboard(),
                            method: "clipboard",
                            app: String::new(),
                            note: None,
                        },
                    };
                    tracing::info!(
                        "capture {:?}: method={} app={} chars={} in {} ms{}",
                        source,
                        result.method,
                        result.app,
                        result.text.as_ref().map_or(0, |t| t.chars().count()),
                        started.elapsed().as_millis(),
                        result.note.as_ref().map(|n| format!(" ({n})")).unwrap_or_default(),
                    );
                    on_result(source, result);
                }
            })
            .expect("spawn capture thread");
        Self { tx }
    }

    pub fn request(&self, source: Source) {
        let _ = self.tx.send(source);
    }
}
