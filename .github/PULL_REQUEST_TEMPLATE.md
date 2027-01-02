<!--
PR Title Convention (enforced by CI):
  type(scope): concise imperative summary
  Allowed types: feat | fix | perf | refactor | docs | style | test | build | ci | chore | revert
  Examples:
    feat(shelf): add animated drop landing zone on drag-over
    fix(dock): suppress secondary taskbar on tray overflow toggle
    perf(ram): replace eager CJK fonts with lazy GDI glyph fallback
-->

## Summary

<!-- Explain what this PR accomplishes and why in 2-4 concise bullet points. -->

## Root Cause / Motivation

<!-- Describe the bug, bottleneck, or product need addressed by this PR. -->

## Changes

<!-- List key modules modified and behavioral changes for reviewers. -->
-

## Performance & Resource Impact

- **Binary Size Impact (`< 1,572,864 bytes` / 1.5 MB):** <!-- e.g. 1,329,152 -> 1,310,000 bytes -->
- **Idle CPU / DWM Impact (`0.0%` target):** <!-- Confirm no new polling loops or idle surface uploads -->
- **RAM / Working Set Impact:** <!-- Note any new buffers, caches, or font/bitmap allocations -->

## Verification

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --all-targets -- -D warnings` passes with zero warnings
- [ ] `cargo test` passes with zero failures
- [ ] `cargo build --release` succeeds and stays strictly under `1,572,864` bytes
- [ ] Tested on target monitor setup (DPI / multi-monitor / GPU backdrop / GDI fallback as applicable)
- [ ] Confirmed zero personal paths, API keys, `.log`, or `.bmp` artifacts in `git status`

## Engineering Checklist

- [ ] **UI-Thread Re-entrancy Discipline:** No `SetForegroundWindow`, `ShowWindow`, `SetWindowPos`, `ShellExecuteW`, `DoDragDrop`, or blocking network/disk I/O while holding a `RefCell` borrow on `APP`, `GLASS_MENU`, or `SWITCHER`
- [ ] **Portability & Security:** No hardcoded drive letters, personal URLs/keys, or unsafe command-line string interpolation (`cmd /C`)
- [ ] **Resource Discipline:** Allocations bounded, GPU/working-set trimming intact, dirty-rect updates preserved
- [ ] **UI Contrast & Ergonomics:** Background-adaptive luminance contrast (`> 135.0` vs `<= 135.0`) and monitor-aware DPI scaling preserved
