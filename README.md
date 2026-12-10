# Hearsay

**Highlight text in any app, press Ctrl+Alt+S, and hear it read aloud.**

Hearsay is a free, offline "select-to-speak" reader for **Windows** and **Linux**. It reads aloud with a natural-sounding neural voice ([Kokoro](https://huggingface.co/hexgrad/Kokoro-82M)) that runs entirely on your computer. Nothing you read is ever sent anywhere.

- 🗣️ **Natural voices:** 28 English voices, US and UK, female and male. Switch with one click.
- ⚡ **Fast:** speech starts a fraction of a second after the hotkey. Long text is read sentence by sentence while the rest is prepared.
- 🌐 **Works in any app:** browsers, Word and LibreOffice, PDFs, editors, terminals, chat apps.
- 🔒 **Private:** fully offline after a one-time voice download. Password fields are never read.

## Download

| System | Download |
|--------|----------|
| **Windows 10 / 11** (64-bit) | **[hearsay-windows-x64-setup.exe](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-setup.exe)** (installer) or [portable zip](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-portable.zip) |
| **Ubuntu / Debian** (24.04+, 64-bit) | **[hearsay-linux-amd64.deb](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-amd64.deb)** |
| **Other Linux** (x86-64) | **[hearsay-linux-x64.tar.gz](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-x64.tar.gz)** |

These links always point to the newest version. For older versions and checksums (`SHA256SUMS.txt`), see [all releases](https://github.com/Gouldy-C/hearsay/releases). Installation takes about a minute; see [Install](#install).

---

## Contents

- [Install](#install)
- [Using Hearsay](#using-hearsay)
- [Settings](#settings)
- [Troubleshooting](#troubleshooting)
- [Building from source](#building-from-source)
- [How it works](#how-it-works)
- [License](#license)

---

## Install

Download the file for your system from the [Download](#download) section above, or from the **[latest release](https://github.com/Gouldy-C/hearsay/releases/latest)**.

### Windows 10 / 11

1. Download **[hearsay-windows-x64-setup.exe](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-setup.exe)** and run it.
2. Click through the short setup wizard. No administrator rights are needed, because Hearsay installs just for you.

Setup:

- installs Hearsay to `%LOCALAPPDATA%\Programs\Hearsay`;
- adds it to the Start Menu;
- optionally starts it when you sign in (on by default);
- starts it.

On first start, Hearsay downloads its voice (about 350 MB, once). Hover over the speaker icon in the system tray to see the progress. Then highlight text anywhere and press **Ctrl+Alt+S**.

To uninstall: **Settings → Apps → Installed apps → Hearsay → Uninstall**. It asks whether to also delete your settings and the downloaded voice.

> **Portable option:** **[hearsay-windows-x64-portable.zip](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-portable.zip)** needs no installation. Unzip it and double-click `hearsayw.exe`; it runs from that folder until you quit it from the tray.
>
> **"Windows protected your PC"?** Windows shows this for new apps it hasn't seen often yet. Click *More info → Run anyway*.

### Ubuntu / Debian (24.04 or newer)

Download **[hearsay-linux-amd64.deb](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-amd64.deb)**, then:

```sh
sudo apt install ./hearsay-linux-amd64.deb
hearsay install
```

`hearsay install` downloads the voice, creates the **Ctrl+Alt+S** shortcut (and the others) in GNOME's keyboard settings, turns on start at login, and starts Hearsay.

### Other Linux (x86-64)

Download **[hearsay-linux-x64.tar.gz](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-x64.tar.gz)**, then:

```sh
tar xzf hearsay-linux-x64.tar.gz
./hearsay-*-linux-x64/install.sh
```

This installs to `~/.local/bin`, adds an app-menu entry, and does the same setup as above. To remove it, run `hearsay uninstall [--purge]`.

> **Desktop support:**
> - GNOME (Ubuntu's default) gets its hotkeys set up automatically, on Wayland or Xorg.
> - On X11 desktops, the hotkeys register directly.
> - On other Wayland desktops (KDE, Sway, Hyprland), bind `hearsay speak` to a key in your desktop's keyboard settings.

---

## Using Hearsay

### Hotkeys

| Keys | Action |
|------|--------|
| **Ctrl+Alt+S** | **Read the highlighted text.** Interrupts anything already playing. |
| Ctrl+Alt+X | Stop |
| Ctrl+Alt+P | Pause / resume |
| Ctrl+Alt+= | Faster |
| Ctrl+Alt+- | Slower |
| Ctrl+Alt+C | Read the clipboard |

### Tray menu

Click the speaker icon in the system tray for:

- **Female voice / Male voice:** your two favorite voices, one click each. Picking a voice plays a short preview.
- **More voices:** all 28 voices, grouped by accent and gender. The one you pick becomes the featured voice for its gender.
- **Speed:** from 0.75× to 2×.
- **Settings ▸:** every option, applied immediately:
  - **Volume** and **Start speaking** (how quickly speech begins).
  - **Headphones & audio wake-up:** wake-up time, extra time for Bluetooth, and how long to keep headphones awake.
  - **Hotkeys:** ready-made choices for each action, or *Other keys…* to type your own in the settings file.
  - **Reading:** say "No text selected", read links as "link to site", skip Markdown symbols, longest selection.
  - **Getting the selected text:** accessibility, copy fallback, copy wait. On Linux, also the middle-click selection.
  - **CPU threads for the voice.** On Linux, also GNOME shortcuts and desktop accessibility support.
  - **Start at login**, **Open settings file…**, **Open log file…**, **Reset all settings to defaults**.
- **Quit Hearsay.**

The menu follows Windows' light or dark theme.

### Command line

Everything is also available from a terminal:

```text
hearsay start | quit | status       start / stop / check the background service
hearsay speak                       read the highlighted text (what Ctrl+Alt+S does)
hearsay say "Hello there"           read some text (also: --file notes.txt, or pipe into `hearsay say -`)
hearsay stop | pause | faster | slower | read-clipboard | toggle-voice
hearsay voices                      list all voices
hearsay voice am_michael            switch voice (ids or names: "Michael")
hearsay speed 1.25                  speaking speed, 0.5 – 2.0
hearsay samples [--all]             save WAV samples of voices to ./voice-samples, to compare them
hearsay doctor                      check your setup and report problems
hearsay autostart on|off            start at login
hearsay install | uninstall         per-user install / removal
```

---

## Settings

Settings live in a plain text file. Open it from the tray menu with **Settings file…**:

| | Windows | Linux |
|-|---------|-------|
| Settings | `%APPDATA%\hearsay\config.toml` | `~/.config/hearsay/config.toml` |
| Voice model | `%LOCALAPPDATA%\hearsay\models\` | `~/.local/share/hearsay/models/` |
| Log | `%LOCALAPPDATA%\hearsay\hearsay.log` | `~/.local/share/hearsay/hearsay.log` |

After editing, restart Hearsay: tray → **Quit**, then start it again, or run `hearsay quit && hearsay start`.

The useful ones:

```toml
[hotkeys]
speak = "Ctrl+Alt+S"          # "" disables a hotkey
stop = "Ctrl+Alt+X"

[speech]
voice = "af_heart"            # see `hearsay voices`
speed = 1.0
first_chunk_words = 6         # shorter = speech starts sooner
lead_in_ms = 150              # wake-up time for audio devices
bluetooth_lead_in_ms = 300    # extra wake-up time for Bluetooth headphones
keep_awake_secs = 120         # keep headphones awake after reading (0 = off)

[capture]
allow_simulated_copy = true   # fallback for apps without accessibility support
```

---

## Troubleshooting

**Start with `hearsay doctor`.** It checks the voice model, audio, hotkeys and service. Then look at the log (tray → **Log file…**). Each press of Ctrl+Alt+S is logged with the method that captured the text, or why nothing was captured.

| Problem | Fix |
|---------|-----|
| The first word is cut off (Bluetooth headphones) | Raise `bluetooth_lead_in_ms` to 500. Bluetooth headphones mute themselves during silence. |
| A delay before speech starts | Raise `keep_awake_secs` so the headphones stay awake between readings, or lower `first_chunk_words`. |
| "No text selected" in an app | Make sure the text is really highlighted. On Windows, apps running as administrator can't be read by normal apps. |
| A Chrome/Electron app reads nothing on Linux | Start it with `--force-renderer-accessibility`. |
| Ctrl+Alt+S does nothing | Run `hearsay doctor`. Another app may already use the key; change `speak` in the settings file. |

---

## Building from source

Hearsay is written in Rust. The speech engine ([sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)) downloads its prebuilt native libraries automatically during the build.

### Windows

Requirements:
- [Rust](https://rustup.rs)
- Visual Studio Build Tools with the C++ workload:
  ```powershell
  winget install Microsoft.VisualStudio.BuildTools --override "--quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  ```

```powershell
cargo build --release                     # target\release\hearsay.exe and hearsayw.exe
cargo test --release
.\target\release\hearsay.exe say "It works!"
```

Build the downloads: the installer `dist\hearsay-<version>-windows-x64-setup.exe` and the portable `dist\hearsay-<version>-windows-x64.zip`. This also needs [Inno Setup 6](https://jrsoftware.org/isdl.php), the free installer builder; its per-user install is fine.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\dist-windows.ps1
```

- The installer is defined in `packaging\windows\hearsay.iss`.
- The app icon is `packaging\windows\hearsay.ico`; regenerate it with `cargo run --example make_icon`.
- The icon and version info are embedded into the `.exe` files by `build.rs`.

### Linux (Ubuntu / Debian / WSL)

```sh
sudo apt install build-essential pkg-config libasound2-dev
curl -sSf https://sh.rustup.rs | sh
cargo install cargo-deb                   # optional, for the .deb
bash scripts/dist-linux.sh                # → dist/*.tar.gz and dist/*.deb
```

Build on the **oldest** Ubuntu you want to support (24.04). Linux binaries run on newer systems, but not on older ones.

**Without a Linux machine:** use Docker, which builds in an Ubuntu 24.04 container:

```sh
bash scripts/dist-linux-docker.sh         # → dist/
```

**Or use WSL on Windows**, which is also handy for testing and debugging the Linux version:

```powershell
wsl --install -d Ubuntu-24.04
```

Then, inside WSL:

```sh
sudo apt install build-essential pkg-config libasound2-dev libasound2-plugins xclip
printf 'pcm.!default pulse\nctl.!default pulse\n' | sudo tee /etc/asound.conf   # route sound to Windows
bash scripts/dist-linux.sh
./dist/hearsay-*/install.sh
printf 'Hello from Linux' | xclip -selection primary && hearsay speak            # test reading a "selection"
```

WSL has no GNOME desktop, so it can't test the GNOME hotkeys or AT-SPI. It does exercise the voice, audio, settings, service, clipboard and PRIMARY selection.

### Releases

Pushing a version tag builds the Windows zip and the Linux tar.gz and .deb on GitHub Actions, and publishes them as a GitHub Release:

```sh
# bump `version` in Cargo.toml first
git tag v0.1.0
git push origin v0.1.0
```

See `.github/workflows/release.yml`. `ci.yml` runs the tests on Windows and Ubuntu for every push.

### Project layout

```
src/
  cli.rs          command line (hearsay ...)
  daemon.rs       background service: hotkeys, tray, IPC, capture → speech
  speech.rs       Kokoro via sherpa-onnx, chunked playback, Bluetooth wake-up
  phonemizer.rs   pronunciation: Kokoro lexicon + suffix rules + espeak-ng fallback
  normalize.rs    numbers, money, dates, times, abbreviations → words
  text.rs         cleanup and sentence chunking of selected text
  selection/      getting the highlighted text (Windows: UI Automation; Linux: AT-SPI, PRIMARY)
  platform/       start at login, install, GNOME shortcuts, Windows message loop
  tray.rs, ipc.rs, config.rs, model.rs, voices.rs
scripts/          dist builders
packaging/linux/  Dockerfile and .desktop file
PLAN.md           design notes and research
```

---

## How it works

1. **Capture:** on Ctrl+Alt+S, Hearsay asks the focused app for its selected text:
   - **Windows:** UI Automation, which doesn't touch the clipboard. If the app doesn't support it, Hearsay copies the selection with a simulated Ctrl+C and then restores your clipboard exactly as it was.
   - **Linux:** AT-SPI, the accessibility bus, or the PRIMARY selection (what middle-click pastes).
2. **Clean up:** joins wrapped lines and hyphenated words, and tidies bullets, Markdown and links. Numbers, money, dates and abbreviations are spelled out ("$5.99" becomes "five dollars and ninety-nine cents").
3. **Pronounce:** words are looked up in Kokoro's own pronunciation dictionary. Unknown words, such as names and jargon, go to espeak-ng.
4. **Speak:** the first few words are synthesized right away and played while the rest is prepared. Stop, pause, speed and voice changes take effect immediately.

The voice model is [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) v1.0 (Apache-2.0). It's downloaded from the [sherpa-onnx model releases](https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models) and checked against a pinned SHA-256.

## License

Hearsay is licensed under **GPL-3.0-or-later**, because it links espeak-ng (GPL-3.0) to pronounce unknown words. Building with `--no-default-features` drops espeak-ng; unknown words are then spelled out letter by letter. The Kokoro voice model is Apache-2.0.
