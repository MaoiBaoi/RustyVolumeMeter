<div align="center">
  <h1>RustyVolumeMeter</h1>
  <p>
    <strong>Ultra-lightweight, interactive LiquidGlass Volume OSD written in pure Rust. Inspired by HyperGlass &amp; built for the RustyFiles community, but also usable as standalone.</strong>
  </p>
</div>

<p align="center">
  <img src="docs/preview_hq.webp" alt="RustyVolumeMeter LiquidGlass Mode vs. Ultra Lightweight Gaming Mode synchronized preview" width="520" /><br />
  <sub><b>LiquidGlass vs. Gaming Mode</b>: Live backdrop blur, chromatic refraction &amp; 3D micro-tilt vs. <code>0.27 ms</code> render time / <code>~0.00%</code> CPU.</sub>
</p>

<p align="center">
  <img src="docs/preview_gesture.webp" alt="RustyVolumeMeter circle gesture spawning LiquidGlass pill and expanding into the per-app mixer" width="520" /><br />
  <sub><b>Circle Gesture &amp; Per-App Mixer (v1.1.0)</b>: Draw 2 to 3 circles to summon, right-click to expand, drag faders or scrollbar, click outside to dismiss.</sub>
</p>

### Quick Start

1. **Summon at your cursor:** Draw 2 to 3 quick circles with your mouse and pause briefly. The volume pill appears with the slider knob right under your cursor.
2. **Adjust master volume:** Drag the knob or scroll to change volume, or click the speaker icon to mute.
3. **Open the per-app mixer:** Right-click the pill to expand individual app sliders (click an app icon to mute, drag or scroll over an app's icon/slider to adjust volume by `+/-2%`). Height adapts automatically to 1 to 4 active apps; with 5+ apps, scroll over the right-side percentage column or scrollbar, or drag the hover-expanding scrollbar. Wallpaper Engine is pinned to the bottom row.
4. **Reposition & resize (volume keys only):** Enable **Edit position & size** in `RustyVolumeMeterSettings` to pin the pill on screen with a draggable **Drag to move** badge and a floating size slider (`70%` to `200%`) directly underneath. Hovering shows the 4-way move cursor; click **Done**, right-click, or uncheck the box to save and exit (circle gesture always stays under your cursor). Scaling renders directly from internal 2x supersampled buffers with native hinted Segoe UI digits so text and controls stay sharp up to `200%`.
5. **Dismiss:** Click anywhere outside the pill or mixer to fade it out immediately, or move the cursor outside either one to auto-hide after a `0.25 s` grace delay. Inside the mixer it auto-hides after `1.0 s` idle following an action or mouse movement (`1.5 s` right after opening without moving). Circle detection pauses while the pill or mixer is visible.

### Gesture Settings (`RustyVolumeMeterSettings`)

All changes apply live without restarting:
- **Enable circle mouse gesture** (default: on)
- **Active while gaming (fullscreen)** (default: off)
- **Direction:** Only Right (default), Only Left, or Left / Right
- **Turns (1 to 10):** Min / Max range (default: 2 to 3), plus **Strict (min only)** to reject extra circles
- **Min / Max circle size (px):** Ignore circles that are too small or too large (default: 42 to 520 px)
- **Min speed (px/s):** Prevent slow accidental loops from triggering (default: 220 px/s)

### Position, Reliability & Diagnostics (`v1.1.3`)

- **Edit position & size:** Toggle edit mode from Settings to drag the pill (or the **Drag to move** badge) anywhere across single or multi-monitor setups and resize live from `70%` to `200%` with **Reset** back to bottom-center / `100%`.
- **Always-crisp digits:** Native hinted Segoe UI Semibold digits stay sharp on Windows on every frame, including during the subtle 3D micro-tilt.
- **Zone-based mixer scrolling:** In the expanded mixer, scrolling over an icon or slider adjusts that row's volume (`+/-2%`); scrolling over the right percentage column or scrollbar scrolls the app list.
- **Smoother mixer expansion:** 240 ms cubic ease-out paced by a scoped high-resolution timer (`timeBeginPeriod(1)` only while animating), cached backdrop blur, paused live-blur capture during expand, optimized glass shader, and alpha-only fade-out updates.
- **Tray & debug options:** Optional **Run without tray icon** (with a **Quit OSD** button in Settings) and opt-in **Enable debug logging (`debug.log`)** with 1 MB auto-rotation (`debug.log.old`) plus an **Open Logs** button. Unhandled panics always record to `crash.log`.
- **Windows 10/11 OSD suppression & recovery:** 4-layer native volume OSD suppression (`LWA_ALPHA = 0`, empty `SetWindowRgn` on `NativeHWNDHost` and `DirectUIHWND`, off-screen park at `-32000,-32000`, and `SW_HIDE`, fully restored on disable) with `SetWinEventHook(EVENT_OBJECT_SHOW)` plus automatic recovery after sleep, display changes, audio endpoint loss, or Explorer restarts (`TaskbarCreated`).
- **macOS & Linux parity (Wave 1):** Added `debug.log`/`crash.log`, live `hide_tray_icon` (macOS), config-based custom position & 2x-supersampled scaling (`70%` to `200%`), and circle gesture support (`NSEvent.mouseLocation` on macOS, `XQueryPointer` on Linux X11).

---

## App Icons

<div align="center">

| Volume OSD &amp; Tray | Companion Settings App |
| :---: | :---: |
| <img src="assets/volumemeter.png" width="84" alt="RustyVolumeMeter Icon" /> | <img src="assets/settings.png" width="84" alt="RustyVolumeMeter Settings Icon" /> |
| `RustyVolumeMeter` | `RustyVolumeMeterSettings` |

</div>

---

## Why RustyVolumeMeter?

- **Lightweight First**: Pure-Rust renderer and vector UI (`0%` idle CPU, zero WebView/Electron/GDI+ bloat, no external runtime dependencies).
- **Adaptive LiquidGlass**: Live backdrop blur & edge refraction with chromatic caustics, smooth dark/light background adaptation, and subtle 3D micro-tilt on volume changes.
- **Interactive Controls**: Drag the glass capsule directly with your mouse, scroll with the wheel over the OSD, or click the speaker icon to toggle mute.
- **Live-Configurable Companion Settings UI**: Dedicated `RustyVolumeMeterSettings` binary & CLI with live hot-reload via `config.toml`:
  - **CPU (Default)** vs. **GPU Compute** (Direct3D 11 HLSL on Windows, shared `wgpu`/WGSL shader spec included)
  - **Remove Edge Refraction Effect** (cleaner minimal frost while keeping slider button color)
  - **Ultra Lightweight / Gaming Mode** (disables blur, screen capture, caustics & 3D tilt for minimum frame overhead)
  - **Auto Gaming Mode (detect fullscreen)** (default: off; automatically enables Ultra Lightweight / Gaming Mode while a fullscreen game is active on Windows or Linux X11 and returns to full LiquidGlass afterwards without changing your saved preset)
- **Clean Cross-Platform Split**: Pure-Rust `core` engine decoupled from OS audio & overlay backends (`Windows`, `macOS`, `Linux`).

---

## Performance &amp; Gaming Mode

When hidden (idle), **RustyVolumeMeter** uses **`0%` CPU** and **`~16.7 MB` RAM** across all modes. While actively animating, **Ultra Lightweight / Gaming Mode** skips screen capture, blur, caustics, and 3D tilt, cutting render cost by **~13.8×**:

| Mode | Frame Render Time | Active System CPU (12-thread) | RAM (Working Set) |
| :--- | :---: | :---: | :---: |
| **Normal LiquidGlass (CPU)** | `2.02–3.69 ms` (`@ 60 FPS`) | `1.44%` | `21.2 MB` |
| **No Edge Refraction** | `0.94 ms` (`@ 60 FPS`) | `0.99%` | `21.2 MB` |
| **Ultra Lightweight / Gaming Mode** | **`0.27 ms`** (`@ 30 FPS`) | **`~0.00%`** (`< 0.8%` of 1 core peak) | **`20.4 MB`** |

---

## Platform & Audio Matrix

| Target | Audio Backend | Overlay / UI Backend | Autostart | Hide System Volume OSD |
| :--- | :--- | :--- | :--- | :--- |
| **Windows** | WASAPI (`IAudioEndpointVolume` + per-app mixer) | Win32 Layered Window + `BitBlt` / D3D11 + Tray | `HKCU\...\Run` (default: on) | Built-in Win10/11 window hider (default: on) |
| **macOS** | CoreAudio (`AudioObject` / Listener) | Borderless `NSWindow` + `CGWindowListCreateImage` + `NSStatusBar` | `~/Library/LaunchAgents/*.plist` | Not supported yet (`OSDUIHelper` requires SIP/Media-Key tap) |
| **Linux** | PipeWire (`wpctl`) / PulseAudio (`pactl`) | X11 ARGB Compositor Overlay + Wayland Translucent Fallback | `~/.config/autostart/*.desktop` | KDE Plasma (`plasmarc` via `kwriteconfig6`/`5`); GNOME uses extensions; tiling WMs have none |

*Note: Tested on Windows 11. The macOS and Linux backends, settings dialogs, autostart writers, and KDE Plasma OSD toggle have not yet been tested on real macOS or Linux hardware. Circle gesture is available on Windows, macOS, and Linux X11 (pure Wayland blocks global pointer polling); per-app mixer and drag-to-move overlay are currently Windows-only.*

### VoiceMeeter & Custom Audio Backends

Because VoiceMeeter bypasses the standard Windows master volume endpoint, an optional adapter can be dropped straight behind the shared [`AudioBackend`](src/platform/mod.rs) trait without modifying any rendering, glass physics, or settings code. See [docs/VOICEMEETER_INTEGRATION.md](docs/VOICEMEETER_INTEGRATION.md) for the exact implementation blueprint (`VoicemeeterRemote64.dll` runtime load + bus scalar mapping + fallback).

---

## Quick Start

### Build from Source

```bash
cargo build --release
```

Generate a test preview render (`docs/preview.png`) on any OS:

```bash
./target/release/RustyVolumeMeter --preview docs/preview.png
```

### Install & Package

- **Windows (Portable)**: Extract the ZIP anywhere and run `RustyVolumeMeter.exe`. On first launch it automatically creates `config.toml`, enables **Start with Windows**, and activates **Hide Windows volume OSD**. Open settings anytime via the tray icon or `RustyVolumeMeterSettings.exe`.
- **Linux**: Run `./packaging/linux/install.sh` (installs binaries to `~/.local/bin`, 512×512 icons to `hicolor`, and `.desktop` launchers).
- **macOS**: Run `./packaging/macos/package_apps.sh` (builds `RustyVolumeMeter.app` and `RustyVolumeMeter Settings.app` with `.icns` icons).

### Settings & CLI Flags

Settings live in your OS standard config directory (`config.toml`) and reload automatically while the OSD is running:
- Windows: `%APPDATA%\RustyVolumeMeterCross\config.toml`
- macOS: `~/Library/Application Support/RustyVolumeMeterCross/config.toml`
- Linux: `~/.config/RustyVolumeMeterCross/config.toml`

You can also automate toggles via CLI:

```bash
RustyVolumeMeterSettings --no-refraction --test
RustyVolumeMeterSettings --gaming
RustyVolumeMeterSettings --reset --test
```

---

## Repository Layout

```text
├── .github/workflows/ci-release.yml   # Multi-OS CI & release packaging (Win/macOS/Linux)
├── assets/                            # Transparent 512x512 PNG & Hybrid DIB+PNG .ico assets
├── docs/
│   ├── preview_hq.webp                # Lossless rounded LiquidGlass vs. Gaming Mode WebP showcase
│   ├── preview_gesture.webp           # Lossless circle gesture & per-app mixer WebP showcase
│   ├── preview.png                    # Generated pure-Rust OSD showcase preview
│   └── VOICEMEETER_INTEGRATION.md     # Drop-in AudioBackend notes for VoiceMeeter
├── packaging/
│   ├── macos/                         # .app & .icns bundle builder
│   └── linux/                         # .desktop launchers & hicolor icon installer
└── src/
    ├── config/                        # Cross-platform TOML config & hot-reload triggers
    ├── core/                          # Platform-free LiquidGlass physics, UI & PNG/ICO codecs
    ├── gpu/                           # GpuGlassBackend, WGSL shader spec & Windows D3D11
    └── platform/                      # Windows, macOS & Linux OS/Audio backends
```

## Credits & License

- **Created by:** [MaoiBaoi](https://github.com/MaoiBaoi)
- **Partner in Crime (AI Co-Developer):** Antigravity (Google DeepMind)
- **Inspired by:** HyperGlass & [RustyFiles](https://github.com/gelenmedya)

Released under the [MIT License](LICENSE).
