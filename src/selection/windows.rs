//! Windows selection capture.
//!
//! 1. UI Automation: ask the focused element (or its nearest ancestor with a
//!    TextPattern) for its selection. Works in browsers, Office, Notepad,
//!    WinUI/WPF and Windows Terminal, and never touches the clipboard.
//! 2. Simulated copy: save every clipboard format, wait for the hotkey's keys
//!    to be released, send Ctrl+C (Ctrl+Insert in terminals, where Ctrl+C would
//!    interrupt the running program), read the text, restore the clipboard.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber,
    OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern, UIA_TextPatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_INSERT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{Interface, PWSTR};

use super::Captured;
use crate::config::Capture as CaptureConfig;

/// Console-style apps where Ctrl+C means "interrupt", not "copy".
const TERMINALS: &[&str] = &[
    "windowsterminal.exe", "conhost.exe", "openconsole.exe", "cmd.exe", "powershell.exe", "pwsh.exe",
    "mintty.exe", "wezterm-gui.exe", "alacritty.exe", "putty.exe", "kitty.exe", "tabby.exe",
];

enum Uia {
    Text(String),
    Empty,
    Password,
    Unsupported,
}

pub struct Capturer {
    cfg: CaptureConfig,
    uia: Option<IUIAutomation>,
}

impl Capturer {
    pub fn new(cfg: CaptureConfig) -> Self {
        let uia = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        if let Some(u) = &uia {
            // Don't hang for long on an app that has stopped responding.
            if let Ok(u2) = u.cast::<IUIAutomation2>() {
                unsafe {
                    let _ = u2.SetConnectionTimeout(1500);
                    let _ = u2.SetTransactionTimeout(1500);
                }
            }
        } else {
            tracing::warn!("UI Automation is unavailable; only the clipboard fallback will work");
        }
        Self { cfg, uia }
    }

    pub fn capture(&mut self) -> Captured {
        let app = foreground_process().unwrap_or_default();
        if self.cfg.use_accessibility {
            let mut result = self.uia_selection();
            if matches!(result, Uia::Unsupported) {
                // Chromium/Electron build their accessibility tree on first request.
                std::thread::sleep(Duration::from_millis(120));
                result = self.uia_selection();
            }
            match result {
                Uia::Text(text) => return Captured { text: Some(text), method: "ui-automation", app, note: None },
                Uia::Password => return Captured::none(app, Some("password field")),
                Uia::Empty | Uia::Unsupported => {}
            }
        }
        if self.cfg.allow_simulated_copy {
            let terminal = TERMINALS.contains(&app.as_str());
            match simulated_copy(terminal, Duration::from_millis(self.cfg.copy_timeout_ms)) {
                Ok(Some(text)) => return Captured { text: Some(text), method: "simulated-copy", app, note: None },
                Ok(None) => {}
                Err(note) => return Captured::none(app, Some(note)),
            }
        }
        Captured::none(app, None)
    }

    pub fn read_clipboard(&mut self) -> Option<String> {
        read_clipboard_text()
    }

    fn uia_selection(&self) -> Uia {
        let Some(uia) = &self.uia else { return Uia::Unsupported };
        unsafe {
            let Ok(focused) = uia.GetFocusedElement() else { return Uia::Unsupported };
            if focused.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
                return Uia::Password;
            }
            let Ok(walker) = uia.ControlViewWalker() else { return Uia::Unsupported };
            let mut element = focused;
            for _ in 0..12 {
                if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    let Ok(ranges) = pattern.GetSelection() else { return Uia::Empty };
                    let n = ranges.Length().unwrap_or(0);
                    let mut parts = Vec::new();
                    for i in 0..n {
                        if let Ok(text) = ranges.GetElement(i).and_then(|r| r.GetText(-1)) {
                            parts.push(text.to_string());
                        }
                    }
                    let text = parts.join("\n");
                    return if text.trim().is_empty() { Uia::Empty } else { Uia::Text(text) };
                }
                match walker.GetParentElement(&element) {
                    Ok(parent) => element = parent,
                    Err(_) => break,
                }
            }
            Uia::Unsupported
        }
    }
}

fn foreground_process() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(path.rsplit('\\').next().unwrap_or(&path).to_lowercase())
    }
}

// ---------------------------------------------------------------- keyboard

fn any_key_down() -> bool {
    // Skip mouse buttons (0x01–0x06); check everything from Backspace up.
    (0x08..=0xFE).any(|vk| unsafe { GetAsyncKeyState(vk) } < 0)
}

fn key(vk: VIRTUAL_KEY, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn send_copy(terminal: bool) {
    let (k, ext) = if terminal { (VK_INSERT, true) } else { (VIRTUAL_KEY(b'C' as u16), false) };
    let inputs = [key(VK_CONTROL, false, false), key(k, false, ext), key(k, true, ext), key(VK_CONTROL, true, false)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------- clipboard

/// Formats that aren't plain memory blocks (GDI handles, owner-drawn, private).
fn skip_format(f: u32) -> bool {
    matches!(f, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E) || (0x200..=0x3FF).contains(&f)
}

fn open_clipboard() -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

struct SavedClipboard(Vec<(u32, Vec<u8>)>);

fn save_clipboard() -> Option<SavedClipboard> {
    if !open_clipboard() {
        return None;
    }
    let mut items = Vec::new();
    unsafe {
        let mut format = 0u32;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            if skip_format(format) {
                continue;
            }
            let Ok(handle) = GetClipboardData(format) else { continue };
            let global = HGLOBAL(handle.0);
            let size = GlobalSize(global);
            if size == 0 {
                continue;
            }
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                continue;
            }
            items.push((format, std::slice::from_raw_parts(ptr as *const u8, size).to_vec()));
            let _ = GlobalUnlock(global);
        }
        let _ = CloseClipboard();
    }
    Some(SavedClipboard(items))
}

fn restore_clipboard(saved: SavedClipboard) {
    if !open_clipboard() {
        tracing::warn!("could not reopen the clipboard to restore it");
        return;
    }
    unsafe {
        let _ = EmptyClipboard();
        for (format, bytes) in saved.0 {
            let Ok(global) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { continue };
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                let _ = GlobalFree(Some(global));
                continue;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            let _ = GlobalUnlock(global);
            if SetClipboardData(format, Some(HANDLE(global.0))).is_err() {
                let _ = GlobalFree(Some(global));
            }
        }
        let _ = CloseClipboard();
    }
}

fn read_clipboard_text() -> Option<String> {
    if !open_clipboard() {
        return None;
    }
    let text = unsafe {
        let text = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let max = GlobalSize(global) / 2;
            let wide = std::slice::from_raw_parts(ptr, max);
            let len = wide.iter().position(|&c| c == 0).unwrap_or(max);
            let s = String::from_utf16_lossy(&wide[..len]);
            let _ = GlobalUnlock(global);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    };
    text.filter(|t| !t.trim().is_empty())
}

/// Copy the selection via a simulated keystroke. `Err` carries a user-facing reason.
fn simulated_copy(terminal: bool, timeout: Duration) -> Result<Option<String>, &'static str> {
    // The hotkey's own keys (Ctrl+Alt+S) must be up, or the app sees Ctrl+Alt+C.
    let deadline = Instant::now() + Duration::from_millis(1500);
    while any_key_down() {
        if Instant::now() > deadline {
            return Err("keys still held down");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let saved = save_clipboard().ok_or("clipboard is busy")?;
    let before = unsafe { GetClipboardSequenceNumber() };
    send_copy(terminal);
    let deadline = Instant::now() + timeout;
    let mut changed = false;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        if unsafe { GetClipboardSequenceNumber() } != before {
            changed = true;
            // Give the app a moment to finish writing all formats.
            std::thread::sleep(Duration::from_millis(20));
            break;
        }
    }
    if !changed {
        return Ok(None);
    }
    let text = read_clipboard_text();
    restore_clipboard(saved);
    Ok(text)
}
