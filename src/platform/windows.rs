use anyhow::{Result, bail};
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Hearsay");

/// Start the background service fully detached.
///
/// `std::process::Command` always lets the child inherit every inheritable
/// handle, including a parent shell's output pipe, so a shell waiting on
/// `hearsay start | ...` would hang until the service exits. Calling
/// CreateProcessW with inheritance off avoids that.
pub fn start_service_detached() -> Result<()> {
    let exe = super::service_exe()?;
    let mut command = format!("\"{}\"", exe.display());
    if exe.file_stem().is_some_and(|s| s == "hearsay") {
        command.push_str(" run");
    }
    spawn_detached(&command)
}

/// Run a command line with no console window and no inherited handles.
fn spawn_detached(command: &str) -> Result<()> {
    use windows::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW, DETACHED_PROCESS, PROCESS_INFORMATION,
        STARTUPINFOW,
    };
    use windows::core::PWSTR;

    let mut wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let startup = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(wide.as_mut_ptr())),
            None,
            None,
            false,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &startup,
            &mut info,
        )
        .map_err(|e| anyhow::anyhow!("running {command}: {e}"))?;
        let _ = windows::Win32::Foundation::CloseHandle(info.hProcess);
        let _ = windows::Win32::Foundation::CloseHandle(info.hThread);
    }
    Ok(())
}

/// Process window messages (tray icon, hotkeys) for up to `timeout`.
pub fn pump_messages(timeout: Duration) {
    unsafe {
        MsgWaitForMultipleObjects(None, false, timeout.as_millis() as u32, QS_ALLINPUT);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn autostart_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

pub fn set_autostart(enable: bool) -> Result<()> {
    unsafe {
        if enable {
            let exe = super::service_exe()?;
            let command = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let err = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            );
            if err != ERROR_SUCCESS {
                bail!("could not write the startup registry entry ({err:?})");
            }
        } else if autostart_enabled() {
            let err = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
            if err != ERROR_SUCCESS {
                bail!("could not remove the startup registry entry ({err:?})");
            }
        }
    }
    Ok(())
}

pub fn open_file(path: &Path) {
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

pub fn describe_session() -> String {
    "Windows".into()
}

fn read_dword(subkey: PCWSTR, value: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::RRF_RT_REG_DWORD;
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (err == ERROR_SUCCESS).then_some(data)
}

/// uxtheme's menu-theme functions, looked up once. They're undocumented (but
/// widely used) and only have these signatures on Windows 10 1903 (build
/// 18362) and later; on older builds the ordinals mean other things, so we
/// don't touch them there.
struct MenuThemeApi {
    set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32,
    flush_menu_themes: unsafe extern "system" fn(),
}

fn menu_theme_api() -> Option<&'static MenuThemeApi> {
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows::core::PCSTR;
    static API: OnceLock<Option<MenuThemeApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let mut buf = [0u16; 32];
        let mut size = (buf.len() * 2) as u32;
        let err = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        );
        let build: u32 = if err == ERROR_SUCCESS {
            String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]).trim().parse().unwrap_or(0)
        } else {
            0
        };
        if build < 18362 {
            tracing::info!("Windows build {build}: themed tray menus need 18362 or newer");
            return None;
        }
        // Kept loaded for the life of the process.
        let uxtheme = LoadLibraryW(w!("uxtheme.dll")).ok()?;
        let set = GetProcAddress(uxtheme, PCSTR(135 as *const u8))?;
        let flush = GetProcAddress(uxtheme, PCSTR(136 as *const u8))?;
        Some(MenuThemeApi {
            set_preferred_app_mode: std::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(set),
            flush_menu_themes: std::mem::transmute::<_, unsafe extern "system" fn()>(flush),
        })
    })
    .as_ref()
}

/// Make the tray menu follow Windows' light/dark theme.
///
/// Win32 pop-up menus are drawn light unless the app opts in to dark mode via
/// uxtheme's `SetPreferredAppMode` (ordinal 135) and `FlushMenuThemes`
/// (ordinal 136). We follow the *taskbar* theme ("Choose your Windows mode"),
/// since that's where the tray menu appears. Cheap to call repeatedly: it only
/// acts when the theme changes.
pub fn sync_menu_theme() {
    use std::sync::atomic::{AtomicI32, Ordering};
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    static APPLIED: AtomicI32 = AtomicI32::new(-1);

    let light = read_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("SystemUsesLightTheme"),
    )
    .unwrap_or(1);
    let mode = if light == 0 { FORCE_DARK } else { FORCE_LIGHT };
    if APPLIED.load(Ordering::SeqCst) == mode {
        return;
    }
    let Some(api) = menu_theme_api() else { return };
    unsafe {
        (api.set_preferred_app_mode)(mode);
        (api.flush_menu_themes)();
    }
    // Only recorded once applied, so a failed attempt is retried next time.
    APPLIED.store(mode, Ordering::SeqCst);
    tracing::info!("tray menu theme: {}", if mode == FORCE_DARK { "dark" } else { "light" });
}

// ---------------------------------------------------------------- install

/// Per-user install location: `%LOCALAPPDATA%\Programs\Hearsay`.
pub fn install_dir() -> std::path::PathBuf {
    directories::BaseDirs::new().expect("home dir").data_local_dir().join("Programs").join("Hearsay")
}

fn start_menu_shortcut() -> std::path::PathBuf {
    directories::BaseDirs::new()
        .expect("home dir")
        .config_dir()
        .join("Microsoft\\Windows\\Start Menu\\Programs\\Hearsay.lnk")
}

fn powershell(script: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        bail!("powershell failed: {script}");
    }
    Ok(())
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

/// Start Menu shortcut, and the install folder on the user's PATH so `hearsay` works in any terminal.
pub fn post_install(dir: &Path) -> Result<()> {
    let target = dir.join("hearsayw.exe");
    powershell(&format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({lnk}); $s.TargetPath = {target}; \
         $s.WorkingDirectory = {dir}; $s.Description = 'Read selected text aloud (Ctrl+Alt+S)'; $s.Save()",
        lnk = ps_quote(&start_menu_shortcut()),
        target = ps_quote(&target),
        dir = ps_quote(dir),
    ))?;
    powershell(&format!(
        "$d = {dir}; $p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if (-not $p) {{ $p = '' }}; \
         if (($p -split ';') -notcontains $d) {{ [Environment]::SetEnvironmentVariable('Path', (($p.TrimEnd(';') + ';' + $d).TrimStart(';')), 'User') }}",
        dir = ps_quote(dir),
    ))?;
    Ok(())
}

pub fn pre_uninstall(dir: &Path) -> Result<()> {
    let _ = std::fs::remove_file(start_menu_shortcut());
    powershell(&format!(
        "$d = {dir}; $p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if ($p) {{ [Environment]::SetEnvironmentVariable('Path', ((($p -split ';') | Where-Object {{ $_ -and $_ -ne $d }}) -join ';'), 'User') }}",
        dir = ps_quote(dir),
    ))
}

/// Delete the install folder after this process exits (a running .exe can't delete itself).
pub fn remove_dir_after_exit(dir: &Path) -> Result<()> {
    spawn_detached(&format!("cmd.exe /c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
}
