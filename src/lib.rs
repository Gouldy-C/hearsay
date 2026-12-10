//! hearsay: highlight text in any application, press a hotkey, and hear it
//! read aloud by a natural-sounding local neural voice (Kokoro).

pub mod cli;
pub mod config;
pub mod daemon;
pub mod ipc;
pub mod model;
pub mod normalize;
pub mod paths;
pub mod phonemizer;
pub mod platform;
pub mod selection;
pub mod speech;
pub mod text;
pub mod tray;
pub mod voices;

/// Log to stderr, and also to the log file when running as the background service.
pub fn init_logging(to_file: bool) {
    use tracing_subscriber::{EnvFilter, fmt};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(if to_file { "info" } else { "warn" })
    });
    if to_file {
        let _ = std::fs::create_dir_all(paths::data_dir());
        if let Ok(file) = std::fs::File::create(paths::log_file()) {
            let _ = fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .try_init();
            return;
        }
    }
    let _ = fmt().with_env_filter(filter).with_writer(std::io::stderr).try_init();
}
