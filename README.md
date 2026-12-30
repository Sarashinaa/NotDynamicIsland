<div align="center">

# NotDynamicIsland 🏝️

**A featherweight, native Dynamic Island, Dock & System Tray companion for Windows 10 & 11, crafted in pure Rust.**

[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/Sarashinaa/badge.svg)](https://hub.xerj.org/contributors/Sarashinaa)

[![Release](https://img.shields.io/github/v/release/Sarashinaa/NotDynamicIsland?color=0A84FF&label=Release&style=flat-square)](https://github.com/Sarashinaa/NotDynamicIsland/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows_10_%7C_11-0078D4?style=flat-square&logo=windows)](https://microsoft.com/windows)
[![Memory](https://img.shields.io/badge/RAM_Usage-%3C_10_MB_Idle-brightgreen?style=flat-square)]()
[![Binary Size](https://img.shields.io/badge/Binary_Size-%3C_1.5_MB-blueviolet?style=flat-square)]()
[![Lifetime Views](https://img.shields.io/endpoint?url=https%3A%2F%2Fsarashinaa.github.io%2Frepo-analytics%2Fbadges%2FNotDynamicIsland-views.json&style=flat-square)](https://sarashinaa.github.io/repo-analytics/?repo=NotDynamicIsland)
[![License](https://img.shields.io/badge/License-MIT-lightgrey?style=flat-square)](LICENSE)

<br />

<p align="center">
  <a href="#-overview">Overview</a> •
  <a href="#-key-features">Key Features</a> •
  <a href="#-performance--resource-profile">Performance</a> •
  <a href="#-getting-started">Getting Started</a> •
  <a href="#-shortcuts--controls">Controls</a> •
  <a href="#-building-from-source">Build</a>
</p>

<br />

<a href="https://sarashinaa.github.io/repo-analytics/?repo=NotDynamicIsland" title="Open interactive lifetime traffic & release downloads dashboard">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://sarashinaa.github.io/repo-analytics/cards/NotDynamicIsland-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="https://sarashinaa.github.io/repo-analytics/cards/NotDynamicIsland-light.svg" />
    <img alt="NotDynamicIsland Lifetime Traffic & Growth" src="https://sarashinaa.github.io/repo-analytics/cards/NotDynamicIsland-dark.svg" width="820" />
  </picture>
</a>

---

</div>

<br />

## ✦ Overview

**NotDynamicIsland** brings a cohesive, context-aware Dynamic Island, modular Liquid Glass Dock, and detached System Tray Island to Windows 10 & 11 with uncompromising engineering discipline. Built in pure Rust with **zero web runtimes** (no Electron, no WebView2, no Chromium), it pairs native **`Windows.UI.Composition` (DirectComposition)** GPU backdrop blur with a bespoke Signed Distance Field (SDF) UI rasterizer and damped spring physics.

The result is a responsive desktop environment companion running natively at **60–240Hz+** during motion while dropping to **0.0% idle CPU**, keeping working-set RAM **under 10 MB** at rest, and compiling into a single **~1.1 MB** standalone executable.

<br />

---

## ✦ Key Features

### 💎 GPU Liquid Glass, Multi-Monitor & High-Refresh Kinetics
- **Native DirectComposition GPU Blur**: Hardware-accelerated `HostBackdropBlur` + `D2D1GaussianBlur` via `Windows.UI.Composition`, fed by a fixed reusable `D3D11_USAGE_STAGING` dirty-rect texture (`SetMaximumFrameLatency(1)`) for zero staging pool growth—plus an automatic GDI optical-blur fallback on legacy systems.
- **Dual Optical Materials & Shape Modes**: Toggle between **Top Notch** and **Floating Pill**, and switch smoothly between **Dark Obsidian** and **Crystal-Clear Light** Liquid Glass.
- **Background-Adaptive Contrast**: Samples real-time ITU-R BT.601 background luminance (`> 135.0` vs `<= 135.0`) independently across the notch, dock, tray, and floating sub-pills so typography and icons stay legible on any window or wallpaper.
- **60–240Hz+ Frame Pacing & Zero Idle Tax**: Dynamically adapts to the active monitor refresh rate (`MonitorFromWindow`) using high-resolution waitable timers (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) during animation, and halts ticks cleanly at rest for **0.0% idle CPU**.
- **Per-Monitor V2 DPI Scaling**: Crisp native scaling across mixed-DPI, 1080p, 2K, and 4K multi-monitor setups (`Auto` / manual scale preferences & Follow-Cursor targeting).
- **On-Demand GDI Glyph Fallback**: Keeps only Segoe UI resident (`~1.8 MB`) and rasterizes Japanese, Korean, Chinese, and symbol glyphs lazily via Win32 `GetGlyphOutlineW` without bloating process memory.

<br />

### 🎵 Media Controller & Live Synced Lyrics
- **Universal Session Tracking**: Integrates with Windows Global System Media Transport Controls (GSMTC) for Spotify, Apple Music, YouTube Music, Tidal, Foobar2000, and browsers.
- **Live Resting Notch Lyrics**: Displays synchronized lyrics directly inside the closed pill while music plays, with width hysteresis to prevent distracting pill jitter plus YouTube/Spotify title cleaning for accurate LRCLIB matches.
- **Edge-Faded Full Lyrics Card & Romanization (`RO`)**: Smooth scroll animation, clickable timeline/lyrics seek, and transliteration support for Japanese and Korean tracks.
- **Interactive Scrubbing**: Precision progress bar with draggable thumb knob and ±5 second seek buttons (`↺ 5` / `↻ 5`).

<br />

### 🪟 Modular Liquid Glass Dock & System Tray Island
- **Liquid Glass Dock**: Toggleable bottom Dock with cosine-bell hover magnification, drag-to-reorder pinned apps, running indicator dots, launch bounce, and **256px area-averaged icon supersampling** (`64px` mipmaps) for razor-sharp diagonal edges.
- **Multi-Window Hover Switcher**: Non-activating (`MA_NOACTIVATE`) Liquid Glass card listing open windows/profiles on multi-window apps with active/minimized status dots, direct focus switching, and window close buttons.
- **Detached System Tray Island**: Compact bottom-right capsule housing Hidden Icons overflow (`^`) with multi-monitor secondary taskbar suppression, Network/Volume/Battery indicators, Clock/Date, Notification badge, and Fluent-styled Liquid Glass context menus.

<br />

### 🗂️ Productivity Deck & Hardware OSDs
- **Animated Drop Shelf**: Drag up to 5 files, images, or text snippets onto the notch to auto-open an animated drop landing zone; drag items seamlessly back out into browsers, chat apps, or Explorer via native OLE `DoDragDrop` without stutter.
- **Live Weather**: Hybrid geolocation pipeline (pinned city, Windows Geolocation, and HTTPS multi-provider fallback) with temperature, condition, high/low, humidity, and wind speed.
- **To-Do List, Calendar & Pomodoro Timer**: Native text input engine with Word/Notepad shortcuts, private HTTPS Google Calendar iCal sync (`%APPDATA%\NotDynamicIsland\calendar_sync.txt`), and Pomodoro / Stopwatch presets.
- **Quick Tools & Groq AI Assistant**: Screen Snip (`Win+Shift+S` with markup toast click), Screen Eyedropper, Mic Mute toggle, and Groq-powered AI assistant with natural-language app/music launching.
- **Native Hardware OSDs**: Event-driven WASAPI volume HUD, Battery ring, Display Brightness HUD, and Microphone/Camera privacy dot indicators rendered as non-intrusive floating sub-pills.

<br />

---

## ✦ Performance & Resource Profile

Engineered for users who want flagship glassmorphism without sacrificing system memory or battery life.

| Metric | NotDynamicIsland (Pure Rust) | Typical Electron Widget | Native WinUI 3 App |
| :--- | :---: | :---: | :---: |
| **Idle / Closed Playback RAM** | **~5 – 10 MB** *(active expanded ~10 – 16 MB)* | ~150 – 350 MB | ~60 – 120 MB |
| **Idle CPU Usage** | **0.0%** *(Event-driven `MsgWaitForMultipleObjectsEx`)* | 0.8% – 3.5% | 0.2% – 1.0% |
| **Release Binary Footprint** | **~1.1 MB** *(< 1.5 MB CI-enforced standalone .exe)* | ~120 MB+ | ~45 MB+ |
| **Backdrop Engine** | **Native DirectComposition GPU** *(+ GDI fallback)* | Chromium compositor | WinUI Visuals |
| **Cold Launch Time** | **< 50 ms** | 1,800 – 3,500 ms | 600 – 1,200 ms |
| **External Runtimes** | **None** *(Pure Win32 + OS APIs)* | Node.js + Chromium | .NET + Windows App SDK |

<br />

---

## ✦ Shortcuts & Controls

| Action | Interaction |
| :--- | :--- |
| **Expand / Collapse Island** | Hover over the notch (auto-expands Shelf when dragging files over it) |
| **Toggle Light / Dark Glass** | Click the kinetic Sun / Moon switch on the expanded panel |
| **Cycle Functional Pages** | Click top navbar tabs, `<` / `>` buttons, or scroll horizontally |
| **Open Full Synced Lyrics** | Click the lyrics icon `💬` on the music card (or `RO` for Romanization) |
| **Stage or Extract Shelf Items** | Drag files/text/images over the notch to drop; drag cards out into any target app |
| **Multi-Window Switcher** | Hover over any multi-window Dock app icon to switch or close individual windows |
| **Context Menu & Dock Toggle** | Right-click the Notch, Dock, or Tray Island for settings, Display targeting, DPI scaling & Exit |

<br />

---

## ✦ Getting Started

### Ready-to-Run (No Installation Required)

1. Head to the [Latest Releases](https://github.com/Sarashinaa/NotDynamicIsland/releases/latest) page.
2. Download **`NotDynamicIsland-windows-x64.zip`** (or standalone `not_dynamic_island.exe`).
3. Extract and double-click `not_dynamic_island.exe`. The notch anchors to the top of your active monitor (switch between Follow Cursor, specific displays, or enable/disable the Dock anytime via right-click menu).

> [!TIP]
> **Start on Windows Boot**: Press `Win + R`, type `shell:startup`, and place a shortcut to `not_dynamic_island.exe` inside.

### User Configuration & Privacy

Personal runtime settings (saved pins, to-do tasks, pinned city, private `calendar_sync.txt`, and optional Groq API key) are stored outside the repository under `%APPDATA%\NotDynamicIsland\` (or `%USERPROFILE%\.groq\api_key`). Google Calendar iCal sync strictly enforces HTTPS links.

<br />

---

## ✦ Building from Source

### Prerequisites
- Windows 10 or 11 (`x86_64`)
- [Rust Toolchain](https://rustup.rs/) (Stable channel, Rust 2024 Edition)

```powershell
# 1. Clone the repository
git clone https://github.com/Sarashinaa/NotDynamicIsland.git
cd NotDynamicIsland

# 2. Run the unit test suite (170 tests covering layouts, parsers, downscalers, DPI, and GPU interop)
cargo test

# 3. Build optimized LTO release binary (< 1.5 MB)
cargo build --release
```

The compiled standalone executable will be generated at `target\release\not_dynamic_island.exe`. See [CONTRIBUTING.md](CONTRIBUTING.md) if you plan to submit Pull Requests.

<br />

---

## ✦ Architecture & License

- **Language**: 100% Pure Rust (`windows-rs`) with zero heavyweight GUI dependencies.
- **Compositor**: Native `Windows.UI.Composition` (`HostBackdropBlur` + `D2D1GaussianBlur`) + D3D11 SwapChain dirty-rect staging upload, backed by a CPU SDF UI rasterizer and automatic GDI fallback.
- **Physics**: Second-order mass-spring-damper animation loop paced at display refresh rates (`60Hz–240Hz+`).

This project is licensed under the [MIT License](LICENSE).
