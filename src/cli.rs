//! Command-line interface. Most commands talk to the running background
//! service; `say`, `samples` and `phonemes` also work without it.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::ipc::{self, Request};
use crate::model::{self, ModelFiles};
use crate::speech::{Engine, Speech, SpeechOptions, Status};
use crate::{daemon, paths, platform, text, voices};

#[derive(Parser)]
#[command(name = "hearsay", version, about = "Highlight text anywhere, press Ctrl+Alt+S, and hear it read aloud by a natural local voice.")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the background service in this terminal (default).
    Run,
    /// Start the background service and return.
    Start,
    /// Stop the background service.
    Quit,
    /// Read the currently selected text (what the hotkey does).
    Speak,
    /// Read text aloud: `say "hello"`, `say --file notes.txt`, or `say -` for stdin.
    Say {
        text: Vec<String>,
        #[arg(long)]
        file: Option<PathBuf>,
        /// Voice id or name, e.g. am_michael or Michael.
        #[arg(long)]
        voice: Option<String>,
    },
    /// Stop reading.
    Stop,
    /// Pause or resume reading.
    Pause,
    /// Speak faster.
    Faster,
    /// Speak slower.
    Slower,
    /// Read the clipboard.
    ReadClipboard,
    /// Switch between the featured female and male voice.
    ToggleVoice,
    /// List the available voices.
    Voices,
    /// Show the current voice, or switch to another one.
    Voice { name: Option<String> },
    /// Set the speaking speed (0.5 – 2.0).
    Speed { value: f32 },
    /// Download the voice model (done automatically on first run).
    InstallModel,
    /// Write WAV samples of voices so you can compare them.
    Samples {
        #[arg(long, default_value = "voice-samples")]
        out: PathBuf,
        /// Every voice instead of a shortlist.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        text: Option<String>,
    },
    /// Show how text will be pronounced (debugging).
    Phonemes { text: Vec<String> },
    /// Check the setup and report problems.
    Doctor,
    /// Turn start-at-login on or off.
    Autostart {
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Linux/GNOME: create (or --remove) the keyboard shortcuts.
    SetupShortcuts {
        #[arg(long)]
        remove: bool,
    },
    /// Status of the running service.
    Status,
    /// Install for this user: copy the program to a permanent place, add it to
    /// the Start Menu / app menu, download the voice, start at login, and start it now.
    Install,
    /// Remove the installed program (add --purge to also delete settings and the voice model).
    Uninstall {
        #[arg(long)]
        purge: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum OnOff {
    On,
    Off,
}

const SAMPLE_TEXT: &str = "Hello! I can read any text you highlight. On December 10th, 2026, \
    the report said sales grew by 12.5%, to about $3.2 million. Isn't that remarkable?";

pub fn main() -> Result<()> {
    let cli = Cli::parse();
    let cmd = cli.cmd.unwrap_or(Cmd::Run);
    if !matches!(cmd, Cmd::Run) {
        crate::init_logging(false);
    }
    match cmd {
        Cmd::Run => {
            crate::init_logging(true);
            println!("Hearsay is running. Highlight text anywhere and press Ctrl+Alt+S. (Ctrl+C here to quit.)");
            println!("Log: {}", paths::log_file().display());
            daemon::run()
        }
        Cmd::Start => {
            if ipc::is_running() {
                println!("Already running.");
                return Ok(());
            }
            start_and_wait()?;
            println!("Started. Highlight text anywhere and press {}.", Config::load()?.hotkeys.speak);
            Ok(())
        }
        Cmd::Quit => send(Request::Quit, false),
        Cmd::Speak => send(Request::Speak, true),
        Cmd::Stop => send(Request::Stop, false),
        Cmd::Pause => send(Request::Pause, false),
        Cmd::Faster => send(Request::Faster, false),
        Cmd::Slower => send(Request::Slower, false),
        Cmd::ReadClipboard => send(Request::ReadClipboard, true),
        Cmd::ToggleVoice => send(Request::ToggleVoice, true),
        Cmd::Status => send(Request::Status, false),
        Cmd::Say { text, file, voice } => say(text, file, voice),
        Cmd::Voices => {
            let cfg = Config::load()?;
            println!("{:<12} {:<10} {:<8} {:<7}", "ID", "NAME", "GENDER", "ACCENT");
            for v in voices::VOICES {
                let mut tags = Vec::new();
                if v.id == cfg.speech.voice {
                    tags.push("current");
                }
                if v.id == cfg.speech.featured_female || v.id == cfg.speech.featured_male {
                    tags.push("featured");
                }
                println!(
                    "{:<12} {:<10} {:<8} {:<7} {}",
                    v.id,
                    v.name,
                    format!("{:?}", v.gender).to_lowercase(),
                    format!("{:?}", v.accent),
                    tags.join(", ")
                );
            }
            Ok(())
        }
        Cmd::Voice { name: None } => {
            let cfg = Config::load()?;
            let v = voices::resolve(&cfg.speech.voice);
            println!("{} — {}", v.id, v.label());
            Ok(())
        }
        Cmd::Voice { name: Some(name) } => {
            let Some(v) = voices::find(&name) else { bail!("unknown voice {name:?}; run `hearsay voices`") };
            if ipc::is_running() {
                return send(Request::SetVoice { voice: v.id.into() }, false);
            }
            let mut cfg = Config::load()?;
            cfg.speech.voice = v.id.into();
            match v.gender {
                voices::Gender::Female => cfg.speech.featured_female = v.id.into(),
                voices::Gender::Male => cfg.speech.featured_male = v.id.into(),
            }
            cfg.save()?;
            println!("voice {}", v.label());
            Ok(())
        }
        Cmd::Speed { value } => {
            if ipc::is_running() {
                return send(Request::SetSpeed { speed: value }, false);
            }
            let mut cfg = Config::load()?;
            cfg.speech.speed = value.clamp(0.5, 2.0);
            cfg.save()?;
            println!("speed {:.2}×", cfg.speech.speed);
            Ok(())
        }
        Cmd::InstallModel => install_model().map(|_| ()),
        Cmd::Samples { out, all, text } => samples(out, all, text),
        Cmd::Phonemes { text } => {
            let files = installed_model()?;
            let engine = Engine::load(&files, 1)?;
            let text = text.join(" ");
            for chunk in text::chunks(&text::clean(&text, &Config::load()?.text), 12) {
                println!("{chunk}\n  → {}", engine.phonemes(&chunk));
            }
            Ok(())
        }
        Cmd::Doctor => doctor(),
        Cmd::Autostart { state } => {
            platform::set_autostart(matches!(state, OnOff::On))?;
            println!("Start at login: {}", if platform::autostart_enabled() { "on" } else { "off" });
            Ok(())
        }
        Cmd::SetupShortcuts { remove } => setup_shortcuts(remove),
        Cmd::Install => install(),
        Cmd::Uninstall { purge } => uninstall(purge),
    }
}

fn exe_name(stem: &str) -> String {
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

fn stop_service_and_wait() {
    if ipc::is_running() {
        let _ = ipc::send(&Request::Quit);
        let deadline = Instant::now() + Duration::from_secs(5);
        while ipc::is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        // Give the process a moment to exit and release its executable.
        std::thread::sleep(Duration::from_millis(800));
    }
}

fn run_installed(dir: &std::path::Path, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(dir.join(exe_name("hearsay"))).args(args).status()?;
    if !status.success() {
        bail!("`hearsay {}` failed", args.join(" "));
    }
    Ok(())
}

fn install() -> Result<()> {
    let src = std::env::current_exe()?.parent().context("exe has no folder")?.to_path_buf();
    // Installed by a package manager (.deb → /usr/bin): use it where it is.
    let system_package = cfg!(target_os = "linux") && src.starts_with("/usr");
    let dir = if system_package { src.clone() } else { platform::install_dir() };
    println!("Installing Hearsay to {}", dir.display());
    stop_service_and_wait();
    std::fs::create_dir_all(&dir)?;
    for stem in ["hearsay", "hearsayw"] {
        if system_package {
            break;
        }
        let from = src.join(exe_name(stem));
        let to = dir.join(exe_name(stem));
        if !from.is_file() {
            bail!("{} is missing; keep it next to {}", from.display(), exe_name("hearsay"));
        }
        if dunce_eq(&from, &to) {
            continue;
        }
        std::fs::copy(&from, &to).with_context(|| format!("copying to {}", to.display()))?;
    }
    if !system_package {
        platform::post_install(&dir)?;
    }
    // Use the installed copy from here on, so autostart points at it.
    run_installed(&dir, &["install-model"])?;
    run_installed(&dir, &["autostart", "on"])?;
    run_installed(&dir, &["start"])?;
    println!();
    println!("Done! Hearsay is running (look for the speaker icon in the system tray).");
    println!("Highlight text anywhere and press Ctrl+Alt+S. It will start automatically when you log in.");
    if cfg!(windows) {
        println!("It's in the Start Menu as \"Hearsay\". New terminals can run `hearsay` commands.");
    }
    Ok(())
}

fn dunce_eq(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn uninstall(purge: bool) -> Result<()> {
    let dir = platform::install_dir();
    stop_service_and_wait();
    platform::set_autostart(false)?;
    platform::pre_uninstall(&dir)?;
    if purge {
        let _ = std::fs::remove_dir_all(paths::config_dir());
        let _ = std::fs::remove_dir_all(paths::data_dir());
        println!("Removed settings and the voice model.");
    }
    if dir.join(exe_name("hearsay")).exists() {
        platform::remove_dir_after_exit(&dir)?;
    }
    println!("Hearsay has been uninstalled.");
    if !purge {
        println!("Settings and the voice model were kept; run `hearsay uninstall --purge` to delete them too.");
    }
    Ok(())
}

fn start_and_wait() -> Result<()> {
    platform::start_service_detached()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if ipc::is_running() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("the service did not start; see {}", paths::log_file().display())
}

/// Send a command; optionally start the service first if it isn't running.
fn send(req: Request, autostart: bool) -> Result<()> {
    if !ipc::is_running() {
        if !autostart {
            bail!("the hearsay service is not running (start it with `hearsay start`)");
        }
        start_and_wait()?;
    }
    let resp = ipc::send(&req)?;
    if resp.ok {
        println!("{}", resp.message);
        Ok(())
    } else {
        bail!(resp.message)
    }
}

fn installed_model() -> Result<ModelFiles> {
    let files = ModelFiles::locate();
    if files.is_installed() { Ok(files) } else { install_model() }
}

fn install_model() -> Result<ModelFiles> {
    let files = ModelFiles::locate();
    if files.is_installed() {
        println!("Voice model already installed at {}", files.dir.display());
        return Ok(files);
    }
    println!("Downloading the Kokoro voice model (~350 MB, one time)…");
    let files = model::install(|done, total| {
        eprint!("\r  {:>3}%  {:.0} / {:.0} MB", done * 100 / total.max(1), done as f64 / 1e6, total as f64 / 1e6);
    })?;
    eprintln!();
    println!("Installed to {}", files.dir.display());
    Ok(files)
}

fn say(words: Vec<String>, file: Option<PathBuf>, voice: Option<String>) -> Result<()> {
    let raw = if let Some(f) = file {
        std::fs::read_to_string(&f).with_context(|| format!("reading {}", f.display()))?
    } else if words.len() == 1 && words[0] == "-" || words.is_empty() {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        s
    } else {
        words.join(" ")
    };
    if let Some(v) = &voice {
        if voices::find(v).is_none() {
            bail!("unknown voice {v:?}; run `hearsay voices`");
        }
    }
    if ipc::is_running() {
        let resp = ipc::send(&Request::Say { text: raw, voice, speed: None })?;
        if !resp.ok {
            bail!(resp.message);
        }
        return Ok(());
    }
    // No service: speak in this process.
    let cfg = Config::load()?;
    let text = text::clean(&raw, &cfg.text);
    if text.is_empty() {
        return Ok(());
    }
    let files = installed_model()?;
    let v = voices::resolve(voice.as_deref().unwrap_or(&cfg.speech.voice));
    let speech = Speech::start(
        files,
        SpeechOptions {
            sid: v.sid,
            speed: cfg.speech.speed,
            volume: cfg.speech.volume,
            threads: cfg.speech.threads,
            first_chunk_words: cfg.speech.first_chunk_words,
            lead_in_ms: cfg.speech.lead_in_ms,
            bluetooth_lead_in_ms: cfg.speech.bluetooth_lead_in_ms,
            keep_awake_secs: cfg.speech.keep_awake_secs,
        },
    );
    speech.speak(text);
    let mut started = false;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        match speech.status() {
            (Status::Failed, e) => bail!(e.unwrap_or_default()),
            (Status::Loading, _) => continue,
            (Status::Ready, _) => {}
        }
        let speaking = speech.is_speaking();
        if speaking {
            started = true;
        } else if started {
            break;
        }
    }
    // Let the audio device drain.
    std::thread::sleep(Duration::from_millis(150));
    Ok(())
}

fn samples(out: PathBuf, all: bool, text: Option<String>) -> Result<()> {
    let files = installed_model()?;
    let cfg = Config::load()?;
    let engine = Engine::load(&files, cfg.speech.threads)?;
    std::fs::create_dir_all(&out)?;
    let text = text.unwrap_or_else(|| SAMPLE_TEXT.to_string());
    let chunks = text::chunks(&text::clean(&text, &cfg.text), 1000);
    let shortlist = ["af_heart", "af_bella", "af_nicole", "bf_emma", "am_michael", "am_fenrir", "am_puck", "bm_george", "bm_fable"];
    let list: Vec<_> = voices::VOICES.iter().filter(|v| all || shortlist.contains(&v.id)).collect();
    for v in list {
        let started = Instant::now();
        let mut samples = Vec::new();
        for chunk in &chunks {
            samples.extend(engine.synthesize(chunk, v.sid, cfg.speech.speed, || true).unwrap_or_default());
        }
        let path = out.join(format!("{}.wav", v.id));
        crate::speech::write_wav(&path, &samples, engine.sample_rate)?;
        println!(
            "{:<12} {:<26} {:>5.1}s audio in {:>4.2}s  → {}",
            v.id,
            v.label(),
            samples.len() as f32 / engine.sample_rate as f32,
            started.elapsed().as_secs_f32(),
            path.display()
        );
    }
    Ok(())
}

fn setup_shortcuts(remove: bool) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        if remove {
            platform::set_gnome_shortcuts(None)?;
            println!("Removed the GNOME shortcuts.");
        } else {
            let cfg = Config::load()?;
            platform::set_gnome_shortcuts(Some(&cfg.hotkeys))?;
            println!("Created GNOME shortcuts (Settings → Keyboard → Custom Shortcuts):");
            for (cmd, binding, _) in platform::shortcut_entries(&cfg.hotkeys) {
                if !binding.is_empty() {
                    println!("  {binding:<16} hearsay {cmd}");
                }
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = remove;
        println!("Not needed here: on Windows the service registers its hotkeys itself.");
        Ok(())
    }
}

fn doctor() -> Result<()> {
    let ok = |b: bool| if b { "ok " } else { "!! " };
    println!("hearsay {}  ({})", env!("CARGO_PKG_VERSION"), platform::describe_session());
    let cfg_path = paths::config_file();
    let cfg = Config::load();
    println!("{} settings      {}", ok(cfg.is_ok()), cfg_path.display());
    if let Err(e) = &cfg {
        println!("     {e:#}");
    }
    let cfg = cfg.unwrap_or_default();
    let files = ModelFiles::locate();
    println!(
        "{} voice model   {}{}",
        ok(files.is_installed()),
        files.dir.display(),
        if files.is_installed() { "" } else { "  (missing: run `hearsay install-model`)" }
    );
    println!(
        "{} pronunciation {}",
        ok(true),
        if cfg!(feature = "espeak") { "lexicon + espeak-ng for unknown words" } else { "lexicon only (unknown words are spelled out)" }
    );
    let v = voices::resolve(&cfg.speech.voice);
    println!(
        "{} voice         {} — featured: {} / {}",
        ok(voices::find(&cfg.speech.voice).is_some()),
        v.label(),
        voices::resolve(&cfg.speech.featured_female).label(),
        voices::resolve(&cfg.speech.featured_male).label()
    );
    let audio = rodio::DeviceSinkBuilder::open_default_sink().map(|mut d| {
        d.log_on_drop(false);
        d
    });
    println!("{} audio output  {}", ok(audio.is_ok()), audio.as_ref().map(|_| "default device".to_string()).unwrap_or_else(|e| e.to_string()));
    drop(audio);
    let running = ipc::is_running();
    println!("{} service       {}", ok(running), if running { "running" } else { "not running (`hearsay start`)" });
    println!("{} start at login {}", ok(true), if platform::autostart_enabled() { "on" } else { "off" });

    #[cfg(windows)]
    {
        println!("{} hotkeys       {} (registered by the service)", ok(true), cfg.hotkeys.speak);
    }
    #[cfg(target_os = "linux")]
    {
        if platform::is_gnome() {
            let installed = platform::gnome_shortcuts_installed();
            println!("{} hotkeys       GNOME custom shortcuts {}", ok(installed), if installed { "installed" } else { "missing (`hearsay setup-shortcuts`)" });
        } else if platform::is_wayland() {
            println!("!!  hotkeys       bind `hearsay speak` to a key in your desktop's keyboard settings");
        } else {
            println!("{} hotkeys       X11 global hotkeys", ok(true));
        }
        let wl = std::process::Command::new("wl-paste").arg("--version").output().is_ok();
        println!("{} wl-paste      {}", ok(wl || !platform::is_wayland()), if wl { "available" } else { "not installed (optional: sudo apt install wl-clipboard)" });
        println!("{} X display     {}", ok(std::env::var_os("DISPLAY").is_some()), std::env::var("DISPLAY").unwrap_or_else(|_| "none".into()));
    }
    Ok(())
}
