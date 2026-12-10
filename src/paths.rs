//! Where files live.
//!
//! | What   | Windows                         | Linux / Ubuntu                   |
//! |--------|---------------------------------|----------------------------------|
//! | config | `%APPDATA%\hearsay`       | `~/.config/hearsay`        |
//! | data   | `%LOCALAPPDATA%\hearsay`  | `~/.local/share/hearsay`   |

use std::path::PathBuf;

const APP: &str = "hearsay";

fn base() -> directories::BaseDirs {
    directories::BaseDirs::new().expect("could not determine the home directory")
}

pub fn config_dir() -> PathBuf {
    base().config_dir().join(APP)
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn data_dir() -> PathBuf {
    base().data_local_dir().join(APP)
}

pub fn models_dir() -> PathBuf {
    data_dir().join("models")
}

pub fn log_file() -> PathBuf {
    data_dir().join("hearsay.log")
}
