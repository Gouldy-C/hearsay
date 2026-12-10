# Hearsay: Plan

A cross-platform **select-to-speak** tool. Highlight text in any application, press **Ctrl+Alt+S**, and a **local, natural-sounding neural voice** reads it aloud.

> Status (Dec 10, 2026): **v0.1 works on Windows.** The Ubuntu code paths are written and compile in an Ubuntu 26.04 container, but they haven't been tested on an Ubuntu desktop yet. See §0 for what was built and measured, and README.md for usage.

## 0. Implementation status and Phase 0 findings

**Built (one Rust crate, `src/`):**
- `speech.rs`: Kokoro through the official `sherpa-onnx` 2.0 crate, chunked and pipelined playback (rodio), instant stop/pause/speed/voice.
- `phonemizer.rs`, `normalize.rs`, `text.rs`: pronunciation and text cleanup.
- `selection/`: UIA and clipboard fallback on Windows; AT-SPI and PRIMARY on Linux.
- `daemon.rs`: event loop; `tray.rs`: female/male voice menu; `ipc.rs`; `cli.rs`.
- `platform/`: start at login, GNOME custom shortcuts.
- `model.rs`: downloader with a pinned SHA-256.

The plan's multi-crate workspace was simplified to one crate with modules, which is enough at this size.

**Measured on this PC (Ryzen 9 9900X, 8 synthesis threads):**
- Model load: 0.7–0.9 s, done once at service start.
- Synthesis speed: real-time factor about 0.15 (about 7× faster than real time).
- Hotkey → first audio: **about 0.2–0.3 s**. The target was under 0.5 s.
- UIA capture in Notepad: 20 ms.
- Simulated-copy fallback: 42 ms, and the clipboard was restored exactly.

**Key finding: sherpa-onnx 2.0 dropped espeak-ng, and its lexicon-only mode silently *skips* unknown words.** All numbers, names such as GitHub or Kubernetes, and even "reviewed" and "or" were dropped. So the app does its own pronunciation, following Kokoro's misaki design:
1. Kokoro's lexicon.
2. Rules for -s, -ed, -ing and 's.
3. Spelling out numbers, money, dates, times and abbreviations.
4. espeak-ng (through the `piper-phonemize` crate) only for words still unknown, with its IPA mapped into Kokoro's notation.

The result is passed to sherpa-onnx as phoneme codepoints. Because espeak-ng is GPL-3.0, the default build is GPL-3.0. Building with `--no-default-features` removes espeak, and unknown words are then spelled out letter by letter.

**Model chosen:** `kokoro-multi-lang-v1_0` at full precision, about 350 MB to download, with 28 English voices. A machine with less CPU could use the int8 build (`kokoro-int8-multi-lang-v1_0`, 132 MB). That would be a small change in `model.rs`.

**Still to do:**
- Test on an Ubuntu desktop and fill in §10.
- Choose the final female and male voices by ear (`hearsay samples`).
- Windows installer and signing.
- The Phase 0 comparison against Kitten TTS and Supertonic.
- Simulated copy on Linux.

## Decisions made

| Topic | Decision |
|-------|----------|
| Language | **Rust** |
| Speech | **A free, open-license neural TTS model, downloaded and run locally. Required.** It must be a really good, natural human-sounding voice. No cloud, no paid services, and no robotic system voice. |
| Voices | **At least one male and one female voice**, both high quality, **selectable** from the tray menu, the config file and the CLI. Switching is instant. |
| Default engine | **Kokoro-82M** (free, Apache-2.0) run through the official **`sherpa-onnx`** Rust crate. Final choice confirmed by the Phase 0 voice comparison (§5). |
| Main hotkey | **Ctrl+Alt+S**: read the selection |
| Linux target | **Ubuntu** (Debian-family): 26.04 LTS first, 24.04 LTS second, both on the default GNOME desktop. Other distros and desktops later. |
| Other platform | Windows 10/11 |

---

## 1. Goal and scope

### What we are building
- A small background app (daemon plus tray icon) that starts at login and keeps the voice model loaded in memory.
- **Ctrl+Alt+S → read the currently selected text** in whichever app has focus: browsers, editors, Office/LibreOffice, PDF viewers, terminals, Electron apps.
- Hotkeys to stop, pause/resume and change speed.
- **A male and a female voice to choose between**, both natural-sounding, switchable at any time.
- Runs **fully offline** once the model is downloaded. Text never leaves the machine, and everything is free.

### Not in v1
- A full screen reader like NVDA, Narrator or Orca, which navigates UI and announces focus. This is a **reading assistant**.
- Cloud voices.
- Linux distros other than Ubuntu, and desktops other than GNOME. The architecture leaves room for them (§9, Phase 5).

---

## 2. How it works

```
  ┌────────────┐   ┌──────────────────────┐   ┌──────────────┐   ┌──────────────────┐   ┌──────────┐
  │ Hotkey     │──▶│ Selection capture    │──▶│ Text cleanup │──▶│ Local neural TTS │──▶│ Audio out│
  │ Ctrl+Alt+S │   │ (strategy chain,     │   │ + sentence   │   │ (Kokoro via      │   │ (rodio)  │
  │ (per-OS)   │   │  per-OS)             │   │   chunking   │   │  sherpa-onnx)    │   │          │
  └────────────┘   └──────────────────────┘   └──────────────┘   └──────────────────┘   └──────────┘
        ▲                                                                  │
        │                       stop / pause / speed                       │
        └────────────────── controller (state machine) ◀───────────────────┘
```

Three hard parts:
1. **Getting the selected text out of an arbitrary app** (§3).
2. **A global hotkey on Wayland**, which is what Ubuntu uses (§4).
3. **Natural voice with low delay on an ordinary CPU** (§5).

---

## 3. Getting the selected text from any app

No OS has a single "give me the selected text" API that works everywhere. Each platform uses an ordered **strategy chain**. Each strategy returns text, returns "nothing here", or fails, and the chain moves to the next one. The first non-empty result wins.

### 3.1 Ubuntu (GNOME on Wayland)

Ubuntu 26.04 is **Wayland-only**: GNOME 50 removed the X11 session. Ubuntu 24.04 defaults to Wayland and still offers "Ubuntu on Xorg". Wayland is therefore the main target. X11 apps keep running through XWayland.

On Wayland, apps can't read other apps' selections or inject keystrokes by default, and **GNOME supports no clipboard data-control protocol**. So:

| # | Strategy | How | Notes |
|---|----------|-----|-------|
| 1 | **AT-SPI Text interface** (main path) | Over D-Bus: find the focused accessible object → `org.a11y.atspi.Text` `GetNSelections` / `GetSelection(n)` → `GetText(start, end)`. Uses the async `atspi` crate (pure Rust, zbus, from the Odilia hearsay project). | AT-SPI is D-Bus, not Wayland, so it works on GNOME Wayland. GTK, Qt, Firefox, LibreOffice and Chromium/Electron expose selections once accessibility is on (see below). Never touches the clipboard. |
| 2 | **PRIMARY selection through XWayland** | Read the X11 `PRIMARY` selection (what middle-click pastes) with `x11-clipboard`. | Works for X11 apps. **Phase 0 must test** whether Mutter's clipboard bridge also passes PRIMARY from native Wayland apps to a background X11 client. If it does, this becomes a strong second path for every app. |
| 3 | **Simulated copy** (last resort) | Inject `Ctrl+C` (`Ctrl+Shift+C` in terminals) through the XDG `RemoteDesktop` portal / libei, read the clipboard, restore it. | Shows a one-time consent dialog, and reading the clipboard from the background on GNOME has the same Wayland limits. Off by default. Build it only if Phase 0 shows real gaps. |

On a **24.04 Xorg session**, the order changes to PRIMARY → AT-SPI → XTest `Ctrl+C`. PRIMARY works for nearly every app there.

**Making AT-SPI reliable on Ubuntu:**
- At startup, set `org.a11y.Status.IsEnabled = true` on the accessibility bus. Also set the GNOME setting `org.gnome.desktop.interface toolkit-accessibility` to `true`. Chromium and Electron only build their accessibility tree when they detect these. This has a small performance cost, so it's a setting, default **on**.
- Fallback for stubborn Chromium/Electron apps: document the `--force-renderer-accessibility` flag.
- Never read password fields (`ROLE_PASSWORD_TEXT`).

### 3.2 Windows

| # | Strategy | How | Notes |
|---|----------|-----|-------|
| 1 | **UI Automation TextPattern** | `IUIAutomation::GetFocusedElement` → `GetCurrentPattern(UIA_TextPatternId)` → `GetSelection()` → `GetText(-1)` on each range. If the focused element has no TextPattern, walk up to the nearest ancestor that does. | Doesn't touch the clipboard. Works in Word, Outlook, Edge/Chrome, Firefox, Notepad, WinUI/WPF apps and Windows Terminal. Chromium builds its tree lazily, so retry once after a short delay. |
| 2 | **Win32 edit controls** | `EM_GETSEL` + `WM_GETTEXT` on standard `EDIT`/`RichEdit` controls. | Covers legacy apps. |
| 3 | **Simulated copy** | Save **every** clipboard format → record `GetClipboardSequenceNumber()` → wait until the hotkey's modifier keys are released → `SendInput` Ctrl+C → poll until the sequence number changes (~300 ms timeout) → read `CF_UNICODETEXT` → restore the clipboard. | Works almost everywhere. The text briefly appears in Win+V history. |

Windows notes: skip `UIA_IsPasswordPropertyId` elements. Elevated (admin) windows block both UIA and `SendInput` unless we're elevated or a signed `uiAccess` build; show a notice instead.

### 3.3 Shared rules
- **Wait for modifier release** before any simulated keystroke. Otherwise the app sees Ctrl+Alt+C instead of Ctrl+C. This is the most common bug in tools like this.
- **Always restore the clipboard**, including on errors and timeouts.
- **Log which strategy succeeded** per app, for the test matrix and for remembering the best strategy per app later.
- Capture budget: **about 400 ms**. After that, play a short "no text selected" sound.

---

## 4. Global hotkeys

### Ubuntu
Ubuntu 26.04 has GNOME 50 and **24.04 has GNOME 46**. GNOME's GlobalShortcuts portal only arrived in **GNOME 48**, so it doesn't exist on 24.04. The plan:

| Method | Works on | How |
|--------|----------|-----|
| **GNOME custom keybinding** (primary) | 24.04 and 26.04, Wayland and Xorg | On first run (or from the `.deb` post-install), add a custom shortcut through `gsettings` (`org.gnome.settings-daemon.plugins.media-keys custom-keybindings`) that runs `hearsay speak` when Ctrl+Alt+S is pressed. That tiny command sends the action to the running daemon over a Unix socket at `$XDG_RUNTIME_DIR/hearsay.sock`. No consent dialog, it survives reboots, and the user can see and change it in Settings → Keyboard. |
| GlobalShortcuts portal (optional) | 26.04 only | Through `ashpd`. Requires an installed `.desktop` file with a matching app ID (xdg-desktop-portal 1.21+). Keep this as an alternative in case the gsettings route has issues. |

Don't use an X11 key grab on Wayland: under XWayland it only sees keys pressed in other X11 windows.

### Windows
`RegisterHotKey`, through the `global-hotkey` crate.

### On both platforms
The CLI/IPC path always exists, so commands can also be scripted: `hearsay speak`, `hearsay say "text"`, `hearsay stop`. On Windows it uses a named pipe (`\\.\pipe\hearsay`). IPC goes through the `interprocess` crate.

### Default bindings
| Action | Default |
|--------|---------|
| Speak selection (if already speaking: stop and read the new selection) | **Ctrl+Alt+S** |
| Stop | Ctrl+Alt+X |
| Pause / resume | Ctrl+Alt+P |
| Faster / slower | Ctrl+Alt+= / Ctrl+Alt+- |
| Read clipboard | Ctrl+Alt+C |

Known conflict: JetBrains IDEs use Ctrl+Alt+S for Settings, and the global shortcut takes precedence over it. All bindings can be changed in the config.

---

## 5. Speech: local neural TTS (requirement)

### 5.1 Model choice

**Default: Kokoro-82M.**
- Apache-2.0 weights, 82M parameters, about 80–100 MB as an int8 ONNX model.
- Runs faster than real time on ordinary laptop CPUs, with no GPU or PyTorch needed.
- Free to download and use. It's still widely rated as the best natural-sounding local voice that runs well on a CPU.
- **Male and female voices come in the same model download.** Kokoro ships dozens of voices (American and British English, male and female) in one voice file next to the model. Each voice is just a speaker ID, so **switching voices is instant**: no second download and no model reload.

**Voice selection (male + female):**
- Phase 0 picks the **best-sounding female and best-sounding male voice** by ear. Starting candidates:
  - Female: `af_heart`, `af_bella`, `bf_emma`
  - Male: `am_michael`, `am_fenrir`, `bm_george`
- The winners become the two **featured voices** shown first in the menus. The default is female; you can change it.
- Ways to choose a voice:
  - **Tray menu → Voice →** Female (name) / Male (name) / More voices… The checked voice is saved to the config.
  - **Config file:** `voice = "af_heart"`.
  - **CLI:** `hearsay voices` lists them, with gender and accent. `hearsay voice am_michael` switches. `hearsay say --voice am_michael "hello"` uses a voice for one request.
  - **Optional hotkey** to toggle between the two featured voices (unbound by default).
  - **Preview:** picking a voice in the tray speaks a short sample, so you can hear it right away.

**Runtime: official `sherpa-onnx` Rust crate** (`OfflineTts` + `OfflineTtsKokoroModelConfig`).
- Maintained by the sherpa-onnx (k2-fsa) project itself, and the same code works on Windows and Linux.
- It also runs other model families, so we can switch models without new code.
- The older community crate `sherpa-rs` is deprecated; don't use it.

**Phase 0 comparison (blind listening + measurements), all through sherpa-onnx:**

Every candidate must be **free, open-licensed, run locally, and offer good male *and* female voices**.

| Candidate | Why consider it |
|-----------|-----------------|
| **Kokoro-82M** (int8 and fp32) | Expected winner: proven quality and speed |
| **Kitten TTS 2 Mini** (Nov 2026) | Same size as Kokoro, more voices; claims similar quality. Need to confirm sherpa-onnx supports it. |
| **Supertonic** | Very fast; sherpa-onnx has a Rust example for it |
| *MOSS-TTS-Nano* (stretch) | 48 kHz, real time on 4 cores; check whether sherpa-onnx/ONNX support is mature |

Ruled out:
- **Piper:** quick, but sounds noticeably more robotic than Kokoro.
- **XTTS, F5, Chatterbox (full), Fish, Breeze:** need a GPU, or their weights are licensed for non-commercial use only.
- **System voices (SAPI/OneCore, speech-dispatcher):** only an emergency fallback if the model fails to load, and the app announces that it's using one.

### 5.2 Keeping the delay low on a CPU
Goal: **first audio under 500 ms** after the hotkey on a 4-core laptop. Then play continuously with no gaps between sentences.

1. **Keep the model loaded.** The daemon loads the model at startup and keeps it in memory (expected 200–500 MB RAM; measure in Phase 0). It also runs one tiny warm-up synthesis so the first real request isn't slow.
2. **Short first chunk.** Split text into sentences. If the first sentence is long, split it at a comma or clause boundary at about 15–20 words. Synthesize that piece immediately.
3. **Pipeline.** While chunk *n* plays, synthesize chunk *n+1* on a worker thread.
4. **Threads:** set `num_threads` to the number of physical cores (configurable).
5. **Speed control:** use Kokoro's own `speed` parameter rather than speeding up the audio, so the voice keeps its natural pitch.
6. **Stop/pause:** stop clears the audio sink and the synthesis queue. Pause pauses the sink.
7. **GPU (later, optional):** sherpa-onnx can use CUDA on Linux and DirectML on Windows. The CPU must be good enough on its own.

### 5.3 Text cleanup before speaking
Clean up the text so it reads naturally:
- Collapse whitespace.
- Join words broken across lines (`exam-\nple` → `example`).
- Turn single line breaks into spaces, and paragraph breaks into short pauses.
- Shorten URLs to "link to github.com".
- Optionally remove Markdown and code symbols.
- Read common abbreviations correctly ("e.g.", "Dr.").
- Cap text at about 50k characters, with a warning above that.

### 5.4 Model download and storage
- **The model is downloaded once, for free**, on first run (or by `hearsay install-model`). It comes from sherpa-onnx's published Kokoro model packages on GitHub releases, with a progress notification and a SHA-256 check. A single download of roughly 100 MB contains all voices, male and female.
- Store models in `~/.local/share/hearsay/models/` on Ubuntu and `%LOCALAPPDATA%\hearsay\models\` on Windows.
- Optionally offer an "offline installer" build with the model bundled in.

### 5.5 Licensing check (before anything is distributed)
- **Kokoro weights:** Apache-2.0. Check each voice pack's notes.
- **Phonemizer:** resolved in §0. sherpa-onnx 2.0 itself no longer contains espeak-ng. We link espeak-ng (GPL-3.0) ourselves for unknown words, so the default build is GPL-3.0. That's fine for a free, open-source app. `--no-default-features` gives an espeak-free build.

---

## 6. Tech stack (Rust)

| Concern | Ubuntu | Windows |
|---------|--------|---------|
| Neural TTS | **`sherpa-onnx`** (official crate) | **`sherpa-onnx`** |
| Audio output | `rodio` (ALSA → PipeWire on Ubuntu) | `rodio` (WASAPI) |
| Hotkey | gsettings custom keybinding + IPC; `ashpd` portal optional | `global-hotkey` |
| Selection: accessibility API | `atspi` + `zbus` | `windows` crate (UIA COM) or `uiautomation` |
| Selection: clipboard/PRIMARY | `x11-clipboard` (via XWayland) | `windows` (raw clipboard, all formats) |
| Key injection | `ashpd` RemoteDesktop (last resort) | `windows` `SendInput` |
| Tray icon | `tray-icon` (AppIndicator; Ubuntu ships the extension) | `tray-icon` |
| IPC | `interprocess` (Unix socket) | `interprocess` (named pipe) |
| Config | `serde` + `toml`, `directories` | same |
| Async, logging | `tokio`, `tracing` | same |

Ubuntu build dependencies: `build-essential pkg-config libasound2-dev libxdo-dev libgtk-3-dev` (the last two for the tray icon), plus the sherpa-onnx shared libraries (use its prebuilt ones, or point `SHERPA_ONNX_LIB_DIR` at a build).

---

## 7. Architecture and repo layout

```
hearsay/
├── PLAN.md
├── Cargo.toml                  # workspace
├── crates/
│   ├── sr-core/                # traits, controller state machine, text cleanup, chunking, config
│   ├── sr-tts/                 # sherpa-onnx engine, model manager (download/verify), audio pipeline
│   ├── sr-linux/               # AT-SPI, XWayland PRIMARY, gsettings keybinding setup, portal (optional)
│   ├── sr-windows/             # UIA, Win32 edit controls, clipboard+SendInput, RegisterHotKey
│   └── sr-app/                 # binary: daemon, tray, CLI (speak, say, stop, pause, voices, doctor)
├── spikes/                     # Phase 0 throwaway experiments
├── packaging/
│   ├── ubuntu/                 # cargo-deb config, .desktop, autostart, postinst (keybinding)
│   └── windows/                # MSI (WiX), winget manifest
└── docs/
```

### Core traits (sketch)
```rust
#[async_trait]
pub trait SelectionStrategy: Send + Sync {
    fn name(&self) -> &'static str;
    async fn capture(&self, ctx: &CaptureContext) -> Result<Option<String>, CaptureError>;
}

pub trait Synthesizer: Send {
    /// Returns mono f32 PCM at `sample_rate()`.
    fn synthesize(&mut self, text: &str, voice: VoiceId, speed: f32) -> Result<Vec<f32>>;
    fn sample_rate(&self) -> u32;
    fn voices(&self) -> &[Voice];
}
```

Playback, the chunk queue, pause/stop and speed changes are handled once in `sr-tts` above the `Synthesizer` trait. Trying a different model only means adding a new `Synthesizer` implementation.

### Running the app
- **Ubuntu:** XDG autostart entry (`~/.config/autostart/hearsay.desktop`), or a systemd user unit.
- **Windows:** per-user `Run` registry key.
- Single instance via the IPC endpoint: a second launch passes its command to the running instance and exits.

---

## 8. Configuration

`~/.config/hearsay/config.toml` on Ubuntu, `%APPDATA%\hearsay\config.toml` on Windows:

```toml
[hotkeys]
speak = "Ctrl+Alt+S"
stop = "Ctrl+Alt+X"
pause = "Ctrl+Alt+P"
faster = "Ctrl+Alt+Equal"
slower = "Ctrl+Alt+Minus"
read_clipboard = "Ctrl+Alt+C"

[speech]
model = "kokoro-82m-int8"
voice = "af_heart"           # the voice in use
featured_female = "af_heart" # shown first in the tray menu
featured_male = "am_michael"
speed = 1.0              # 0.5 – 2.0, passed to the model
volume = 1.0
threads = 0              # 0 = number of physical cores
first_chunk_words = 18

[capture]
strategies = "auto"      # or an explicit ordered list
allow_simulated_copy = true   # Windows default true; Ubuntu default false
timeout_ms = 400

[text]
strip_markdown = false
shorten_urls = true
max_chars = 50000

[linux]
enable_accessibility_on_start = true
```

---

## 9. Implementation phases

### Phase 0: Risk spikes (do first, in `spikes/`)
1. **Voice comparison** (the most important spike, since voice quality is a requirement):
   - A Rust CLI using `sherpa-onnx` that speaks the same 5 test passages with each candidate model and voice (§5.1). Passages: news prose, dialogue, numbers/dates, a technical paragraph, a long sentence.
   - Measure: time to first audio, real-time factor, RAM, and model load time, on this Windows machine and on Ubuntu.
   - Outputs WAV files side by side for each model and voice. **You pick the best female and best male voice by ear.**
2. **Ubuntu selection:** AT-SPI on 26.04 (and 24.04) across Firefox, Chrome, GNOME Text Editor, LibreOffice Writer, GNOME Terminal, VS Code and a PDF viewer. Also test XWayland PRIMARY with native Wayland apps.
3. **Ubuntu hotkey:** a gsettings custom keybinding → `hearsay speak` → Unix socket. Measure the delay.
4. **Windows selection:** UIA across Chrome, Edge, Firefox, Word, Notepad, VS Code, Windows Terminal and Acrobat; clipboard fallback with full save/restore.

**Exit criteria:** chosen model and voice; filled-in test matrix (§10); confirmed strategy order per platform.

### Phase 1: Core + speech engine (works on both platforms)
- Workspace, `sr-core` (controller, text cleanup, chunking, config), `sr-tts` (sherpa-onnx, model download, pipelined playback).
- CLI `hearsay say "text"`, `say --file notes.txt`, `voices`, `voice <name>`, `install-model`.
- **Done when:**
  - The model downloads and verifies on first run.
  - `say` on a long article starts speaking in under 500 ms on CPU and plays without gaps.
  - Stop/pause/speed respond immediately.
  - Switching between the male and female voice takes effect on the next sentence.

### Phase 2: Ubuntu integration
- `sr-linux`: AT-SPI → XWayland PRIMARY chain, accessibility switch-on, gsettings keybinding setup, daemon + IPC, autostart, and a tray icon with the Voice menu (featured female/male, more voices, preview sample).
- **Done when:** on Ubuntu 26.04, highlighting text in Firefox, Chrome, LibreOffice, GNOME Text Editor and VS Code then pressing Ctrl+Alt+S reads it, and the same works on 24.04.

### Phase 3: Windows integration
- `sr-windows`: UIA → Win32 → clipboard chain, `RegisterHotKey`, tray icon, autostart.
- **Done when:** the same flow works in Chrome, Edge, Word, Notepad and VS Code, and the clipboard is unchanged afterwards.

### Phase 4: Polish and packaging
- `hearsay doctor` command: reports session type, AT-SPI state, keybinding installed, model present, audio device, and which strategy works in the focused app.
- Settings window (`egui`): voice preview, speed, hotkey rebinding.
- Per-app strategy memory.
- **Ubuntu: `.deb` via `cargo-deb`**, which registers the keybinding for the user on first launch and installs autostart. Optionally a PPA.
- Windows: MSI + winget, code signed.

### Phase 5: Later
- Other distros and desktops: KDE Plasma (data-control PRIMARY), Sway/Hyprland, Fedora; Flatpak.
- GPU acceleration; more models as they appear (the `Synthesizer` trait makes them easy to add).
- OCR mode: drag a box to read text in images and scanned PDFs.
- Word highlighting while reading; continuous "read from here".
- macOS port.

---

## 10. Test matrix

Fill in during Phase 0. ✅ = works, 🟡 = only via fallback, ❌ = no.

| App | Ubuntu 26.04 AT-SPI | Ubuntu XWayland PRIMARY | Ubuntu 24.04 (Wayland) | Win UIA | Win clipboard |
|-----|---------------------|-------------------------|------------------------|---------|---------------|
| Firefox | | | | | |
| Chrome / Chromium | | | | | |
| Edge | n/a | n/a | n/a | | |
| LibreOffice Writer / MS Word | | | | | |
| GNOME Text Editor / Notepad | | | | | |
| VS Code (Electron) | | | | | |
| Slack / Discord (Electron) | | | | | |
| PDF viewer (Papers/Evince / Acrobat) | | | | | |
| Terminal (GNOME Terminal / Windows Terminal) | | | | | |

Automated tests:
- Unit tests for text cleanup and chunking, the controller and the config.
- Golden-audio smoke test: synthesize a fixed sentence and check duration and non-silence.
- Mock `SelectionStrategy`/`Synthesizer` integration tests.
- Ubuntu CI with a GTK test app for AT-SPI; Windows CI with a WinForms text box for UIA.

---

## 11. Risks and mitigations

| Risk | Mitigation |
|------|-----------|
| Kokoro too slow to start speaking on weaker CPUs | Model kept loaded + warm-up, short first chunk, pipelining, int8 model, thread tuning; optional GPU later; Kitten/Supertonic as faster alternatives |
| Voice doesn't sound natural enough to you | Phase 0 listening test across models and voices before anything is built on top of it |
| GPL phonemizer (espeak-ng) in sherpa-onnx | Fine for personal use; resolve before distributing (lexicon-only setup or confirm how it's linked) |
| An app on GNOME Wayland doesn't expose text via AT-SPI | Accessibility flags; XWayland PRIMARY; OCR mode later; `doctor` reports it |
| No GlobalShortcuts portal on Ubuntu 24.04 | GNOME custom keybinding + IPC works on both releases |
| Hotkey conflicts (e.g. JetBrains Ctrl+Alt+S) | Configurable; `doctor` warns |
| Clipboard fallback on Windows pollutes history | Prefer UIA; always restore; setting to turn it off |
| Elevated windows on Windows | Clear message; optional signed `uiAccess` build |
| Reading sensitive text | Skip password fields; fully offline |

---

## 12. Open questions

1. **Ubuntu test machine:** development happens on this Windows PC. For Ubuntu we need a real install or a VM (VirtualBox/Hyper-V/VMware with Ubuntu 26.04 desktop). WSL won't work: it has no GNOME desktop.
2. **Hardware:** what CPU and RAM will this mostly run on? That decides whether the int8 or fp32 model is the default.
3. **Language:** English only for now, or other languages too? Kokoro covers several, with fewer voices outside English.

---

## 13. Research sources

- Local TTS landscape (2026): [vdf.ai: best local TTS models](https://vdf.ai/blog/best-local-tts-models/), [The AI Bench: local voice models](https://theaibench.ai/use-cases/voice/), [pinggy: self-hosted TTS](https://pinggy.io/blog/best_open_source_self_hosted_text_to_speech_models/), [localaimaster: Kokoro vs Chatterbox vs XTTS](https://localaimaster.com/blog/best-local-tts-models), [builderai: open-weight TTS](https://builderai.tools/blog/open-weight-text-to-speech-models-2026), [localaifrontier](https://localaifrontier.com/blog/best-local-tts-models/)
- sherpa-onnx Rust: [official sherpa-onnx crate docs](https://docs.rs/sherpa-onnx/latest/sherpa_onnx/), [k2-fsa/sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), [sherpa-rs (deprecated)](https://github.com/thewh1teagle/sherpa-rs)
- Piper status/licensing: [rhasspy/piper (archived)](https://github.com/rhasspy/piper), [OHF-Voice/piper1-gpl](https://github.com/OHF-Voice/piper1-gpl)
- Ubuntu 26.04 Wayland-only: [OMG! Ubuntu: 26.04 released](https://www.omgubuntu.co.uk/2026/04/ubuntu-26-04-lts-released), [LinuxConfig: Wayland on 26.04](https://linuxconfig.org/how-to-disable-wayland-on-ubuntu-26-04), [ap7i: Resolute Raccoon overview](https://ap7i.com/posts/ubuntu-26-04-resolute-raccoon)
- GlobalShortcuts portal: [obs-studio PR #13680](https://github.com/obsproject/obs-studio/pull/13680), [Wayland global shortcuts notes (GNOME 50 app-ID)](https://github.com/aaddrick/claude-desktop-debian/blob/main/docs/learnings/wayland-global-shortcuts-portal.md), [NexQ #222](https://github.com/naxhq/NexQ/issues/222)
- Wayland clipboard: [Clipmer support matrix](https://clipmer.app/wayland-clipboard-support), [Clipmer explainer](https://clipmer.app/blog/clipboard-managers-on-wayland), [CrossPaste PR #5173](https://github.com/CrossPaste/crosspaste-desktop/pull/5173), [arboard](https://github.com/1Password/arboard), [waterkit PR #196](https://github.com/water-rs/waterkit/pull/196)
- AT-SPI: [atspi crate](https://github.com/luukvanderduim/atspi), [atspi Text proxy](https://codebrowser.dev/slint/crates/atspi_proxies/src/text.rs.html), [libatspi Text.get_selection](https://docs.gtk.org/atspi2/method.Text.get_selection.html), [AT-SPI architecture](https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/architecture.html)
- Windows UIA: [UIA GetSelection gist](https://gist.github.com/ambyte/f2e77c771b6b816bdea0), [TextSelectionReader gist](https://gist.github.com/sw897/742d6ad7bbb6ab083ad65eb209736cc7), [Jayway blog](https://blog.jayway.com/2013/02/06/how-to-get-selected-text-from-another-windows-program/), [TextPattern.GetSelection](https://learn.microsoft.com/zh-cn/dotnet/api/system.windows.automation.textpattern.getselection)
