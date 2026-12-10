//! Talking to the running background service.
//!
//! The CLI, the GNOME keyboard shortcuts on Ubuntu, and second launches all send
//! one JSON line and read one JSON line back. The endpoint is per user: a named
//! pipe on Windows, a socket in `$XDG_RUNTIME_DIR` (mode 0700) on Linux.

use anyhow::{Context, Result};
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Request {
    Ping,
    /// Read the current selection (what the hotkey does).
    Speak,
    Say { text: String, voice: Option<String>, speed: Option<f32> },
    Stop,
    Pause,
    Faster,
    Slower,
    ReadClipboard,
    SetVoice { voice: String },
    ToggleVoice,
    SetSpeed { speed: f32 },
    Status,
    Quit,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Response {
    pub ok: bool,
    pub message: String,
}

impl Response {
    pub fn ok(message: impl Into<String>) -> Self {
        Self { ok: true, message: message.into() }
    }
    pub fn err(message: impl Into<String>) -> Self {
        Self { ok: false, message: message.into() }
    }
}

#[cfg(windows)]
fn name() -> std::io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
    format!("hearsay-{user}").to_ns_name::<GenericNamespaced>()
}

#[cfg(unix)]
pub fn socket_path() -> std::path::PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => std::path::PathBuf::from(dir).join("hearsay.sock"),
        None => {
            let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
            std::env::temp_dir().join(format!("hearsay-{user}.sock"))
        }
    }
}

#[cfg(unix)]
fn name() -> std::io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    socket_path().to_fs_name::<GenericFilePath>()
}

/// Send one request to the running service.
pub fn send(req: &Request) -> Result<Response> {
    let stream = Stream::connect(name()?).context("the hearsay service is not running")?;
    let mut conn = BufReader::new(stream);
    let mut line = serde_json::to_string(req)?;
    line.push('\n');
    conn.get_mut().write_all(line.as_bytes())?;
    let mut reply = String::new();
    conn.read_line(&mut reply)?;
    Ok(serde_json::from_str(reply.trim())?)
}

pub fn is_running() -> bool {
    matches!(send(&Request::Ping), Ok(r) if r.ok)
}

/// Serve requests on a background thread. `handler` must always return.
pub fn serve(handler: impl Fn(Request) -> Response + Send + 'static) -> Result<()> {
    let listener = ListenerOptions::new()
        .name(name()?)
        .try_overwrite(true)
        .create_sync()
        .context("creating the IPC endpoint")?;
    std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for conn in listener.incoming() {
            let conn = match conn {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("ipc accept: {e}");
                    continue;
                }
            };
            let mut conn = BufReader::new(conn);
            let mut line = String::new();
            if conn.read_line(&mut line).is_err() {
                continue;
            }
            let resp = match serde_json::from_str::<Request>(line.trim()) {
                Ok(req) => handler(req),
                Err(e) => Response::err(format!("bad request: {e}")),
            };
            let mut out = serde_json::to_string(&resp).unwrap_or_default();
            out.push('\n');
            let _ = conn.get_mut().write_all(out.as_bytes());
        }
    })?;
    Ok(())
}
