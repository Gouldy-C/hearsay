//! Windowless launcher for the background service, used at login and by
//! `hearsay start`, so no console window appears on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    hearsay::init_logging(true);
    if let Err(e) = hearsay::daemon::run() {
        tracing::error!("{e:#}");
        std::process::exit(1);
    }
}
