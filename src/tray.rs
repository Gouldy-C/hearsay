//! Tray icon and menu: voice choice (featured female + male, plus every other
//! voice), speed, start at login, and quick actions.

use anyhow::Result;
use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::Config;
use crate::voices::{self, Accent, Gender};

pub const SPEEDS: &[f32] = &[0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    Speak,
    Pause,
    Stop,
    FeaturedFemale,
    FeaturedMale,
    Voice(&'static str),
    Speed(f32),
    Autostart,
    OpenConfig,
    OpenLog,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, MenuAction>,
    status: MenuItem,
    female: CheckMenuItem,
    male: CheckMenuItem,
    voice_items: Vec<(&'static str, CheckMenuItem)>,
    speed_items: Vec<(f32, CheckMenuItem)>,
    autostart: CheckMenuItem,
}

impl Tray {
    pub fn new(cfg: &Config, autostart_on: bool) -> Result<Self> {
        let mut actions = HashMap::new();
        let menu = Menu::new();
        let mut item = |text: &str, action: MenuAction| {
            let i = MenuItem::new(text, true, None);
            actions.insert(i.id().clone(), action);
            i
        };

        let status = MenuItem::new("Loading voice…", false, None);
        let speak = item(&format!("Read selection  ({})", cfg.hotkeys.speak), MenuAction::Speak);
        let pause = item(&format!("Pause / resume  ({})", cfg.hotkeys.pause), MenuAction::Pause);
        let stop = item(&format!("Stop  ({})", cfg.hotkeys.stop), MenuAction::Stop);
        let open_config = item("Settings file…", MenuAction::OpenConfig);
        let open_log = item("Log file…", MenuAction::OpenLog);
        let quit = item("Quit", MenuAction::Quit);

        let female = CheckMenuItem::new("", true, false, None);
        let male = CheckMenuItem::new("", true, false, None);
        actions.insert(female.id().clone(), MenuAction::FeaturedFemale);
        actions.insert(male.id().clone(), MenuAction::FeaturedMale);

        let more = Submenu::new("More voices", true);
        let mut voice_items = Vec::new();
        for (accent, gender, heading) in [
            (Accent::American, Gender::Female, "American female"),
            (Accent::American, Gender::Male, "American male"),
            (Accent::British, Gender::Female, "British female"),
            (Accent::British, Gender::Male, "British male"),
        ] {
            let group = Submenu::new(heading, true);
            for v in voices::VOICES.iter().filter(|v| v.accent == accent && v.gender == gender) {
                let c = CheckMenuItem::new(v.name, true, false, None);
                actions.insert(c.id().clone(), MenuAction::Voice(v.id));
                group.append(&c)?;
                voice_items.push((v.id, c));
            }
            more.append(&group)?;
        }

        let speed = Submenu::new("Speed", true);
        let mut speed_items = Vec::new();
        for &s in SPEEDS {
            let c = CheckMenuItem::new(format!("{s}×"), true, false, None);
            actions.insert(c.id().clone(), MenuAction::Speed(s));
            speed.append(&c)?;
            speed_items.push((s, c));
        }

        let autostart = CheckMenuItem::new("Start at login", true, autostart_on, None);
        actions.insert(autostart.id().clone(), MenuAction::Autostart);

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
            &autostart,
            &open_config,
            &open_log,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Hearsay")
            .with_icon(Icon::from_rgba(icon_rgba(32), 32, 32)?)
            .build()?;

        let tray = Self { icon, actions, status, female, male, voice_items, speed_items, autostart };
        tray.show_voice(cfg);
        tray.show_speed(cfg.speech.speed);
        Ok(tray)
    }

    pub fn action(&self, id: &MenuId) -> Option<MenuAction> {
        self.actions.get(id).cloned()
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
        let _ = self.icon.set_tooltip(Some(format!("Hearsay — {text}")));
    }

    pub fn show_voice(&self, cfg: &Config) {
        let f = voices::resolve(&cfg.speech.featured_female);
        let m = voices::resolve(&cfg.speech.featured_male);
        self.female.set_text(format!("Female voice: {}", f.label()));
        self.male.set_text(format!("Male voice: {}", m.label()));
        self.female.set_checked(cfg.speech.voice == f.id);
        self.male.set_checked(cfg.speech.voice == m.id);
        for (id, item) in &self.voice_items {
            item.set_checked(*id == cfg.speech.voice);
        }
    }

    pub fn show_speed(&self, speed: f32) {
        for (s, item) in &self.speed_items {
            item.set_checked((s - speed).abs() < 0.01);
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
