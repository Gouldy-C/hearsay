//! Windows: show a tray-style menu with the theme fix applied, screenshot it to
//! target/menu-theme-check.png, and close it. Used to verify dark-mode menus.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuItem, PredefinedMenuItem, Submenu, dpi};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, PostMessageW, WINDOW_EX_STYLE, WM_CANCELMODE, WS_POPUP,
    };
    use windows::core::w;

    hearsay::platform::sync_menu_theme();

    let menu = Menu::new();
    let settings = Submenu::new("Settings", true);
    settings.append(&MenuItem::new("Volume: 100%", true, None)).unwrap();
    menu.append_items(&[
        &MenuItem::new("Ready — Ctrl+Alt+S reads the selection", false, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::new("Read selection  (Ctrl+Alt+S)", true, None),
        &CheckMenuItem::new("Female voice: Heart (US female)", true, true, None),
        &PredefinedMenuItem::separator(),
        &settings,
        &MenuItem::new("Quit Hearsay", true, None),
    ])
    .unwrap();

    let hwnd = unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("menu-check"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)
            .unwrap()
    };
    let raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let _ = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Add-Type -AssemblyName System.Drawing; $b = New-Object System.Drawing.Bitmap 420,230; \
                 $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(90,90,0,0,$b.Size); \
                 $b.Save('target\\menu-theme-check.png')",
            ])
            .status();
        unsafe {
            let _ = PostMessageW(Some(windows::Win32::Foundation::HWND(raw as *mut _)), WM_CANCELMODE, WPARAM(0), LPARAM(0));
        }
    });
    unsafe {
        menu.show_context_menu_for_hwnd(raw, Some(dpi::Position::Physical(dpi::PhysicalPosition::new(100, 100))));
    }
    println!("saved target/menu-theme-check.png");
}
