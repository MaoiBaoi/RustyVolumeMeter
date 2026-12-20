<div align="center">
  <h1>RustyVolumeMeter</h1>
  <p>
    <strong>Ultra-lightweight, interactive LiquidGlass Volume OSD written in pure Rust — inspired by HyperGlass &amp; built for the RustyFiles community.</strong>
  </p>
</div>

<p align="center">
  <img src="docs/preview.gif" alt="RustyVolumeMeter LiquidGlass OSD animated preview (Dark &amp; Light adaptive)" width="520" /><br />
  <sub><b>LiquidGlass Mode (Default)</b> — Live backdrop blur, chromatic edge refraction, 3D micro-tilt &amp; mute toggle across dark &amp; light desktops</sub>
</p>

<p align="center">
  <img src="docs/preview_gaming.png" alt="RustyVolumeMeter Ultra Lightweight Gaming Mode preview (Dark &amp; Light)" width="520" /><br />
  <sub><b>Ultra Lightweight / Gaming Mode</b> — <code>0.27 ms</code> render time, <code>~0.00%</code> CPU (skips screen capture, blur, caustics &amp; 3D tilt)</sub>
</p>

## App Icons

| Volume OSD &amp; Tray | Companion Settings App |
| :---: | :---: |
| <img src="assets/volumemeter.png" width="84" alt="RustyVolumeMeter Icon" /> | <img src="assets/settings.png" width="84" alt="RustyVolumeMeter Settings Icon" /> |
| `RustyVolumeMeter` | `RustyVolumeMeterSettings` |

---

## Why RustyVolumeMeter?

- **Lightweight First**: Pure-Rust renderer and vector UI (`0%` idle CPU, zero WebView/Electron/GDI+ bloat, no external runtime dependencies).
- **Adaptive LiquidGlass**: Live backdrop blur & edge refraction with chromatic caustics, smooth dark/light background adaptation, and subtle 3D micro-tilt on volume changes.
- **Interactive Controls**: Drag the glass capsule directly with your mouse, scroll with the wheel over the OSD, or click the speaker icon to toggle mute.
- **Live-Configurable Companion Settings UI**: Dedicated `RustyVolumeMeterSettings` binary & CLI with live hot-reload via `config.toml`:
  - **CPU (Default)** vs. **GPU Compute** (Direct3D 11 HLSL on Windows, shared `wgpu`/WGSL shader spec included)
  - **Remove Edge Refraction Effect** (cleaner minimal frost while keeping slider button color)
  - **Ultra Lightweight / Gaming Mode** (disables blur, screen capture, caustics & 3D tilt for minimum frame overhead)
- **Clean Cross-Platform Split**: Pure-Rust `core` engine decoupled from OS audio & overlay backends (`Windows`, `macOS`, `Linux`).

---

## Performance &amp; Gaming Mode

When hidden (idle), **RustyVolumeMeter** uses **`0%` CPU** and **`~16.7 MB` RAM** across all modes. While actively animating, **Ultra Lightweight / Gaming Mode** skips screen capture, blur, caustics, and 3D tilt—cutting render cost by **~13.8×**:

| Mode | Frame Render Time | Active System CPU (12-thread) | RAM (Working Set) |
| :--- | :---: | :---: | :---: |
| **Normal LiquidGlass (CPU)** | `2.02–3.69 ms` (`@ 60 FPS`) | `1.44%` | `21.2 MB` |
| **No Edge Refraction** | `0.94 ms` (`@ 60 FPS`) | `0.99%` | `21.2 MB` |
| **Ultra Lightweight / Gaming Mode** | **`0.27 ms`** (`@ 30 FPS`) | **`~0.00%`** (`< 0.8%` of 1 core peak) | **`20.4 MB`** |

---

## Platform & Audio Matrix

| Target | Audio Backend | Overlay / UI Backend | App & Dock Icons |
| :--- | :--- | :--- | :--- |
| **Windows** | WASAPI (`IAudioEndpointVolume`) | Win32 Layered Window + `BitBlt` / D3D11 + Tray | Hybrid DIB+PNG `.ico` + `WM_SETICON` + Tray |
| **macOS** | CoreAudio (`AudioObject` / Listener) | Borderless `NSWindow` + `CGWindowListCreateImage` + `NSStatusBar` | `.app` Bundle + `AppIcon.icns` + `NSApplication` |
| **Linux** | PipeWire (`wpctl`) / PulseAudio (`pactl`) | X11 ARGB Compositor Overlay + Wayland Translucent Fallback | EWMH `_NET_WM_ICON` (`c_ulong`) + `.desktop` + 512px PNG |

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

- **Windows**: Run `packaging\windows\install.ps1` (installs to `%LOCALAPPDATA%\RustyVolumeMeterCross`, adds Start Menu Settings shortcut, registers autostart). Remove anytime with `uninstall.ps1`.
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
│   ├── preview.gif                    # Animated LiquidGlass Dark/Light & Mute showcase
│   ├── preview_gaming.png             # Ultra Lightweight / Gaming Mode showcase
│   ├── preview.png                    # Generated pure-Rust OSD showcase preview
│   └── VOICEMEETER_INTEGRATION.md     # Drop-in AudioBackend notes for VoiceMeeter
├── packaging/
│   ├── windows/                       # install.ps1 & uninstall.ps1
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
