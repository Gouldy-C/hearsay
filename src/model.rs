//! Downloads and locates the Kokoro voice model (free, Apache-2.0).
//!
//! One ~350 MB download from the sherpa-onnx GitHub releases contains the model,
//! all male and female voices, and the pronunciation lexicon. The archive is
//! verified against a pinned SHA-256 before anything is extracted.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;

use crate::paths;

pub const NAME: &str = "kokoro-multi-lang-v1_0";
const URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2";
const SHA256: &str = "60703707bc05ccd48d60e1eb723f38b07d6e474795a0b6a588d7220400e0f7a4";
const SIZE: u64 = 349_886_476;
/// Only these files are needed; the archive also has Chinese data and espeak-ng data.
const KEEP: &[&str] = &["model.onnx", "voices.bin", "tokens.txt", "lexicon-us-en.txt", "LICENSE", "README.md"];

pub struct ModelFiles {
    pub dir: PathBuf,
}

impl ModelFiles {
    pub fn locate() -> Self {
        Self { dir: paths::models_dir().join(NAME) }
    }
    pub fn model(&self) -> PathBuf {
        self.dir.join("model.onnx")
    }
    pub fn voices(&self) -> PathBuf {
        self.dir.join("voices.bin")
    }
    pub fn tokens(&self) -> PathBuf {
        self.dir.join("tokens.txt")
    }
    pub fn lexicon(&self) -> PathBuf {
        self.dir.join("lexicon-us-en.txt")
    }
    pub fn is_installed(&self) -> bool {
        [self.model(), self.voices(), self.tokens(), self.lexicon()].iter().all(|p| p.is_file())
    }
}

/// Download, verify and extract the model. `progress(done, total)` is called as bytes arrive.
pub fn install(mut progress: impl FnMut(u64, u64)) -> Result<ModelFiles> {
    let files = ModelFiles::locate();
    if files.is_installed() {
        return Ok(files);
    }
    let dir = paths::models_dir();
    std::fs::create_dir_all(&dir)?;
    let archive = dir.join(format!("{NAME}.tar.bz2"));

    if !(archive.is_file() && sha256_file(&archive)? == SHA256) {
        let part = dir.join(format!("{NAME}.tar.bz2.part"));
        tracing::info!("downloading {URL}");
        let resp = ureq::get(URL).call().context("downloading the voice model")?;
        let total = resp.body().content_length().unwrap_or(SIZE);
        let mut reader = resp.into_body().into_with_config().limit(SIZE + 1_000_000).reader();
        let mut out = std::fs::File::create(&part)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut done = 0u64;
        let mut last_report = 0u64;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            done += n as u64;
            if done - last_report >= 4 << 20 || done == total {
                progress(done, total);
                last_report = done;
            }
        }
        out.flush()?;
        drop(out);
        let got = hex::encode(hasher.finalize());
        if got != SHA256 {
            let _ = std::fs::remove_file(&part);
            bail!("voice model download is corrupt (sha256 {got}, expected {SHA256}); please try again");
        }
        std::fs::rename(&part, &archive)?;
    }

    tracing::info!("extracting {}", archive.display());
    let staging = dir.join(format!("{NAME}.extracting"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(std::fs::File::open(&archive)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        // Only take top-level files we need (never trust archive paths).
        if path.components().count() == 2 && KEEP.contains(&name) {
            entry.unpack(staging.join(name))?;
        }
    }
    let _ = std::fs::remove_dir_all(&files.dir);
    std::fs::rename(&staging, &files.dir)?;
    std::fs::remove_file(&archive)?;
    if !files.is_installed() {
        bail!("voice model archive was missing files");
    }
    Ok(files)
}

fn sha256_file(path: &std::path::Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
