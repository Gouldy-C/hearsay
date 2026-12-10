//! OS integration that isn't selection capture: start at login, opening files,
//! launching the background service, and (Linux) GNOME keyboard shortcuts.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

use anyhow::Result;
use std::path::PathBuf;

/// The windowless service binary installed next to the CLI (`hearsayw`).
pub fn service_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let name = if cfg!(windows) { "hearsayw.exe" } else { "hearsayw" };
    let sibling = exe.with_file_name(name);
    Ok(if sibling.is_file() { sibling } else { exe })
}

/// Start the background service without tying it to this terminal.
/// (Windows has its own version that also stops handle inheritance.)
#[cfg(not(windows))]
pub fn start_service_detached() -> Result<()> {
    use anyhow::Context;
    let exe = service_exe()?;
    let mut cmd = std::process::Command::new(&exe);
    if exe.file_stem().is_some_and(|s| s == "hearsay") {
        cmd.arg("run");
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    detach(&mut cmd);
    cmd.spawn().with_context(|| format!("starting {}", exe.display()))?;
    Ok(())
}
