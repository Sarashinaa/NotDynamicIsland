<div align="center">

# NotDynamicIsland

**Native Dynamic Island, Liquid Glass Dock, and System Tray for Windows 10 and 11, written in pure Rust.**

[![Release](https://img.shields.io/github/v/release/Sarashinaa/NotDynamicIsland?color=0A84FF&label=Release&style=flat-square)](https://github.com/Sarashinaa/NotDynamicIsland/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows_10_%7C_11-0078D4?style=flat-square&logo=windows)](https://microsoft.com/windows)
[![Binary Size](https://img.shields.io/badge/Binary_Size-%3C_1.5_MB-blueviolet?style=flat-square)]()
[![License](https://img.shields.io/badge/License-MIT-lightgrey?style=flat-square)](LICENSE)
[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/Sarashinaa/badge.svg)](https://hub.xerj.org/contributors/Sarashinaa)

<p align="center">
  <a href="#overview">Overview</a> |
  <a href="#features">Features</a> |
  <a href="#performance">Performance</a> |
  <a href="#getting-started">Getting Started</a> |
  <a href="#architecture">Architecture</a> |
  <a href="#building-from-source">Build</a>
</p>

![NotDynamicIsland Preview](assets/social-preview.png)

</div>

---

## Overview

NotDynamicIsland puts a context-aware Dynamic Island, an optional bottom Dock, and a detached System Tray capsule on Windows 10 and 11. It compiles to a single portable executable (`~1.3 MB`, CI-enforced under `1.5 MB`) with no Electron, no WebView2, and no external runtime dependencies.

Rendering combines native `Windows.UI.Composition` (DirectComposition) GPU backdrop blur with a custom SDF UI rasterizer and damped spring physics. When idle, the message loop sleeps in `MsgWaitForMultipleObjectsEx` / `WaitMessage` for `0.0%` CPU and zero frame uploads.

## Features

### Liquid Glass, Multi-Monitor, and High Refresh Rate
- **DirectComposition GPU Backdrop Blur**: Hardware-accelerated `HostBackdropBlur` + `D2D1GaussianBlur` fed by a reusable dirty-rect staging texture (`SetMaximumFrameLatency(1)`), with automatic GDI optical-blur fallback on systems where host backdrop is unavailable or restricted by Energy Saver.
- **Materials and Shapes**: Switch between **Top Notch** and **Floating Pill**, and between **Dark Obsidian** and **Frosted Light**.
- **Background-Adaptive Contrast**: Samples ITU-R BT.601 luminance (`> 135.0` vs `<= 135.0`) independently for the notch, dock, tray, and floating sub-pills so text and icons remain legible on any wallpaper or window.
- **Display-Matched Frame Pacing**: Reads the refresh rate of the monitor hosting the island (`MonitorFromWindow`) and paces active springs with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`. Resting live audio waves cap at `30Hz`, System Tray caps at `60Hz`, and Dock hover magnification runs at native monitor refresh rate on GPU backdrop (capped at `60Hz` on GDI fallback).
- **Per-Monitor V2 DPI Scaling**: Supports mixed-DPI 1080p, 1440p, and 4K displays, with Follow Cursor and per-monitor targeting.
- **Lazy Glyph Fallback**: Keeps only Segoe UI resident and rasterizes CJK, Hangul, and symbol glyphs on demand via Win32 `GetGlyphOutlineW`.

### Media Controls and Synced Lyrics
- **GSMTC Integration**: Tracks Spotify, Apple Music, YouTube Music, Tidal, Foobar2000, and browser media sessions.
- **Resting Notch Lyrics**: Shows synchronized lyrics directly in the closed pill with width hysteresis to reduce horizontal jitter.
- **Full Lyrics Card and Romanization**: Smooth edge-faded scroll, clickable lyric lines for seeking, draggable progress scrubber, +/-5s seek buttons, and `RO` romanization for Japanese and Korean tracks.

### Modular Dock and System Tray Island
- **Liquid Glass Dock**: Optional bottom dock with cosine-bell hover magnification, drag-to-reorder pins, running indicator dots, launch bounce, and 256px area-averaged icon supersampling.
- **Multi-Window Hover Switcher**: Non-activating (`MA_NOACTIVATE`) card for apps with multiple open windows or browser profiles, supporting direct focus switching and window closing.
- **System Tray Island**: Detached bottom-right capsule with hidden-icon overflow (`^`) and Touch Keyboard fallback, network/volume/battery indicators, dynamic Windows 11-style battery colors, clock/date, and notification badge.

### Productivity Deck and System HUDs
- **Animated Drop Shelf**: Drag up to 5 files, images, or text snippets onto the notch and drag them back out into Explorer, browsers, or chat apps via native OLE `DoDragDrop`.
- **Weather**: Tiered location lookup (manual pinned city with non-destructive geocoding, Windows native geolocation, and HTTPS IP fallback) with current conditions, high/low, humidity, and wind speed.
- **To-Do, Calendar, and Timer**: Unified `TextInput` widget with standard Windows shortcuts, HTTPS-only Google Calendar iCal sync (`%APPDATA%\NotDynamicIsland\calendar_sync.txt`), Pomodoro presets, and stopwatch.
- **Quick Tools and AI Assistant**: Screen snip (`Win+Shift+S` with markup toast click), screen eyedropper, microphone mute toggle, and optional Groq-powered assistant (`%USERPROFILE%\.groq\api_key` or `%APPDATA%\NotDynamicIsland\groq_key.txt`).
- **Event-Driven OSDs**: WASAPI volume HUD, per-app media volume control, battery/charging ring, brightness HUD, and microphone/camera privacy dots rendered as floating sub-pills.
- **Built-in Updater**: In-island Liquid Glass update card with SHA-256 verification and atomic binary swap with rollback.

## Performance

| Metric | NotDynamicIsland | Typical Electron Widget | Native WinUI 3 App |
| :--- | :---: | :---: | :---: |
| **Idle Working Set RAM** | **~12-20 MB** *(GPU)* / **< 10 MB** *(GDI fallback)* | ~150-350 MB | ~60-120 MB |
| **Idle CPU Usage** | **0.0%** *(event-driven Win32 loop)* | 0.8%-3.5% | 0.2%-1.0% |
| **Release Binary Size** | **~1.3 MB** *(CI limit: `< 1.5 MB`)* | ~120 MB+ | ~45 MB+ |
| **Backdrop Engine** | **DirectComposition GPU** *(+ GDI fallback)* | Chromium compositor | WinUI Visuals |
| **External Runtimes** | **None** *(pure Win32 + OS APIs)* | Node.js + Chromium | .NET + Windows App SDK |

## Controls

| Action | Interaction |
| :--- | :--- |
| **Expand / Collapse Island** | Hover over the notch (dragging files over it opens Shelf automatically) |
| **Switch Glass Theme** | Click the sun/moon switch in the expanded panel |
| **Navigate Pages** | Click top navbar tabs, `<` / `>` buttons, or scroll horizontally |
| **Open Synced Lyrics** | Click the lyrics icon on the music card (or `RO` for romanization) |
| **Use Drop Shelf** | Drag files/text/images onto the notch; drag cards out to any app |
| **Multi-Window Switcher** | Hover over a running Dock icon with multiple windows |
| **Settings & Dock Toggle** | Right-click the Notch, Dock, or Tray for display, DPI, theme, startup, update, and exit options |

## Getting Started

1. Download **`NotDynamicIsland-windows-x64.zip`** (or standalone `not_dynamic_island.exe`) from [Latest Releases](https://github.com/Sarashinaa/NotDynamicIsland/releases/latest).
2. Extract and run `not_dynamic_island.exe`. The notch anchors to the top of your active monitor.
3. Optional: enable **Start with Windows** (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) directly from the right-click context menu.

### Configuration and Privacy

All user files are stored outside the repository under `%APPDATA%\NotDynamicIsland\` (or `%LOCALAPPDATA%\NotDynamicIsland\` for temporary shelf captures and caches):
- `tasks.json`, `calendar_sync.txt` (HTTPS only), `weather_location.txt`, `island_shape.txt`, `glass_theme.txt`, `resting_lyrics.txt`, and `dock_config.json`
- Optional Groq API key: `%USERPROFILE%\.groq\api_key` or `%APPDATA%\NotDynamicIsland\groq_key.txt`

Clipboard previews respect Windows clipboard privacy markers (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, and `CanIncludeInClipboardHistory == 0`).

## Architecture

```text
src/
  main.rs              Thin entrypoint delegating to app::run()
  app/                 UI-thread RefCell<Option<App>> state, message loop, window procs,
                       frame pacing, WinEvent hooks, menus, clipboard, and shelf bridge
  platform/            Shared Win32 helpers: centralized WM_APP IDs, paths, ComGuard,
                       WinHTTP client, RFC 3986 URL encoding, and bounded JSON scanner
  physics/             Damped second-order Spring and SpringRect solvers
  render/              SDF primitives, icons, pixel buffer, backdrop blur/luminance probe,
                       and fontdue + lazy GDI text renderer
  window/              Win32 layered window wrapper and DirectComposition GPU compositor
  ui/                  State machine, TextInput engine, glass surface helpers, Dock/Tray UI,
                       glass context menu, hover switcher, and modular layout/ cards
  system/              OS integrations: GSMTC, WASAPI, power, brightness, notifications,
                       privacy, network, weather, calendar, todo, shelf OLE, updater, and dock/
```

## Building from Source

### Prerequisites
- Windows 10 or 11 (`x86_64`)
- [Rust stable toolchain](https://rustup.rs/) (Rust 2024 Edition, MSRV `1.85`)

```powershell
git clone https://github.com/Sarashinaa/NotDynamicIsland.git
cd NotDynamicIsland

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

The standalone release binary is output at `target\release\not_dynamic_island.exe`. See [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

## License

Licensed under the [MIT License](LICENSE).
