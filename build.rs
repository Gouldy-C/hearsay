//! Windows: embed the app icon and version/publisher info into the .exe files,
//! so Explorer, the taskbar, Task Manager and the file's Properties show
//! "Hearsay" with its icon instead of a generic executable.
fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/hearsay.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("packaging/windows/hearsay.ico")
        .set("ProductName", "Hearsay")
        .set("FileDescription", "Hearsay - read selected text aloud")
        .set("CompanyName", "Christian Gouldy")
        .set("LegalCopyright", "Copyright (C) 2026 Christian Gouldy. GPL-3.0-or-later.")
        .set("OriginalFilename", "hearsay.exe");
    if let Err(e) = res.compile() {
        // Don't fail the build over cosmetics (e.g. Windows SDK's rc.exe missing).
        println!("cargo:warning=could not embed Windows resources: {e}");
    }
}
