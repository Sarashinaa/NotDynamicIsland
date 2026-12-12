# Contributing to NotDynamicIsland

Thank you for your interest in contributing! NotDynamicIsland is built in pure native Rust + Win32 + `Windows.UI.Composition` with strict performance, size, and visual craft budgets.

## Engineering Guardrails

Before opening a Pull Request, make sure your changes respect all core constraints:

1. **Binary Size Budget (`< 1.5 MB`)**: Release builds (`cargo build --release`) must produce a single `not_dynamic_island.exe` strictly under `1,572,864` bytes. Avoid heavyweight dependencies or unnecessary `windows` crate features.
2. **Idle Resource Discipline**: Aim for `0.0%` CPU and zero UI surface uploads when settled idle, minimal RAM footprint (bound caches, avoid loading large assets eagerly, use dirty-rect clearing), and native GPU backdrop blur.
3. **Win32 Lock & Deadlock Safety**: Never invoke cross-process activation (`SetForegroundWindow`), `DoDragDrop`, shell launches, or blocking network/disk I/O while holding `APP.lock()`.
4. **Portability & Privacy**: Never commit API keys, personal calendar URLs, absolute machine paths (`C:\Users\...`, `D:\...`), log files (`*.log`), or test bitmap outputs (`*.bmp`). Resolve OS paths via environment APIs (`%SystemRoot%`, `%APPDATA%`, `%LOCALAPPDATA%`).

## Pull Request Workflow

1. Fork this repository and create a topic branch from `main` (e.g. `fix/tray-monitor-focus` or `perf/icon-cache`).
2. Follow Conventional Commits for PR titles (`type(scope): summary`, e.g. `fix(shelf): ...`, `feat(dock): ...`, `perf(ram): ...`).
3. Run local verification before pushing:
   ```powershell
   cargo test
   cargo build --release
   (Get-Item target\release\not_dynamic_island.exe).Length
   ```
4. Open a Pull Request filling out `.github/PULL_REQUEST_TEMPLATE.md` (`## Summary` and `## Verification` are required by CI).
5. Ensure both automated CI (`Build & Test (Windows)` and `PR Title & Template Check`), AI PR review feedback, and maintainer (`@Sarashinaa`) approval pass before merging.
