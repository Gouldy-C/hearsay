//! The background service: hotkeys, tray, IPC, capture and speech, joined by
//! one event loop on the main thread (Windows needs tray and hotkey messages
//! pumped on the thread that created them).

use anyhow::Result;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use crate::config::Config;
use crate::ipc::{self, Request, Response};
use crate::model::{self, ModelFiles};
use crate::selection::{CaptureWorker, Captured, Source};
use crate::speech::{Speech, SpeechOptions, Status};
use crate::tray::{HotkeySlot, MenuAction, Setting, Tray};
use crate::{paths, platform, text, voices};

enum Event {
    Ipc(Request, Sender<Response>),
    Hotkey(u32),
    Menu(tray_icon::menu::MenuId),
    Captured(Source, Captured),
    ModelProgress(u64, u64),
    ModelInstalled(Result<(), String>),
}

/// How long a status-line note stays visible.
const NOTE_DURATION: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug)]
enum Action {
    Speak,
    Stop,
    Pause,
    Faster,
    Slower,
    ReadClipboard,
    ToggleVoice,
}

struct App {
    cfg: Config,
    tx: Sender<Event>,
    speech: Option<Speech>,
    capture: CaptureWorker,
    tray: Option<Tray>,
    hotkeys: Hotkeys,
    last_status: Option<(Status, Option<String>)>,
    /// While set, the status line shows a note (e.g. a hotkey conflict) instead of "Ready".
    note_until: Option<std::time::Instant>,
    quit: bool,
}

pub fn run() -> Result<()> {
    if ipc::is_running() {
        tracing::info!("already running");
        println!("Hearsay is already running.");
        return Ok(());
    }
    let cfg = Config::load().unwrap_or_else(|e| {
        tracing::error!("{e:#}; using default settings");
        Config::default()
    });
    let (tx, rx) = channel::<Event>();

    let ipc_tx = tx.clone();
    ipc::serve(move |req| {
        let (rtx, rrx) = channel();
        if ipc_tx.send(Event::Ipc(req, rtx)).is_err() {
            return Response::err("shutting down");
        }
        rrx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Response::err("timed out"))
    })?;

    let cap_tx = tx.clone();
    let capture = CaptureWorker::start(cfg.capture.clone(), move |source, captured| {
        let _ = cap_tx.send(Event::Captured(source, captured));
    });

    #[cfg(target_os = "linux")]
    if cfg.linux.enable_accessibility {
        std::thread::spawn(crate::selection::enable_accessibility);
    }

    #[cfg(windows)]
    platform::sync_menu_theme();
    let menu_tx = tx.clone();
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: tray_icon::menu::MenuEvent| {
        let _ = menu_tx.send(Event::Menu(e.id));
    })));
    let tray = match Tray::new(&cfg, platform::autostart_enabled()) {
        Ok(t) => Some(t),
        Err(e) => {
            tracing::warn!("no tray icon: {e:#}");
            None
        }
    };

    let hotkeys = install_hotkeys(&cfg, tx.clone());

    let mut app = App { cfg, tx: tx.clone(), speech: None, capture, tray, hotkeys, last_status: None, note_until: None, quit: false };
    app.start_speech_or_download();

    tracing::info!("running; {} reads the selection", app.cfg.hotkeys.speak);
    event_loop(&mut app, &rx);

    if let Some(s) = &app.speech {
        s.stop();
    }
    tracing::info!("exiting");
    Ok(())
}

#[cfg(windows)]
fn event_loop(app: &mut App, rx: &Receiver<Event>) {
    let mut last_theme_check = std::time::Instant::now();
    while !app.quit {
        platform::pump_messages(Duration::from_millis(30));
        while let Ok(ev) = rx.try_recv() {
            app.handle(ev);
        }
        app.refresh_status();
        // Follow light/dark theme changes for the tray menu.
        if last_theme_check.elapsed() > Duration::from_secs(1) {
            platform::sync_menu_theme();
            last_theme_check = std::time::Instant::now();
        }
    }
}

#[cfg(not(windows))]
fn event_loop(app: &mut App, rx: &Receiver<Event>) {
    while !app.quit {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(200)) {
            app.handle(ev);
            while let Ok(ev) = rx.try_recv() {
                app.handle(ev);
            }
        }
        app.refresh_status();
    }
}

// ------------------------------------------------------------------ hotkeys

struct Hotkeys {
    manager: Option<global_hotkey::GlobalHotKeyManager>,
    registered: Vec<global_hotkey::hotkey::HotKey>,
    map: Vec<(u32, Action)>,
    /// Hotkeys that couldn't be registered (usually taken by another app).
    failed: Vec<String>,
}

impl Hotkeys {
    fn none() -> Self {
        Self { manager: None, registered: Vec::new(), map: Vec::new(), failed: Vec::new() }
    }

    fn action(&self, id: u32) -> Option<Action> {
        self.map.iter().find(|(i, _)| *i == id).map(|(_, a)| *a)
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        if let Some(m) = &self.manager {
            let _ = m.unregister_all(&self.registered);
        }
    }
}

fn hotkey_list(cfg: &Config) -> Vec<(&str, Action)> {
    let h = &cfg.hotkeys;
    vec![
        (h.speak.as_str(), Action::Speak),
        (h.stop.as_str(), Action::Stop),
        (h.pause.as_str(), Action::Pause),
        (h.faster.as_str(), Action::Faster),
        (h.slower.as_str(), Action::Slower),
        (h.read_clipboard.as_str(), Action::ReadClipboard),
        (h.toggle_voice.as_str(), Action::ToggleVoice),
    ]
}

fn install_hotkeys(cfg: &Config, tx: Sender<Event>) -> Hotkeys {
    #[cfg(target_os = "linux")]
    {
        if platform::is_gnome() && cfg.linux.manage_gnome_shortcuts {
            match platform::set_gnome_shortcuts(Some(&cfg.hotkeys)) {
                Ok(()) => tracing::info!("GNOME keyboard shortcuts installed"),
                Err(e) => tracing::error!("could not create GNOME shortcuts: {e:#}"),
            }
            return Hotkeys::none();
        }
        if platform::is_wayland() {
            tracing::warn!(
                "this Wayland desktop doesn't allow global hotkeys; bind a custom shortcut to `hearsay speak` in your desktop settings"
            );
            return Hotkeys::none();
        }
    }
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            tracing::error!("global hotkeys unavailable: {e}");
            return Hotkeys::none();
        }
    };
    let (mut map, mut registered, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for (spec, action) in hotkey_list(cfg) {
        if spec.trim().is_empty() {
            continue;
        }
        match spec.parse::<HotKey>() {
            Ok(hk) => match manager.register(hk) {
                Ok(()) => {
                    map.push((hk.id(), action));
                    registered.push(hk);
                }
                Err(e) => {
                    tracing::error!("hotkey {spec} for {action:?} is unavailable (in use by another app?): {e}");
                    failed.push(spec.to_string());
                }
            },
            Err(e) => {
                tracing::error!("invalid hotkey {spec:?}: {e}");
                failed.push(spec.to_string());
            }
        }
    }
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state() == HotKeyState::Pressed {
            let _ = tx.send(Event::Hotkey(e.id()));
        }
    }));
    Hotkeys { manager: Some(manager), registered, map, failed }
}

// ------------------------------------------------------------------ the app

impl App {
    fn start_speech_or_download(&mut self) {
        let files = ModelFiles::locate();
        if files.is_installed() {
            let s = &self.cfg.speech;
            self.speech = Some(Speech::start(
                files,
                SpeechOptions {
                    sid: voices::resolve(&s.voice).sid,
                    speed: s.speed,
                    volume: s.volume,
                    threads: s.threads,
                    first_chunk_words: s.first_chunk_words,
                    lead_in_ms: s.lead_in_ms,
                    bluetooth_lead_in_ms: s.bluetooth_lead_in_ms,
                    keep_awake_secs: s.keep_awake_secs,
                },
            ));
            return;
        }
        self.set_status("Downloading voice model…");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let p = tx.clone();
            let result = model::install(move |done, total| {
                let _ = p.send(Event::ModelProgress(done, total));
            });
            let _ = tx.send(Event::ModelInstalled(result.map(|_| ()).map_err(|e| format!("{e:#}"))));
        });
    }

    fn set_status(&self, text: &str) {
        if let Some(t) = &self.tray {
            t.set_status(text);
        }
    }

    /// Show a message in the status line for a while, instead of the usual "Ready".
    fn show_note(&mut self, text: String) {
        tracing::warn!("{text}");
        self.set_status(&text);
        self.note_until = Some(std::time::Instant::now() + NOTE_DURATION);
    }

    fn refresh_status(&mut self) {
        if let Some(until) = self.note_until {
            if std::time::Instant::now() < until {
                return; // keep the note visible
            }
            self.note_until = None;
            self.last_status = None; // redraw the normal status
        }
        let Some(speech) = &self.speech else { return };
        let status = speech.status();
        if self.last_status.as_ref() == Some(&status) {
            return;
        }
        let text = match &status {
            (Status::Loading, _) => "Loading voice…".to_string(),
            (Status::Ready, _) => format!("Ready — {} reads the selection", self.cfg.hotkeys.speak),
            (Status::Failed, e) => format!("Voice failed to load: {}", e.as_deref().unwrap_or("unknown error")),
        };
        self.set_status(&text);
        self.last_status = Some(status);
    }

    fn save_config(&self) {
        if let Err(e) = self.cfg.save() {
            tracing::error!("saving settings: {e:#}");
        }
    }

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Hotkey(id) => {
                if let Some(a) = self.hotkeys.action(id) {
                    self.action(a);
                }
            }
            Event::Ipc(req, reply) => {
                let resp = self.request(req);
                let _ = reply.send(resp);
            }
            Event::Menu(id) => {
                let Some(action) = self.tray.as_ref().and_then(|t| t.action(&id)) else { return };
                self.menu(action);
            }
            Event::Captured(source, captured) => self.captured(source, captured),
            Event::ModelProgress(done, total) => {
                let pct = if total > 0 { done * 100 / total } else { 0 };
                self.set_status(&format!("Downloading voice model… {pct}%"));
            }
            Event::ModelInstalled(Ok(())) => self.start_speech_or_download(),
            Event::ModelInstalled(Err(e)) => {
                tracing::error!("model download failed: {e}");
                self.set_status("Voice download failed — see log");
            }
        }
    }

    fn action(&mut self, a: Action) -> Response {
        let Some(speech) = self.speech.clone() else {
            return Response::err("the voice model is still downloading");
        };
        match a {
            Action::Speak => {
                // Start waking the audio output now, in parallel with capture and synthesis.
                speech.wake();
                self.capture.request(Source::Selection);
                Response::ok("reading the selection")
            }
            Action::ReadClipboard => {
                speech.wake();
                self.capture.request(Source::Clipboard);
                Response::ok("reading the clipboard")
            }
            Action::Stop => {
                speech.stop();
                Response::ok("stopped")
            }
            Action::Pause => {
                let paused = speech.toggle_pause();
                Response::ok(if paused { "paused" } else { "resumed" })
            }
            Action::Faster | Action::Slower => {
                let step = if matches!(a, Action::Faster) { 0.1 } else { -0.1 };
                let s = ((self.cfg.speech.speed + step) * 20.0).round() / 20.0;
                self.set_speed(s)
            }
            Action::ToggleVoice => {
                let current = voices::resolve(&self.cfg.speech.voice);
                let next = if current.gender == voices::Gender::Female {
                    self.cfg.speech.featured_male.clone()
                } else {
                    self.cfg.speech.featured_female.clone()
                };
                self.set_voice(&next, true)
            }
        }
    }

    fn set_speed(&mut self, speed: f32) -> Response {
        let s = speed.clamp(0.5, 2.0);
        self.cfg.speech.speed = s;
        if let Some(sp) = &self.speech {
            sp.set_speed(s);
        }
        self.refresh_tray();
        self.save_config();
        Response::ok(format!("speed {s:.2}×"))
    }

    fn set_voice(&mut self, id: &str, preview: bool) -> Response {
        let Some(v) = voices::find(id) else {
            return Response::err(format!("unknown voice {id:?}; see `hearsay voices`"));
        };
        self.cfg.speech.voice = v.id.to_string();
        match v.gender {
            voices::Gender::Female => self.cfg.speech.featured_female = v.id.to_string(),
            voices::Gender::Male => self.cfg.speech.featured_male = v.id.to_string(),
        }
        if let Some(sp) = &self.speech {
            sp.set_voice(v.sid);
            if preview && !sp.is_speaking() {
                sp.speak_with(format!("Hi, I'm {}. This is how I sound.", v.name), Some(v.sid));
            }
        }
        self.refresh_tray();
        self.save_config();
        Response::ok(format!("voice {}", v.label()))
    }

    fn request(&mut self, req: Request) -> Response {
        match req {
            Request::Ping => Response::ok("pong"),
            Request::Speak => self.action(Action::Speak),
            Request::Stop => self.action(Action::Stop),
            Request::Pause => self.action(Action::Pause),
            Request::Faster => self.action(Action::Faster),
            Request::Slower => self.action(Action::Slower),
            Request::ReadClipboard => self.action(Action::ReadClipboard),
            Request::ToggleVoice => self.action(Action::ToggleVoice),
            Request::SetVoice { voice } => self.set_voice(&voice, false),
            Request::SetSpeed { speed } => self.set_speed(speed),
            Request::Say { text, voice, speed: _ } => {
                let Some(speech) = &self.speech else { return Response::err("the voice model is still downloading") };
                let sid = match voice.as_deref().map(voices::find) {
                    Some(Some(v)) => Some(v.sid),
                    Some(None) => return Response::err("unknown voice"),
                    None => None,
                };
                let cleaned = text::clean(&text, &self.cfg.text);
                speech.speak_with(cleaned, sid);
                Response::ok("speaking")
            }
            Request::Status => {
                let status = self.speech.as_ref().map(|s| s.status().0);
                let v = voices::resolve(&self.cfg.speech.voice);
                Response::ok(format!(
                    "{:?}; voice {}; speed {:.2}×; speaking: {}",
                    status.unwrap_or(Status::Loading),
                    v.label(),
                    self.cfg.speech.speed,
                    self.speech.as_ref().is_some_and(|s| s.is_speaking())
                ))
            }
            Request::Quit => {
                self.quit = true;
                Response::ok("bye")
            }
        }
    }

    fn menu(&mut self, action: MenuAction) {
        match action {
            MenuAction::Speak => {
                // The menu has focus now; give the previous app focus back first.
                std::thread::sleep(Duration::from_millis(150));
                self.action(Action::Speak);
            }
            MenuAction::Pause => {
                self.action(Action::Pause);
            }
            MenuAction::Stop => {
                self.action(Action::Stop);
            }
            MenuAction::FeaturedFemale => {
                let id = self.cfg.speech.featured_female.clone();
                self.set_voice(&id, true);
            }
            MenuAction::FeaturedMale => {
                let id = self.cfg.speech.featured_male.clone();
                self.set_voice(&id, true);
            }
            MenuAction::Voice(id) => {
                self.set_voice(id, true);
            }
            MenuAction::Speed(s) => {
                self.set_speed(s);
            }
            MenuAction::Autostart => {
                let on = !platform::autostart_enabled();
                if let Err(e) = platform::set_autostart(on) {
                    tracing::error!("{e:#}");
                }
                if let Some(t) = &self.tray {
                    t.show_autostart(platform::autostart_enabled());
                }
            }
            MenuAction::Set(setting) => self.apply_setting(setting),
            MenuAction::ResetSettings => {
                let old = std::mem::take(&mut self.cfg);
                self.apply_all(&old);
            }
            MenuAction::OpenConfig => platform::open_file(&paths::config_file()),
            MenuAction::OpenLog => platform::open_file(&paths::log_file()),
            MenuAction::Quit => self.quit = true,
        }
    }

    fn refresh_tray(&self) {
        if let Some(t) = &self.tray {
            t.refresh(&self.cfg);
        }
    }

    /// Re-register hotkeys after a change. Returns the keys that couldn't be
    /// registered (usually because another app already uses them).
    fn reinstall_hotkeys(&mut self) -> Vec<String> {
        self.hotkeys = Hotkeys::none(); // unregister the old ones first
        self.hotkeys = install_hotkeys(&self.cfg, self.tx.clone());
        self.last_status = None; // the status line mentions the speak hotkey
        self.hotkeys.failed.clone()
    }

    /// Reload the voice model (needed for a new CPU thread count). While the
    /// model is still downloading there's nothing to reload: the download
    /// finishing starts the engine with the current settings.
    fn reload_speech(&mut self) {
        if let Some(sp) = self.speech.take() {
            sp.stop();
            self.last_status = None;
            self.start_speech_or_download();
        }
    }

    fn restart_capture(&mut self) {
        let tx = self.tx.clone();
        self.capture = CaptureWorker::start(self.cfg.capture.clone(), move |source, captured| {
            let _ = tx.send(Event::Captured(source, captured));
        });
    }

    fn apply_timing(&self) {
        if let Some(sp) = &self.speech {
            let s = &self.cfg.speech;
            sp.set_timing(s.first_chunk_words, s.lead_in_ms, s.bluetooth_lead_in_ms, s.keep_awake_secs);
        }
    }

    /// Apply one change from the Settings menu, live.
    fn apply_setting(&mut self, setting: Setting) {
        let c = &mut self.cfg;
        match setting {
            Setting::Volume(v) => {
                c.speech.volume = v;
                if let Some(sp) = &self.speech {
                    sp.set_volume(v);
                }
            }
            Setting::FirstChunkWords(n) => {
                c.speech.first_chunk_words = n;
                self.apply_timing();
            }
            Setting::LeadIn(ms) => {
                c.speech.lead_in_ms = ms;
                self.apply_timing();
            }
            Setting::BluetoothLeadIn(ms) => {
                c.speech.bluetooth_lead_in_ms = ms;
                self.apply_timing();
            }
            Setting::KeepAwake(secs) => {
                c.speech.keep_awake_secs = secs;
                self.apply_timing();
            }
            Setting::Threads(n) => {
                c.speech.threads = n;
                // The model has to be reloaded with the new thread count (about a second).
                self.reload_speech();
            }
            Setting::Hotkey(slot, key, second) => {
                let previous = c.hotkeys.clone();
                let h = &mut c.hotkeys;
                match slot {
                    HotkeySlot::Speak => h.speak = key.into(),
                    HotkeySlot::Stop => h.stop = key.into(),
                    HotkeySlot::Pause => h.pause = key.into(),
                    HotkeySlot::Speed => {
                        h.faster = key.into();
                        h.slower = second.into();
                    }
                    HotkeySlot::ReadClipboard => h.read_clipboard = key.into(),
                    HotkeySlot::ToggleVoice => h.toggle_voice = key.into(),
                }
                let failed = self.reinstall_hotkeys();
                let new_failed: Vec<&String> =
                    failed.iter().filter(|k| [key, second].iter().any(|n| !n.is_empty() && k.eq_ignore_ascii_case(n))).collect();
                if !new_failed.is_empty() {
                    // Keep the hotkey that worked rather than saving one that doesn't.
                    let taken = new_failed.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
                    self.cfg.hotkeys = previous;
                    self.reinstall_hotkeys();
                    self.show_note(format!("{taken} is used by another app — kept your previous hotkey"));
                }
            }
            Setting::ToggleAnnounceNothing => c.speech.announce_nothing_selected ^= true,
            Setting::ToggleShortenUrls => c.text.shorten_urls ^= true,
            Setting::ToggleStripMarkdown => c.text.strip_markdown ^= true,
            Setting::MaxChars(n) => c.text.max_chars = n,
            Setting::ToggleAccessibility => {
                c.capture.use_accessibility ^= true;
                self.restart_capture();
            }
            Setting::TogglePrimarySelection => {
                c.capture.use_primary_selection ^= true;
                self.restart_capture();
            }
            Setting::ToggleSimulatedCopy => {
                c.capture.allow_simulated_copy ^= true;
                self.restart_capture();
            }
            Setting::CopyTimeout(ms) => {
                c.capture.copy_timeout_ms = ms;
                self.restart_capture();
            }
            Setting::ToggleGnomeShortcuts => {
                c.linux.manage_gnome_shortcuts ^= true;
                #[cfg(target_os = "linux")]
                if !self.cfg.linux.manage_gnome_shortcuts && platform::is_gnome() {
                    let _ = platform::set_gnome_shortcuts(None);
                }
                let failed = self.reinstall_hotkeys();
                if !failed.is_empty() {
                    self.show_note(format!("Used by another app: {}", failed.join(", ")));
                }
            }
            Setting::ToggleLinuxAccessibility => {
                c.linux.enable_accessibility ^= true;
                #[cfg(target_os = "linux")]
                if self.cfg.linux.enable_accessibility {
                    std::thread::spawn(crate::selection::enable_accessibility);
                }
            }
        }
        self.save_config();
        self.refresh_tray();
    }

    /// Apply the whole config after "Reset all settings"; `old` is what was in effect.
    fn apply_all(&mut self, old: &Config) {
        if self.cfg.speech.threads != old.speech.threads {
            self.reload_speech();
        }
        if let Some(sp) = &self.speech {
            let s = &self.cfg.speech;
            sp.set_voice(voices::resolve(&s.voice).sid);
            sp.set_speed(s.speed);
            sp.set_volume(s.volume);
        }
        self.apply_timing();
        self.restart_capture();
        #[cfg(target_os = "linux")]
        if self.cfg.linux.enable_accessibility && !old.linux.enable_accessibility {
            std::thread::spawn(crate::selection::enable_accessibility);
        }
        let failed = self.reinstall_hotkeys();
        if !failed.is_empty() {
            self.show_note(format!("Used by another app: {}", failed.join(", ")));
        }
        self.save_config();
        self.refresh_tray();
    }

    fn captured(&mut self, source: Source, captured: Captured) {
        let Some(speech) = &self.speech else { return };
        let text = captured.text.as_deref().map(|t| text::clean(t, &self.cfg.text)).unwrap_or_default();
        if !text.is_empty() {
            speech.speak(text);
            return;
        }
        if self.cfg.speech.announce_nothing_selected {
            let msg = match (source, captured.note.as_deref()) {
                (_, Some("password field")) => "That's a password field.",
                (Source::Clipboard, _) => "The clipboard is empty.",
                _ => "No text selected.",
            };
            speech.speak(msg.to_string());
        }
    }
}
