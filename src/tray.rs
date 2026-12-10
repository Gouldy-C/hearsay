//! Tray icon and menu.
//!
//! Top level: quick actions, the featured female/male voices, more voices,
//! speed, and **Settings ▸**, which exposes every option in `config.toml`.
//! After any change the daemon calls [`Tray::refresh`], which recomputes every
//! check mark and label from the config, so the menu always shows the truth.

use anyhow::Result;
use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::Config;
use crate::voices::{self, Accent, Gender};

pub const SPEEDS: &[f32] = &[0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// Which hotkey a preset applies to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HotkeySlot {
    Speak,
    Stop,
    Pause,
    /// Faster + slower, set together.
    Speed,
    ReadClipboard,
    ToggleVoice,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Volume(f32),
    FirstChunkWords(usize),
    LeadIn(u32),
    BluetoothLeadIn(u32),
    KeepAwake(u32),
    Threads(i32),
    /// Slot, primary key ("" = off), secondary key (for the speed pair).
    Hotkey(HotkeySlot, &'static str, &'static str),
    ToggleAnnounceNothing,
    ToggleShortenUrls,
    ToggleStripMarkdown,
    MaxChars(usize),
    ToggleAccessibility,
    TogglePrimarySelection,
    ToggleSimulatedCopy,
    CopyTimeout(u64),
    ToggleGnomeShortcuts,
    ToggleLinuxAccessibility,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    Speak,
    Pause,
    Stop,
    FeaturedFemale,
    FeaturedMale,
    Voice(&'static str),
    Speed(f32),
    Set(Setting),
    Autostart,
    OpenConfig,
    OpenLog,
    ResetSettings,
    Quit,
}

/// Equality for menu choices; speeds and volumes are compared with a small tolerance.
pub trait Choice: Copy + 'static {
    fn same(self, other: Self) -> bool;
}
impl Choice for f32 {
    fn same(self, other: Self) -> bool {
        (self - other).abs() < 0.01
    }
}
macro_rules! exact_choice {
    ($($t:ty),*) => { $(impl Choice for $t { fn same(self, other: Self) -> bool { self == other } })* };
}
exact_choice!(usize, u32, u64, i32, &'static str);

type Pred = Box<dyn Fn(&Config) -> bool>;
type Label = Box<dyn Fn(&Config) -> String>;

enum Labeled {
    Item(MenuItem),
    Sub(Submenu),
    Check(CheckMenuItem),
}

/// Collects menu items, their actions, and how to refresh them from the config.
#[derive(Default)]
struct Builder {
    actions: HashMap<MenuId, MenuAction>,
    checks: Vec<(CheckMenuItem, Pred)>,
    labels: Vec<(Labeled, Label)>,
}

impl Builder {
    fn item(&mut self, text: &str, action: MenuAction) -> MenuItem {
        let i = MenuItem::new(text, true, None);
        self.actions.insert(i.id().clone(), action);
        i
    }

    fn check(&mut self, text: &str, action: MenuAction, checked: impl Fn(&Config) -> bool + 'static) -> CheckMenuItem {
        let c = CheckMenuItem::new(text, true, false, None);
        self.actions.insert(c.id().clone(), action);
        self.checks.push((c.clone(), Box::new(checked)));
        c
    }

    /// A submenu of mutually exclusive choices. `title` gets the current
    /// choice appended, e.g. "Volume: 80%".
    fn choice<T: Choice>(
        &mut self,
        title: &'static str,
        options: &[(T, &str)],
        action: impl Fn(T) -> MenuAction,
        current: impl Fn(&Config) -> T + Clone + 'static,
    ) -> Result<Submenu> {
        let sub = Submenu::new(title, true);
        let names: Vec<(T, String)> = options.iter().map(|(v, n)| (*v, n.to_string())).collect();
        for (value, name) in options {
            let value = *value;
            let cur = current.clone();
            let c = self.check(name, action(value), move |cfg| cur(cfg).same(value));
            sub.append(&c)?;
        }
        let cur = current.clone();
        self.labels.push((
            Labeled::Sub(sub.clone()),
            Box::new(move |cfg| {
                let v = cur(cfg);
                match names.iter().find(|(o, _)| o.same(v)) {
                    Some((_, n)) => format!("{title}: {n}"),
                    None => format!("{title}: custom"),
                }
            }),
        ));
        Ok(sub)
    }

    fn label(&mut self, item: Labeled, f: impl Fn(&Config) -> String + 'static) {
        self.labels.push((item, Box::new(f)));
    }
}

fn hotkey_label(h: &str) -> String {
    if h.trim().is_empty() { "off".into() } else { h.replace("Equal", "=").replace("Minus", "-") }
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, MenuAction>,
    status: MenuItem,
    checks: Vec<(CheckMenuItem, Pred)>,
    labels: Vec<(Labeled, Label)>,
    autostart: CheckMenuItem,
}

impl Tray {
    pub fn new(cfg: &Config, autostart_on: bool) -> Result<Self> {
        let mut b = Builder::default();
        let menu = Menu::new();

        let status = MenuItem::new("Loading voice…", false, None);
        let speak = b.item("Read selection", MenuAction::Speak);
        b.label(Labeled::Item(speak.clone()), |c| format!("Read selection  ({})", hotkey_label(&c.hotkeys.speak)));
        let pause = b.item("Pause / resume", MenuAction::Pause);
        b.label(Labeled::Item(pause.clone()), |c| format!("Pause / resume  ({})", hotkey_label(&c.hotkeys.pause)));
        let stop = b.item("Stop", MenuAction::Stop);
        b.label(Labeled::Item(stop.clone()), |c| format!("Stop  ({})", hotkey_label(&c.hotkeys.stop)));

        // Featured voices.
        let female = b.check("", MenuAction::FeaturedFemale, |c| {
            voices::resolve(&c.speech.voice).id == voices::resolve(&c.speech.featured_female).id
        });
        b.label(Labeled::Check(female.clone()), |c| {
            format!("Female voice: {}", voices::resolve(&c.speech.featured_female).label())
        });
        let male = b.check("", MenuAction::FeaturedMale, |c| {
            voices::resolve(&c.speech.voice).id == voices::resolve(&c.speech.featured_male).id
        });
        b.label(Labeled::Check(male.clone()), |c| format!("Male voice: {}", voices::resolve(&c.speech.featured_male).label()));

        let more = Submenu::new("More voices", true);
        for (accent, gender, heading) in [
            (Accent::American, Gender::Female, "American female"),
            (Accent::American, Gender::Male, "American male"),
            (Accent::British, Gender::Female, "British female"),
            (Accent::British, Gender::Male, "British male"),
        ] {
            let group = Submenu::new(heading, true);
            for v in voices::VOICES.iter().filter(|v| v.accent == accent && v.gender == gender) {
                let id = v.id;
                group.append(&b.check(v.name, MenuAction::Voice(id), move |c| voices::resolve(&c.speech.voice).id == id))?;
            }
            more.append(&group)?;
        }

        let speeds: Vec<(f32, String)> = SPEEDS.iter().map(|s| (*s, format!("{s}×"))).collect();
        let speed_opts: Vec<(f32, &str)> = speeds.iter().map(|(s, n)| (*s, n.as_str())).collect();
        let speed = b.choice("Speed", &speed_opts, MenuAction::Speed, |c| c.speech.speed)?;

        let settings = Self::settings_menu(&mut b, cfg)?;
        let autostart = b.check("Start at login", MenuAction::Autostart, |_| crate::platform::autostart_enabled());
        settings.append_items(&[
            &PredefinedMenuItem::separator(),
            &autostart,
            &b.item("Open settings file…", MenuAction::OpenConfig),
            &b.item("Open log file…", MenuAction::OpenLog),
            &b.item("Reset all settings to defaults", MenuAction::ResetSettings),
        ])?;

        let quit = b.item("Quit Hearsay", MenuAction::Quit);
        menu.append_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &speak,
            &pause,
            &stop,
            &PredefinedMenuItem::separator(),
            &female,
            &male,
            &more,
            &speed,
            &PredefinedMenuItem::separator(),
            &settings,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Hearsay")
            .with_icon(Icon::from_rgba(icon_rgba(32), 32, 32)?)
            .build()?;

        let tray = Self { icon, actions: b.actions, status, checks: b.checks, labels: b.labels, autostart };
        tray.refresh(cfg);
        tray.autostart.set_checked(autostart_on);
        Ok(tray)
    }

    fn settings_menu(b: &mut Builder, _cfg: &Config) -> Result<Submenu> {
        use MenuAction::Set;
        let settings = Submenu::new("Settings", true);

        // --- Sound
        let volume = b.choice(
            "Volume",
            &[(1.0f32, "100%"), (0.8, "80%"), (0.6, "60%"), (0.4, "40%"), (0.2, "20%")],
            |v| Set(Setting::Volume(v)),
            |c| c.speech.volume,
        )?;
        let responsiveness = b.choice(
            "Start speaking",
            &[
                (4usize, "Fastest (first 4 words)"),
                (6, "Fast (first 6 words)"),
                (10, "Balanced (first 10 words)"),
                (16, "Smoothest (first 16 words)"),
            ],
            |v| Set(Setting::FirstChunkWords(v)),
            |c| c.speech.first_chunk_words,
        )?;

        // --- Headphones / audio wake-up
        let wake = Submenu::new("Headphones & audio wake-up", true);
        wake.append_items(&[
            &b.choice(
                "Wake-up time",
                &[(0u32, "None"), (100, "100 ms"), (150, "150 ms"), (250, "250 ms"), (400, "400 ms")],
                |v| Set(Setting::LeadIn(v)),
                |c| c.speech.lead_in_ms,
            )?,
            &b.choice(
                "Extra for Bluetooth",
                &[(0u32, "None"), (150, "150 ms"), (300, "300 ms"), (500, "500 ms"), (800, "800 ms")],
                |v| Set(Setting::BluetoothLeadIn(v)),
                |c| c.speech.bluetooth_lead_in_ms,
            )?,
            &b.choice(
                "Keep headphones awake",
                &[(0u32, "Off"), (30, "30 seconds"), (120, "2 minutes"), (600, "10 minutes"), (86_400, "Always")],
                |v| Set(Setting::KeepAwake(v)),
                |c| c.speech.keep_awake_secs,
            )?,
        ])?;

        // --- Hotkeys
        let hotkeys = Submenu::new("Hotkeys", true);
        let slots: [(HotkeySlot, &'static str, &[(&'static str, &'static str, &'static str)]); 6] = [
            (
                HotkeySlot::Speak,
                "Read selection",
                &[
                    ("Ctrl+Alt+S", "", "Ctrl+Alt+S"),
                    ("Ctrl+Alt+R", "", "Ctrl+Alt+R"),
                    ("Ctrl+Shift+Space", "", "Ctrl+Shift+Space"),
                    ("Ctrl+Alt+Space", "", "Ctrl+Alt+Space"),
                ],
            ),
            (HotkeySlot::Stop, "Stop", &[("Ctrl+Alt+X", "", "Ctrl+Alt+X"), ("Ctrl+Alt+Q", "", "Ctrl+Alt+Q"), ("", "", "Off")]),
            (
                HotkeySlot::Pause,
                "Pause / resume",
                &[("Ctrl+Alt+P", "", "Ctrl+Alt+P"), ("Ctrl+Alt+Z", "", "Ctrl+Alt+Z"), ("", "", "Off")],
            ),
            (
                HotkeySlot::Speed,
                "Faster / slower",
                &[
                    ("Ctrl+Alt+Equal", "Ctrl+Alt+Minus", "Ctrl+Alt+= / -"),
                    ("Ctrl+Alt+Up", "Ctrl+Alt+Down", "Ctrl+Alt+Up / Down"),
                    ("", "", "Off"),
                ],
            ),
            (
                HotkeySlot::ReadClipboard,
                "Read clipboard",
                &[("Ctrl+Alt+C", "", "Ctrl+Alt+C"), ("Ctrl+Alt+V", "", "Ctrl+Alt+V"), ("", "", "Off")],
            ),
            (
                HotkeySlot::ToggleVoice,
                "Switch female/male voice",
                &[("", "", "Off"), ("Ctrl+Alt+M", "", "Ctrl+Alt+M"), ("Ctrl+Alt+F", "", "Ctrl+Alt+F")],
            ),
        ];
        for (slot, title, presets) in slots {
            let get = move |c: &Config| -> &'static str {
                let h = &c.hotkeys;
                let (current, second) = match slot {
                    HotkeySlot::Speak => (&h.speak, None),
                    HotkeySlot::Stop => (&h.stop, None),
                    HotkeySlot::Pause => (&h.pause, None),
                    // Faster and slower are set as a pair; both must match the preset.
                    HotkeySlot::Speed => (&h.faster, Some(&h.slower)),
                    HotkeySlot::ReadClipboard => (&h.read_clipboard, None),
                    HotkeySlot::ToggleVoice => (&h.toggle_voice, None),
                };
                presets
                    .iter()
                    .find(|(k, s, _)| k.eq_ignore_ascii_case(current) && second.is_none_or(|s2| s.eq_ignore_ascii_case(s2)))
                    .map_or("custom", |(k, _, _)| *k)
            };
            let options: Vec<(&'static str, &str)> = presets.iter().map(|(k, _, label)| (*k, *label)).collect();
            let sub = b.choice(
                title,
                &options,
                move |k| {
                    let second = presets.iter().find(|(p, _, _)| *p == k).map_or("", |(_, s, _)| *s);
                    Set(Setting::Hotkey(slot, k, second))
                },
                get,
            )?;
            hotkeys.append(&sub)?;
        }
        hotkeys.append_items(&[
            &PredefinedMenuItem::separator(),
            &b.item("Other keys… (edit settings file)", MenuAction::OpenConfig),
        ])?;

        // --- Reading
        let reading = Submenu::new("Reading", true);
        reading.append_items(&[
            &b.check("Say \"No text selected\" when nothing is highlighted", Set(Setting::ToggleAnnounceNothing), |c| {
                c.speech.announce_nothing_selected
            }),
            &b.check("Read web links as \"link to site\"", Set(Setting::ToggleShortenUrls), |c| c.text.shorten_urls),
            &b.check("Skip Markdown symbols (#, *, `)", Set(Setting::ToggleStripMarkdown), |c| c.text.strip_markdown),
            &b.choice(
                "Longest selection",
                &[(10_000usize, "10,000 characters"), (50_000, "50,000 characters"), (200_000, "200,000 characters")],
                |v| Set(Setting::MaxChars(v)),
                |c| c.text.max_chars,
            )?,
        ])?;

        // --- Capturing text
        let capture = Submenu::new("Getting the selected text", true);
        capture.append(&b.check(
            "Ask apps directly (accessibility; clipboard untouched)",
            Set(Setting::ToggleAccessibility),
            |c| c.capture.use_accessibility,
        ))?;
        if cfg!(target_os = "linux") {
            capture.append(&b.check(
                "Use the middle-click (PRIMARY) selection",
                Set(Setting::TogglePrimarySelection),
                |c| c.capture.use_primary_selection,
            ))?;
        }
        capture.append_items(&[
            &b.check("Copy fallback (presses Ctrl+C, restores your clipboard)", Set(Setting::ToggleSimulatedCopy), |c| {
                c.capture.allow_simulated_copy
            }),
            &b.choice(
                "Copy fallback wait",
                &[(200u64, "200 ms"), (400, "400 ms"), (800, "800 ms")],
                |v| Set(Setting::CopyTimeout(v)),
                |c| c.capture.copy_timeout_ms,
            )?,
        ])?;

        // --- Performance
        let threads = b.choice(
            "CPU threads for the voice",
            &[(0i32, "Automatic"), (2, "2"), (4, "4"), (8, "8"), (12, "12")],
            |v| Set(Setting::Threads(v)),
            |c| c.speech.threads,
        )?;

        let mut items: Vec<&dyn IsMenuItem> = vec![&volume, &responsiveness, &wake, &hotkeys, &reading, &capture, &threads];
        let linux_menu;
        if cfg!(target_os = "linux") {
            linux_menu = Submenu::new("Linux desktop", true);
            linux_menu.append_items(&[
                &b.check("Manage GNOME keyboard shortcuts", Set(Setting::ToggleGnomeShortcuts), |c| {
                    c.linux.manage_gnome_shortcuts
                }),
                &b.check("Turn on desktop accessibility support", Set(Setting::ToggleLinuxAccessibility), |c| {
                    c.linux.enable_accessibility
                }),
            ])?;
            items.push(&linux_menu);
        }
        settings.append_items(&items)?;
        Ok(settings)
    }

    pub fn action(&self, id: &MenuId) -> Option<MenuAction> {
        self.actions.get(id).cloned()
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
        let _ = self.icon.set_tooltip(Some(format!("Hearsay — {text}")));
    }

    /// Recompute every check mark and label from the config.
    pub fn refresh(&self, cfg: &Config) {
        for (item, checked) in &self.checks {
            item.set_checked(checked(cfg));
        }
        for (item, label) in &self.labels {
            let text = label(cfg);
            match item {
                Labeled::Item(i) => i.set_text(text),
                Labeled::Sub(s) => s.set_text(text),
                Labeled::Check(c) => c.set_text(text),
            }
        }
    }

    pub fn show_autostart(&self, on: bool) {
        self.autostart.set_checked(on);
    }
}

/// A speaker with sound waves, drawn with 4× supersampling.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let scale = 32.0 / size as f32;
    let inside = |x: f32, y: f32| -> bool {
        let dy = (y - 16.0).abs();
        let body = (4.0..=10.0).contains(&x) && dy <= 4.5;
        let cone = (10.0..=17.0).contains(&x) && dy <= 4.5 + (x - 10.0) * 1.1;
        let (dx, r) = (x - 15.0, ((x - 15.0).powi(2) + (y - 16.0).powi(2)).sqrt());
        let in_arc = dx > 0.0 && (y - 16.0).abs() < dx * 1.3;
        let wave1 = in_arc && (r - 7.5).abs() <= 1.3;
        let wave2 = in_arc && (r - 12.5).abs() <= 1.3;
        body || cone || wave1 || wave2
    };
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) / 4.0) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / 4.0) * scale;
                    if inside(x, y) {
                        hits += 1;
                    }
                }
            }
            let a = (hits * 255 / 16) as u8;
            out.extend_from_slice(&[0x3B, 0x82, 0xF6, a]);
        }
    }
    out
}
