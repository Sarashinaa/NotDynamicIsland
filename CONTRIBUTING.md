# Contributing to NotDynamicIsland

Thank you for your interest in contributing. NotDynamicIsland is written in pure Rust with Win32 and `Windows.UI.Composition`, with strict budgets for binary size, idle CPU, and memory usage.

## Engineering Guardrails

Before opening a Pull Request, make sure your changes respect these constraints:

1. **Binary Size Budget (`< 1.5 MB`)**: Release builds (`cargo build --release`) must produce a single `not_dynamic_island.exe` strictly under `1,572,864` bytes. Avoid heavyweight dependencies or unnecessary `windows` crate features.
2. **Idle Resource Discipline**: Keep settled idle usage at `0.0%` CPU with zero UI surface uploads. Bound caches, avoid eager loading of large assets, and preserve dirty-rect updates.
3. **UI-Thread Borrow & Re-entrancy Discipline**: `App`, `GLASS_MENU`, and `SWITCHER` live in UI-thread `RefCell` cells accessed via `try_borrow_mut()`. Never invoke cross-process activation (`SetForegroundWindow`), `ShowWindow`, `SetWindowPos`, `DoDragDrop`, shell launches, or blocking network/disk I/O while holding a mutable UI borrow.
4. **Portability & Privacy**: Never commit API keys, personal calendar URLs, absolute machine paths (`C:\Users\...`, `D:\...`), log files (`*.log`), or test bitmap outputs (`*.bmp`). Resolve OS paths via `%SystemRoot%`, `%APPDATA%`, and `%LOCALAPPDATA%`.
5. **Copy & Language Consistency**: Keep docs, comments, UI text, and test fixtures in concise English and avoid literal em dashes.

## Pull Request Workflow

1. Fork this repository and create a topic branch from `main` (for example `fix/tray-monitor-focus` or `perf/icon-cache`).
2. Follow Conventional Commits for PR titles (`type(scope): summary`, e.g. `fix(shelf): ...`, `feat(dock): ...`, `perf(ram): ...`).
3. Run local verification before pushing:
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   cargo build --release
   (Get-Item target\release\not_dynamic_island.exe).Length
   ```
4. Open a Pull Request filling out `.github/PULL_REQUEST_TEMPLATE.md` (`## Summary` and `## Verification` are required by CI).
5. Ensure CI (`Build & Test (Windows)` and `PR Title & Template Check`) and maintainer (`@Sarashinaa`) review pass before merging.
