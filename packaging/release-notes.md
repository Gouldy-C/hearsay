**Highlight text in any app, press Ctrl+Alt+S, and hear it read aloud** by a natural-sounding neural voice (Kokoro) that runs entirely on your computer. It's free, works offline, and offers 28 English voices, female and male.

## ⬇️ Download

| System | Download | How to run |
|--------|----------|------------|
| **Windows 10 / 11** (64-bit) | **[hearsay-windows-x64-setup.exe](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-setup.exe)** | Run the installer. No admin rights needed. ([Portable zip](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-windows-x64-portable.zip): unzip and run `hearsayw.exe`.) |
| **Ubuntu / Debian** (24.04+, 64-bit) | **[hearsay-linux-amd64.deb](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-amd64.deb)** | `sudo apt install ./hearsay-linux-amd64.deb && hearsay install` |
| **Other Linux** (x86-64) | **[hearsay-linux-x64.tar.gz](https://github.com/Gouldy-C/hearsay/releases/latest/download/hearsay-linux-x64.tar.gz)** | `tar xzf hearsay-linux-x64.tar.gz && ./hearsay-*/install.sh` |

The installer:

- puts Hearsay in your Start Menu or app menu;
- downloads the voice (about 350 MB, one time only);
- starts Hearsay at login, and starts it right away.

Then highlight any text and press **Ctrl+Alt+S**. To choose a voice, use the speaker icon in the system tray.

> **Windows "protected your PC" warning?** The builds aren't code-signed yet. Click *More info → Run anyway*. Signing is in progress; see [docs/SIGNING.md](https://github.com/Gouldy-C/hearsay/blob/main/docs/SIGNING.md).

To check your download, compare it with the checksums in [`SHA256SUMS.txt`](https://github.com/Gouldy-C/hearsay/releases/latest/download/SHA256SUMS.txt).

## Hotkeys

| Keys | Action |
|------|--------|
| **Ctrl+Alt+S** | Read the highlighted text |
| Ctrl+Alt+X | Stop |
| Ctrl+Alt+P | Pause / resume |
| Ctrl+Alt+= / Ctrl+Alt+- | Faster / slower |
| Ctrl+Alt+C | Read the clipboard |

See the [README](https://github.com/Gouldy-C/hearsay#readme) for settings, troubleshooting, and building from source.
