//! Native Zero-Dependency Self-Updater (GitHub Releases -> WinHTTP -> Atomic Replace -> Auto-Restart)
//!
//! Designed for non-technical Windows users:
//! - Check, download, verify (HTTPS allowlist + byte size + SHA-256 + PE header check),
//!   atomically swap, and restart directly from the Dynamic Island right-click menu.
//! - Zero external dependencies, zero cmd.exe/PowerShell scripts, 0.0% idle CPU overhead.

use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    PeekMessageW, PostMessageW, MSG, PM_NOREMOVE, SW_HIDE, SW_SHOWNORMAL,
};

pub const WM_APP_UPDATE_STATUS: u32 = 0x8030;
pub const WM_APP_UPDATE_APPLY_QUIT: u32 = 0x8031;
pub const CURRENT_VERSION: &str = match option_env!("NDI_TEST_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

const GITHUB_API_LATEST_URL: &str =
    "https://api.github.com/repos/Sarashinaa/NotDynamicIsland/releases/latest";
const GITHUB_WEB_LATEST_URL: &str =
    "https://github.com/Sarashinaa/NotDynamicIsland/releases/latest";
const GITHUB_TAG_PREFIX: &str =
    "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/";
const GITHUB_DOWNLOAD_PATH_PREFIX: &str = "/Sarashinaa/NotDynamicIsland/releases/download/";
const ASSET_EXE_NAME: &str = "not_dynamic_island.exe";

const MAX_METADATA_BYTES: usize = 512 * 1024;
const MIN_EXE_BYTES: usize = 64 * 1024;
const MAX_EXE_BYTES: usize = 16 * 1024 * 1024;
const MAX_REDIRECT_HOPS: usize = 5;
const STARTUP_CHECK_INTERVAL_SECS: u64 = 12 * 3600;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub html_url: String,
    pub download_url: String,
    pub expected_size: Option<u64>,
    pub expected_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    Available(ReleaseInfo),
    Downloading {
        tag: String,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        percent: u8,
    },
    Verifying { tag: String },
    Installing { tag: String },
    UpToDate,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateCardState {
    Available {
        tag: String,
        title: String,
        size_bytes: Option<u64>,
    },
    Downloading {
        tag: String,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        percent: u8,
    },
    Verifying {
        tag: String,
    },
    Installing {
        tag: String,
    },
    Failed {
        tag: String,
        error: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateBannerEvent {
    pub title: String,
    pub message: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateUiEvent {
    Banner(UpdateBannerEvent),
    Card(UpdateCardState),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApplyUpdateArgs {
    pub parent_pid: u32,
    pub staged_exe: PathBuf,
    pub target_exe: PathBuf,
    pub de_elevate: bool,
}

struct UpdateManagerInner {
    hwnd_raw: isize,
    state: Mutex<UpdateState>,
    available_release: Mutex<Option<ReleaseInfo>>,
    pending_event: Mutex<Option<UpdateUiEvent>>,
    busy: AtomicBool,
}

#[derive(Clone)]
pub struct UpdateManager {
    inner: Arc<UpdateManagerInner>,
}

impl UpdateManager {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            inner: Arc::new(UpdateManagerInner {
                hwnd_raw: hwnd.0 as isize,
                state: Mutex::new(UpdateState::Idle),
                available_release: Mutex::new(None),
                pending_event: Mutex::new(None),
                busy: AtomicBool::new(false),
            }),
        }
    }

    pub fn menu_label(&self) -> String {
        let guard = self.inner.state.lock();
        match guard.as_deref() {
            Ok(UpdateState::Checking) => "Checking for Updates...".to_string(),
            Ok(UpdateState::Available(rel)) => {
                format!("Update to {} & Restart", display_tag(&rel.tag_name))
            }
            Ok(UpdateState::Downloading { tag, percent, .. }) => {
                if *percent > 0 {
                    format!("Downloading {} ({}%)...", display_tag(tag), percent)
                } else {
                    format!("Downloading {}...", display_tag(tag))
                }
            }
            Ok(UpdateState::Verifying { tag }) => {
                format!("Verifying {}...", display_tag(tag))
            }
            Ok(UpdateState::Installing { tag }) => {
                format!("Installing {}...", display_tag(tag))
            }
            _ => format!("Check for Updates (v{})", CURRENT_VERSION),
        }
    }

    pub fn take_pending_event(&self) -> Option<UpdateUiEvent> {
        self.inner
            .pending_event
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    pub fn current_available_card(&self) -> Option<UpdateCardState> {
        let guard = self.inner.state.lock().ok()?;
        match &*guard {
            UpdateState::Available(rel) => Some(release_to_available_card(rel)),
            _ => None,
        }
    }

    /// Runs once on a self-terminating background thread after startup (0.0% idle CPU).
    pub fn check_on_startup_if_due(&self) {
        let mgr = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            cleanup_update_artifacts();

            if let Some(updated_tag) = consume_just_updated_marker() {
                mgr.post_banner(
                    "Update Complete",
                    &format!(
                        "NotDynamicIsland {} is now running!",
                        display_tag(&updated_tag)
                    ),
                    5500,
                );
            }

            if !is_startup_check_due() {
                return;
            }

            std::thread::sleep(Duration::from_secs(13));
            if mgr
                .inner
                .busy
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }

            if let Ok(rel) = fetch_latest_release() {
                record_last_check_now();
                if is_newer_version(CURRENT_VERSION, &rel.tag_name) {
                    let tag_disp = display_tag(&rel.tag_name);
                    if let Ok(mut cached) = mgr.inner.available_release.lock() {
                        *cached = Some(rel.clone());
                    }
                    if let Ok(mut st) = mgr.inner.state.lock() {
                        *st = UpdateState::Available(rel);
                    }
                    mgr.post_banner(
                        "Update Available",
                        &format!(
                            "{} is ready — click here or right-click Island.",
                            tag_disp
                        ),
                        6000,
                    );
                }
            }

            mgr.inner.busy.store(false, Ordering::Release);
        });
    }

    /// Triggered when the user clicks the Update item in the Island right-click menu.
    pub fn trigger_from_menu(&self) {
        let available_rel = self.inner.state.lock().ok().and_then(|st| match &*st {
            UpdateState::Available(rel) => Some(rel.clone()),
            _ => None,
        });

        if self
            .inner
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            if let Ok(st) = self.inner.state.lock() {
                match &*st {
                    UpdateState::Downloading {
                        tag,
                        downloaded_bytes,
                        total_bytes,
                        percent,
                    } => {
                        self.post_card(UpdateCardState::Downloading {
                            tag: display_tag(tag),
                            downloaded_bytes: *downloaded_bytes,
                            total_bytes: *total_bytes,
                            percent: *percent,
                        });
                    }
                    UpdateState::Verifying { tag } => {
                        self.post_card(UpdateCardState::Verifying {
                            tag: display_tag(tag),
                        });
                    }
                    UpdateState::Installing { tag } => {
                        self.post_card(UpdateCardState::Installing {
                            tag: display_tag(tag),
                        });
                    }
                    UpdateState::Checking => {
                        self.post_banner(
                            "Checking for Updates",
                            "Contacting GitHub Releases...",
                            2500,
                        );
                    }
                    _ => {}
                }
            }
            return;
        }

        let mgr = self.clone();
        if let Some(rel) = available_rel {
            std::thread::spawn(move || {
                mgr.download_and_apply_release(rel);
            });
            return;
        }

        if let Ok(mut st) = self.inner.state.lock() {
            *st = UpdateState::Checking;
        }
        self.post_banner(
            "Checking for Updates",
            "Contacting GitHub Releases...",
            3000,
        );

        std::thread::spawn(move || {
            match fetch_latest_release() {
                Ok(rel) => {
                    record_last_check_now();
                    if is_newer_version(CURRENT_VERSION, &rel.tag_name) {
                        if let Ok(mut cached) = mgr.inner.available_release.lock() {
                            *cached = Some(rel.clone());
                        }
                        if let Ok(mut st) = mgr.inner.state.lock() {
                            *st = UpdateState::Available(rel.clone());
                        }
                        mgr.inner.busy.store(false, Ordering::Release);
                        mgr.post_card(release_to_available_card(&rel));
                        return;
                    } else {
                        if let Ok(mut st) = mgr.inner.state.lock() {
                            *st = UpdateState::UpToDate;
                        }
                        mgr.post_banner(
                            "Up to Date",
                            &format!(
                                "You are running the latest version (v{}).",
                                CURRENT_VERSION
                            ),
                            4500,
                        );
                    }
                }
                Err(err) => {
                    if let Ok(mut st) = mgr.inner.state.lock() {
                        *st = UpdateState::Failed(err.clone());
                    }
                    mgr.post_banner("Update Check Failed", &err, 5000);
                }
            }
            mgr.inner.busy.store(false, Ordering::Release);
        });
    }

    /// Triggered when the user clicks "Update & Restart" or "Retry" on the Liquid Glass Update Card.
    pub fn confirm_install_from_card(&self) {
        if self
            .inner
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let cached_rel = self
            .inner
            .available_release
            .lock()
            .ok()
            .and_then(|g| g.clone());

        if let Some(rel) = cached_rel {
            let mgr = self.clone();
            std::thread::spawn(move || {
                mgr.download_and_apply_release(rel);
            });
        } else {
            self.inner.busy.store(false, Ordering::Release);
            self.trigger_from_menu();
        }
    }

    fn post_event(&self, event: UpdateUiEvent) {
        if let Ok(mut g) = self.inner.pending_event.lock() {
            *g = Some(event);
        }
        unsafe {
            let _ = PostMessageW(
                HWND(self.inner.hwnd_raw as *mut _),
                WM_APP_UPDATE_STATUS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    fn post_banner(&self, title: &str, message: &str, duration_ms: u64) {
        self.post_event(UpdateUiEvent::Banner(UpdateBannerEvent {
            title: title.to_string(),
            message: message.to_string(),
            duration_ms,
        }));
    }

    fn post_card(&self, card: UpdateCardState) {
        self.post_event(UpdateUiEvent::Card(card));
    }

    fn download_and_apply_release(&self, rel: ReleaseInfo) {
        let tag_disp = display_tag(&rel.tag_name);
        if let Ok(mut st) = self.inner.state.lock() {
            *st = UpdateState::Downloading {
                tag: rel.tag_name.clone(),
                downloaded_bytes: 0,
                total_bytes: rel.expected_size,
                percent: 0,
            };
        }
        self.post_card(UpdateCardState::Downloading {
            tag: tag_disp.clone(),
            downloaded_bytes: 0,
            total_bytes: rel.expected_size,
            percent: 0,
        });

        let mut last_pct: u8 = 0;
        let mut last_bytes: u64 = 0;
        let mut last_emit = Instant::now();
        let inner_prog = Arc::clone(&self.inner);
        let tag_prog = rel.tag_name.clone();
        let tag_disp_prog = tag_disp.clone();
        let expected_fallback = rel.expected_size;
        let hwnd_raw = self.inner.hwnd_raw;

        let mut progress_cb = |downloaded: u64, total: Option<u64>| {
            let total_eff = total.or(expected_fallback);
            let pct = total_eff
                .filter(|&t| t > 0)
                .map(|t| (downloaded.saturating_mul(100) / t).min(100) as u8)
                .unwrap_or(0);
            let should_emit = (pct >= last_pct.saturating_add(2))
                || (pct == 100 && last_pct < 100)
                || (downloaded != last_bytes && last_emit.elapsed() >= Duration::from_millis(75));
            if should_emit {
                last_pct = pct;
                last_bytes = downloaded;
                last_emit = Instant::now();
                if let Ok(mut st) = inner_prog.state.lock() {
                    *st = UpdateState::Downloading {
                        tag: tag_prog.clone(),
                        downloaded_bytes: downloaded,
                        total_bytes: total_eff,
                        percent: pct,
                    };
                }
                if let Ok(mut g) = inner_prog.pending_event.lock() {
                    *g = Some(UpdateUiEvent::Card(UpdateCardState::Downloading {
                        tag: tag_disp_prog.clone(),
                        downloaded_bytes: downloaded,
                        total_bytes: total_eff,
                        percent: pct,
                    }));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_UPDATE_STATUS,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        };

        let inner_ver = Arc::clone(&self.inner);
        let tag_ver = rel.tag_name.clone();
        let tag_disp_ver = tag_disp.clone();
        let mut verifying_cb = || {
            if let Ok(mut st) = inner_ver.state.lock() {
                *st = UpdateState::Verifying {
                    tag: tag_ver.clone(),
                };
            }
            if let Ok(mut g) = inner_ver.pending_event.lock() {
                *g = Some(UpdateUiEvent::Card(UpdateCardState::Verifying {
                    tag: tag_disp_ver.clone(),
                }));
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_UPDATE_STATUS,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        };

        let bytes = match download_verified_asset(
            &rel,
            Some(&mut progress_cb),
            Some(&mut verifying_cb),
        ) {
            Ok(b) => b,
            Err(err) => {
                if let Ok(mut st) = self.inner.state.lock() {
                    *st = UpdateState::Failed(err.clone());
                }
                self.post_card(UpdateCardState::Failed {
                    tag: tag_disp,
                    error: err,
                });
                self.inner.busy.store(false, Ordering::Release);
                return;
            }
        };

        if let Ok(mut st) = self.inner.state.lock() {
            *st = UpdateState::Installing {
                tag: rel.tag_name.clone(),
            };
        }
        self.post_card(UpdateCardState::Installing {
            tag: tag_disp.clone(),
        });

        match stage_and_spawn_updater(&bytes, &rel.tag_name) {
            Ok(()) => {
                unsafe {
                    let _ = PostMessageW(
                        HWND(self.inner.hwnd_raw as *mut _),
                        WM_APP_UPDATE_APPLY_QUIT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            Err(err) => {
                if let Ok(mut st) = self.inner.state.lock() {
                    *st = UpdateState::Failed(err.clone());
                }
                self.post_card(UpdateCardState::Failed {
                    tag: tag_disp,
                    error: err,
                });
                self.inner.busy.store(false, Ordering::Release);
            }
        }
    }
}

fn release_to_available_card(rel: &ReleaseInfo) -> UpdateCardState {
    UpdateCardState::Available {
        tag: display_tag(&rel.tag_name),
        title: format_release_summary(&rel.tag_name, &rel.name),
        size_bytes: rel.expected_size,
    }
}

pub fn format_release_summary(tag: &str, name: &str) -> String {
    const FALLBACK: &str = "Ready to download, verify SHA-256 & restart.";
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return FALLBACK.to_string();
    }

    let tag_disp = display_tag(tag);
    let tag_bare = tag.trim().trim_start_matches(['v', 'V']);
    let mut rest = trimmed;

    for prefix in [tag_disp.as_str(), tag.trim(), tag_bare] {
        if prefix.is_empty() {
            continue;
        }
        if rest.len() >= prefix.len()
            && rest.is_char_boundary(prefix.len())
            && rest[..prefix.len()].eq_ignore_ascii_case(prefix)
        {
            rest = &rest[prefix.len()..];
            break;
        }
    }

    let cleaned = rest
        .trim_start_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '—' | '–' | ':' | '|')
        })
        .trim();
    if cleaned.is_empty() {
        FALLBACK.to_string()
    } else {
        cleaned.to_string()
    }
}

pub fn format_bytes_human(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn display_tag(tag: &str) -> String {
    let t = tag.trim();
    if t.starts_with('v') || t.starts_with('V') {
        format!("v{}", &t[1..])
    } else {
        format!("v{}", t)
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn strip_extended_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{}", unc)
    } else if let Some(stripped) = raw.strip_prefix("\\\\?\\") {
        stripped.to_string()
    } else {
        raw.to_string()
    }
}

fn update_staging_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local)
                .join("NotDynamicIsland")
                .join("Update");
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata)
                .join("NotDynamicIsland")
                .join("Update");
        }
    }
    std::env::temp_dir().join("NotDynamicIsland_Update")
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_startup_check_due() -> bool {
    let path = update_staging_dir().join("last_check.txt");
    let Ok(raw) = fs::read_to_string(&path) else {
        return true;
    };
    let Ok(last) = raw.trim().parse::<u64>() else {
        return true;
    };
    let now = unix_now_secs();
    now.saturating_sub(last) >= STARTUP_CHECK_INTERVAL_SECS
}

fn record_last_check_now() {
    let dir = update_staging_dir();
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join("last_check.txt"), unix_now_secs().to_string());
    }
}

fn consume_just_updated_marker() -> Option<String> {
    let path = update_staging_dir().join("just_updated.txt");
    let raw = fs::read_to_string(&path).ok()?;
    let _ = fs::remove_file(&path);
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.len() > 64 {
        None
    } else {
        Some(cleaned.to_string())
    }
}

fn cleanup_update_artifacts() {
    let dir = update_staging_dir();
    for name in [
        "updater_helper.exe",
        "not_dynamic_island_staged.exe",
        "not_dynamic_island_staged.part",
    ] {
        let p = dir.join(name);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        let cur_dir = cur_exe.parent();
        if let (Some(parent), Some(fname)) = (cur_dir, cur_exe.file_name().and_then(|n| n.to_str())) {
            let bak = parent.join(format!("{}.bak", fname));
            if bak.exists() {
                let _ = fs::remove_file(bak);
            }
            let new_tmp = parent.join(format!("{}.new", fname));
            if new_tmp.exists() {
                let _ = fs::remove_file(new_tmp);
            }
        }
    }
}

/// Parses a SemVer string such as `"v3.0"`, `"3.0.0"`, or `"v3.1.0-beta.1"` into
/// `(major, minor, patch, is_prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if without_v.is_empty() {
        return None;
    }

    let without_build = match without_v.split_once('+') {
        Some((before, build)) => {
            if build.is_empty() {
                return None;
            }
            before
        }
        None => without_v,
    };

    let (core, is_prerelease) = match without_build.split_once('-') {
        Some((before, pre)) => {
            if pre.is_empty() {
                return None;
            }
            (before, true)
        }
        None => (without_build, false),
    };

    let mut parts = core.split('.');
    let major_s = parts.next()?;
    let minor_s = parts.next()?;
    let patch_s = parts.next();
    if parts.next().is_some() {
        return None;
    }

    let parse_num = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok()
    };

    let major = parse_num(major_s)?;
    let minor = parse_num(minor_s)?;
    let patch = match patch_s {
        Some(p) => parse_num(p)?,
        None => 0,
    };

    Some((major, minor, patch, is_prerelease))
}

/// Returns `true` when `candidate` is strictly newer than `current` (never promotes prereleases over stable).
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let Some((c_maj, c_min, c_pat, c_pre)) = parse_semver(current) else {
        return false;
    };
    let Some((n_maj, n_min, n_pat, n_pre)) = parse_semver(candidate) else {
        return false;
    };
    if n_pre && !c_pre {
        return false;
    }
    match (n_maj, n_min, n_pat).cmp(&(c_maj, c_min, c_pat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => c_pre && !n_pre,
    }
}

/// Extracts and validates the release tag from a GitHub `/releases/latest` redirect `Location` URL.
pub fn parse_latest_redirect_tag(location: &str) -> Option<String> {
    if location.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return None;
    }
    let tag = location.strip_prefix(GITHUB_TAG_PREFIX)?;
    if tag.is_empty()
        || tag.contains("..")
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    {
        return None;
    }
    Some(tag.to_string())
}

pub fn parse_https_host_path(url: &str) -> Option<(String, String)> {
    if url.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return None;
    }
    let host_lower = authority.to_ascii_lowercase();
    if !is_valid_hostname(&host_lower) {
        return None;
    }
    Some((host_lower, path.to_string()))
}

fn is_valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Enforces HTTPS and restricts asset downloads (including redirects) strictly to
/// `github.com/Sarashinaa/NotDynamicIsland/releases/download/...` or `*.githubusercontent.com`.
pub fn is_allowed_download_url(url: &str) -> bool {
    let Some((host_lower, path)) = parse_https_host_path(url) else {
        return false;
    };
    if host_lower == "github.com" {
        return path
            .get(..GITHUB_DOWNLOAD_PATH_PREFIX.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(GITHUB_DOWNLOAD_PATH_PREFIX));
    }
    host_lower != "githubusercontent.com" && host_lower.ends_with(".githubusercontent.com")
}

// ---------------------------------------------------------------------------
// Depth-1 Quote/Escape-Aware JSON Scanner (Zero External Dependencies)
// ---------------------------------------------------------------------------

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn parse_json_string_at(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some((out, i + 1));
        }
        if b == b'\\' {
            i += 1;
            let esc = *bytes.get(i)?;
            match esc {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\x08'),
                b'f' => out.push('\x0c'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let hex_slice = s.get(i + 1..i + 5)?;
                    let code = u16::from_str_radix(hex_slice, 16).ok()?;
                    i += 4;
                    if (0xD800..=0xDBFF).contains(&code) {
                        if bytes.get(i + 1) == Some(&b'\\') && bytes.get(i + 2) == Some(&b'u') {
                            if let Some(low_slice) = s.get(i + 3..i + 7) {
                                if let Ok(low) = u16::from_str_radix(low_slice, 16) {
                                    if (0xDC00..=0xDFFF).contains(&low) {
                                        let combined = 0x10000
                                            + (((code as u32 - 0xD800) << 10)
                                                | (low as u32 - 0xDC00));
                                        if let Some(ch) = char::from_u32(combined) {
                                            out.push(ch);
                                            i += 6;
                                            i += 1;
                                            continue;
                                        }
                                    }
                                }
                            }
                        }
                        out.push('\u{FFFD}');
                    } else if let Some(ch) = char::from_u32(code as u32) {
                        out.push(ch);
                    } else {
                        out.push('\u{FFFD}');
                    }
                }
                _ => out.push(esc as char),
            }
            i += 1;
        } else {
            let ch = s[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn skip_json_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => {
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

fn skip_json_value(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let i = skip_ws(bytes, start);
    let first = *bytes.get(i)?;
    match first {
        b'"' => skip_json_string_end(bytes, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut idx = i;
            while idx < bytes.len() {
                match bytes[idx] {
                    b'"' => {
                        idx = skip_json_string_end(bytes, idx)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(idx + 1);
                        }
                    }
                    _ => {}
                }
                idx += 1;
            }
            None
        }
        _ => {
            let mut idx = i;
            while idx < bytes.len()
                && !matches!(bytes[idx], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
            {
                idx += 1;
            }
            if idx == i {
                None
            } else {
                Some(idx)
            }
        }
    }
}

fn iter_object_entries<'a>(
    obj_src: &'a str,
    mut on_entry: impl FnMut(&str, &'a str) -> bool,
) -> bool {
    let trimmed = obj_src.trim();
    let bytes = trimmed.as_bytes();
    if bytes.first() != Some(&b'{') || bytes.last() != Some(&b'}') {
        return false;
    }
    let mut i = skip_ws(bytes, 1);
    if i >= bytes.len() {
        return false;
    }
    if bytes[i] == b'}' {
        return true;
    }
    while i < bytes.len() {
        i = skip_ws(bytes, i);
        if bytes.get(i) == Some(&b'}') {
            return true;
        }
        let Some((key, after_key)) = parse_json_string_at(trimmed, i) else {
            return false;
        };
        let colon = skip_ws(bytes, after_key);
        if bytes.get(colon) != Some(&b':') {
            return false;
        }
        let val_start = skip_ws(bytes, colon + 1);
        let Some(val_end) = skip_json_value(trimmed, val_start) else {
            return false;
        };
        if !on_entry(&key, &trimmed[val_start..val_end]) {
            return true;
        }
        let after_val = skip_ws(bytes, val_end);
        match bytes.get(after_val) {
            Some(&b',') => i = after_val + 1,
            Some(&b'}') => return true,
            _ => return false,
        }
    }
    false
}

fn iter_array_elements<'a>(arr_src: &'a str) -> Option<Vec<&'a str>> {
    let trimmed = arr_src.trim();
    let bytes = trimmed.as_bytes();
    if bytes.first() != Some(&b'[') || bytes.last() != Some(&b']') {
        return None;
    }
    let mut elements = Vec::new();
    let mut i = skip_ws(bytes, 1);
    if bytes.get(i) == Some(&b']') {
        return Some(elements);
    }
    while i < bytes.len() {
        let val_start = skip_ws(bytes, i);
        if bytes.get(val_start) == Some(&b']') {
            break;
        }
        let val_end = skip_json_value(trimmed, val_start)?;
        elements.push(&trimmed[val_start..val_end]);
        let after_val = skip_ws(bytes, val_end);
        match bytes.get(after_val) {
            Some(&b',') => i = after_val + 1,
            Some(&b']') => return Some(elements),
            _ => return None,
        }
    }
    Some(elements)
}

fn parse_json_string_value(val_src: &str) -> Option<String> {
    let trimmed = val_src.trim();
    let (s, end) = parse_json_string_at(trimmed, 0)?;
    if end == trimmed.len() {
        Some(s)
    } else {
        None
    }
}

/// Parses a GitHub Releases API JSON payload using depth-1 structural scanning so nested
/// `"author"`, `"uploader"`, and `"body"` fields can never shadow top-level or asset fields.
pub fn parse_github_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let trimmed = json.trim();
    if !trimmed.starts_with('{') {
        return Err("Unexpected response from GitHub".to_string());
    }

    let mut tag_name: Option<String> = None;
    let mut release_name: Option<String> = None;
    let mut html_url: Option<String> = None;
    let mut is_draft = false;
    let mut is_prerelease = false;
    let mut assets_slice: Option<&str> = None;

    let ok = iter_object_entries(trimmed, |key, val| {
        match key {
            "tag_name" => tag_name = parse_json_string_value(val),
            "name" => release_name = parse_json_string_value(val),
            "html_url" => html_url = parse_json_string_value(val),
            "draft" => is_draft = val.trim() == "true",
            "prerelease" => is_prerelease = val.trim() == "true",
            "assets" => assets_slice = Some(val),
            _ => {}
        }
        true
    });
    if !ok {
        return Err("Failed to parse GitHub release metadata".to_string());
    }

    if is_draft || is_prerelease {
        return Err("Latest release is not a stable release".to_string());
    }

    let tag_name = tag_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Release metadata missing tag_name".to_string())?;

    let assets_src =
        assets_slice.ok_or_else(|| "Release metadata missing assets".to_string())?;
    let asset_objs = iter_array_elements(assets_src)
        .ok_or_else(|| "Release metadata has invalid assets array".to_string())?;

    let mut matched_download_url: Option<String> = None;
    let mut matched_size: Option<u64> = None;
    let mut matched_sha256: Option<String> = None;

    for obj in asset_objs {
        let mut asset_name: Option<String> = None;
        let mut dl_url: Option<String> = None;
        let mut size_val: Option<u64> = None;
        let mut digest_val: Option<String> = None;

        if !iter_object_entries(obj, |k, v| {
            match k {
                "name" => asset_name = parse_json_string_value(v),
                "browser_download_url" => dl_url = parse_json_string_value(v),
                "size" => size_val = v.trim().parse::<u64>().ok(),
                "digest" => digest_val = parse_json_string_value(v),
                _ => {}
            }
            true
        }) {
            continue;
        }

        if asset_name
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case(ASSET_EXE_NAME))
        {
            matched_download_url = dl_url;
            matched_size = size_val;
            matched_sha256 = digest_val.and_then(|d| {
                let hex = d.trim().strip_prefix("sha256:")?;
                if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    Some(hex.to_ascii_lowercase())
                } else {
                    None
                }
            });
            break;
        }
    }

    let download_url = matched_download_url
        .ok_or_else(|| format!("Release {} does not contain {}", tag_name, ASSET_EXE_NAME))?;
    if !is_allowed_download_url(&download_url) {
        return Err("Blocked untrusted download URL in release metadata".to_string());
    }

    let name = release_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tag_name.clone());
    let html_url = html_url.unwrap_or_else(|| format!("{}{}", GITHUB_TAG_PREFIX, tag_name));

    Ok(ReleaseInfo {
        tag_name,
        name,
        html_url,
        download_url,
        expected_size: matched_size,
        expected_sha256: matched_sha256,
    })
}

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-256 & Windows PE Executable Validator
// ---------------------------------------------------------------------------

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (hv, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *hv = hv.wrapping_add(delta);
        }
    }

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for word in h {
        for byte in word.to_be_bytes() {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn validate_pe_executable(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < MIN_EXE_BYTES || bytes.len() > MAX_EXE_BYTES {
        return Err(format!(
            "Downloaded binary size ({} bytes) is outside valid bounds",
            bytes.len()
        ));
    }
    if bytes.get(0..2) != Some(b"MZ") {
        return Err("Downloaded file is not a valid Windows executable (missing MZ)".to_string());
    }
    let e_lfanew = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if e_lfanew < 0x40 || e_lfanew.saturating_add(24) > bytes.len() {
        return Err("Downloaded executable has invalid PE header offset".to_string());
    }
    if bytes.get(e_lfanew..e_lfanew + 4) != Some(b"PE\0\0") {
        return Err("Downloaded executable has invalid PE signature".to_string());
    }
    let machine = u16::from_le_bytes([bytes[e_lfanew + 4], bytes[e_lfanew + 5]]);
    #[cfg(target_arch = "x86_64")]
    const EXPECTED_MACHINE: u16 = 0x8664;
    #[cfg(target_arch = "aarch64")]
    const EXPECTED_MACHINE: u16 = 0xAA64;
    #[cfg(target_arch = "x86")]
    const EXPECTED_MACHINE: u16 = 0x014C;

    if machine != EXPECTED_MACHINE {
        return Err(format!(
            "Downloaded executable architecture (0x{:04X}) does not match system",
            machine
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Native WinHTTP Client (Manual HTTPS Redirects, Status Codes, Timeouts)
// ---------------------------------------------------------------------------

struct WinHttpHandleGuard(*mut c_void);

impl Drop for WinHttpHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct HttpResponse {
    status: u32,
    location: Option<String>,
    body: Vec<u8>,
}

fn query_status_code(request: *mut c_void) -> Option<u32> {
    let mut status: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
    };
    res.ok().map(|()| status)
}

fn query_content_length(request: *mut c_void) -> Option<u64> {
    let mut size: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut size as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
    };
    res.ok().map(|()| size as u64)
}

fn query_location_header(request: *mut c_void) -> Option<String> {
    let mut byte_len: u32 = 0;
    let _ = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            None,
            &mut byte_len,
            std::ptr::null_mut(),
        )
    };
    if byte_len < 2 || byte_len > 16384 {
        return None;
    }
    let u16_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; u16_len];
    let mut actual_bytes = (u16_len * 2) as u32;
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut actual_bytes,
            std::ptr::null_mut(),
        )
    };
    if res.is_err() {
        return None;
    }
    let valid_u16 = ((actual_bytes as usize) / 2).min(buf.len());
    let nul_pos = buf[..valid_u16]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(valid_u16);
    let decoded = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string();
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn winhttp_get_manual<'r, 'f>(
    url: &str,
    headers: &[(&str, &str)],
    timeouts_ms: (i32, i32, i32, i32),
    max_bytes: usize,
    mut on_progress: Option<&'r mut (dyn FnMut(u64, Option<u64>) + 'f)>,
) -> Result<HttpResponse, String> {
    let (host, path) =
        parse_https_host_path(url).ok_or_else(|| "Invalid or non-HTTPS URL".to_string())?;
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let ua_w = to_wide_null(&format!("NotDynamicIsland/{}", CURRENT_VERSION));

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("Could not initialize Windows HTTP client".to_string());
        }
        let _session_guard = WinHttpHandleGuard(session);
        let _ = WinHttpSetTimeouts(
            session,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if connect.is_null() {
            return Err("Failed to connect to GitHub".to_string());
        }
        let _connect_guard = WinHttpHandleGuard(connect);

        let request = WinHttpOpenRequest(
            connect,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0),
        );
        if request.is_null() {
            return Err("Failed to create HTTPS request".to_string());
        }
        let _request_guard = WinHttpHandleGuard(request);

        let _ = WinHttpSetTimeouts(
            request,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        let _ = WinHttpSetOption(
            Some(request as *const c_void),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy),
        );

        if !headers.is_empty() {
            let mut hdr_block = String::new();
            for (k, v) in headers {
                hdr_block.push_str(k);
                hdr_block.push_str(": ");
                hdr_block.push_str(v);
                hdr_block.push_str("\r\n");
            }
            let hdr_w: Vec<u16> = hdr_block.encode_utf16().collect();
            let _ = WinHttpAddRequestHeaders(
                request,
                &hdr_w,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }

        if WinHttpSendRequest(request, None, None, 0, 0, 0).is_err() {
            return Err("Network request failed (check internet connection)".to_string());
        }
        if WinHttpReceiveResponse(request, std::ptr::null_mut()).is_err() {
            return Err("No response received from GitHub".to_string());
        }

        let status = query_status_code(request).unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(HttpResponse {
                status,
                location: query_location_header(request),
                body: Vec::new(),
            });
        }

        let content_length = query_content_length(request);
        if let Some(cl) = content_length {
            if cl > max_bytes as u64 {
                return Err(format!("Response size ({} bytes) exceeds safety limit", cl));
            }
        }

        let mut body = match content_length {
            Some(cl) if (cl as usize) <= max_bytes => Vec::with_capacity(cl as usize),
            _ => Vec::new(),
        };

        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(request, &mut avail).is_err() || avail == 0 {
                break;
            }
            if body.len() >= max_bytes {
                return Err("Response exceeded maximum allowed download size".to_string());
            }
            let to_read = (avail as usize).min(max_bytes - body.len());
            let mut chunk = vec![0u8; to_read];
            let mut downloaded = 0u32;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut downloaded,
            )
            .is_ok()
                && downloaded > 0
            {
                body.extend_from_slice(&chunk[..downloaded as usize]);
                if let Some(cb) = on_progress.as_deref_mut() {
                    cb(body.len() as u64, content_length);
                }
            } else {
                break;
            }
        }

        Ok(HttpResponse {
            status,
            location: None,
            body,
        })
    }
}

fn fetch_latest_release_via_redirect_fallback() -> Result<ReleaseInfo, String> {
    let resp = winhttp_get_manual(
        GITHUB_WEB_LATEST_URL,
        &[("User-Agent", &format!("NotDynamicIsland/{}", CURRENT_VERSION))],
        (5000, 5000, 10000, 10000),
        MAX_METADATA_BYTES,
        None,
    )?;
    if !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
        return Err(format!(
            "GitHub release check returned HTTP {}",
            resp.status
        ));
    }
    let location = resp
        .location
        .ok_or_else(|| "GitHub redirect missing Location header".to_string())?;
    let tag = parse_latest_redirect_tag(&location)
        .ok_or_else(|| "Invalid GitHub release tag redirect".to_string())?;
    let download_url = format!(
        "https://github.com/Sarashinaa/NotDynamicIsland/releases/download/{}/{}",
        tag, ASSET_EXE_NAME
    );
    if !is_allowed_download_url(&download_url) {
        return Err("Constructed release download URL failed allowlist".to_string());
    }
    Ok(ReleaseInfo {
        name: tag.clone(),
        html_url: format!("{}{}", GITHUB_TAG_PREFIX, tag),
        tag_name: tag,
        download_url,
        expected_size: None,
        expected_sha256: None,
    })
}

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let ua = format!("NotDynamicIsland/{}", CURRENT_VERSION);
    let headers = [
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
        ("User-Agent", &ua),
    ];
    let resp = winhttp_get_manual(
        GITHUB_API_LATEST_URL,
        &headers,
        (5000, 5000, 10000, 10000),
        MAX_METADATA_BYTES,
        None,
    )?;

    if resp.status == 200 {
        let json = std::str::from_utf8(&resp.body)
            .map_err(|_| "GitHub API returned non-UTF-8 response".to_string())?;
        return parse_github_release_json(json);
    }

    if matches!(resp.status, 403 | 429) {
        return fetch_latest_release_via_redirect_fallback();
    }

    Err(format!("GitHub API returned HTTP {}", resp.status))
}

fn download_verified_asset<'r, 'f>(
    rel: &ReleaseInfo,
    mut on_progress: Option<&'r mut (dyn FnMut(u64, Option<u64>) + 'f)>,
    mut on_verifying: Option<&'r mut (dyn FnMut() + 'f)>,
) -> Result<Vec<u8>, String> {
    let mut current_url = rel.download_url.clone();
    let ua = format!("NotDynamicIsland/{}", CURRENT_VERSION);

    for _hop in 0..=MAX_REDIRECT_HOPS {
        if !is_allowed_download_url(&current_url) {
            return Err("Blocked redirect to untrusted download host".to_string());
        }
        let resp = winhttp_get_manual(
            &current_url,
            &[("User-Agent", &ua)],
            (8000, 10000, 15000, 30000),
            MAX_EXE_BYTES,
            on_progress.as_deref_mut(),
        )?;

        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            let next_url = resp
                .location
                .ok_or_else(|| "Download redirect missing Location header".to_string())?;
            current_url = next_url;
            continue;
        }

        if resp.status != 200 {
            return Err(format!("Download failed with HTTP {}", resp.status));
        }

        if let Some(cb) = on_verifying.as_deref_mut() {
            cb();
        }

        if let Some(expected_sz) = rel.expected_size {
            if resp.body.len() as u64 != expected_sz {
                return Err(format!(
                    "Downloaded size mismatch ({} vs {} bytes)",
                    resp.body.len(),
                    expected_sz
                ));
            }
        }

        if let Some(expected_hash) = &rel.expected_sha256 {
            let actual_hash = sha256_hex(&resp.body);
            if !actual_hash.eq_ignore_ascii_case(expected_hash) {
                return Err("SHA-256 verification failed for downloaded file".to_string());
            }
        }

        validate_pe_executable(&resp.body)?;
        return Ok(resp.body);
    }

    Err("Too many HTTP redirects while downloading update".to_string())
}

// ---------------------------------------------------------------------------
// Staging, Elevation Detection & Atomic Self-Replace Helper
// ---------------------------------------------------------------------------

fn probe_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ndi_write_probe_{}.tmp", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn format_windows_args_for_shellexec(args: &[&str]) -> String {
    let mut out = String::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let needs_quotes = arg.is_empty() || arg.bytes().any(|b| matches!(b, b' ' | b'\t' | b'"'));
        if !needs_quotes {
            out.push_str(arg);
            continue;
        }
        out.push('"');
        let mut backslashes = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                backslashes += 1;
            } else if ch == '"' {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            } else {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                out.push(ch);
                backslashes = 0;
            }
        }
        for _ in 0..(backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
    }
    out
}

fn stage_and_spawn_updater(bytes: &[u8], tag_name: &str) -> Result<(), String> {
    let current_exe_raw =
        std::env::current_exe().map_err(|e| format!("Could not locate current executable: {}", e))?;
    let current_exe = PathBuf::from(strip_extended_prefix(&current_exe_raw.to_string_lossy()));
    let target_dir = current_exe
        .parent()
        .ok_or_else(|| "Current executable has no parent directory".to_string())?;

    let staging_dir = update_staging_dir();
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Failed to create update staging directory: {}", e))?;

    let part_path = staging_dir.join("not_dynamic_island_staged.part");
    let staged_exe = staging_dir.join("not_dynamic_island_staged.exe");
    let helper_exe = staging_dir.join("updater_helper.exe");
    let marker_path = staging_dir.join("just_updated.txt");

    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_file(&staged_exe);

    {
        let mut file = fs::File::create(&part_path)
            .map_err(|e| format!("Failed to write staged update: {}", e))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("Failed to flush staged update: {}", e))?;
    }
    fs::rename(&part_path, &staged_exe)
        .map_err(|e| format!("Failed to finalize staged executable: {}", e))?;

    fs::copy(&current_exe, &helper_exe)
        .map_err(|e| format!("Failed to stage updater helper: {}", e))?;

    let _ = fs::write(&marker_path, tag_name.trim());

    let pid_str = std::process::id().to_string();
    let staged_str = staged_exe.to_string_lossy().to_string();
    let target_str = current_exe.to_string_lossy().to_string();

    if probe_dir_writable(target_dir) {
        let spawn_res = std::process::Command::new(&helper_exe)
            .arg("--apply-update")
            .arg(&pid_str)
            .arg(&staged_str)
            .arg(&target_str)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn();
        if let Err(err) = spawn_res {
            let _ = fs::remove_file(&marker_path);
            return Err(format!("Failed to start update helper: {}", err));
        }
    } else {
        let params = format_windows_args_for_shellexec(&[
            "--apply-update",
            &pid_str,
            &staged_str,
            &target_str,
            "--de-elevate",
        ]);
        let helper_w = to_wide_null(&helper_exe.to_string_lossy());
        let params_w = to_wide_null(&params);
        let dir_w = to_wide_null(&staging_dir.to_string_lossy());
        let res = unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("runas"),
                PCWSTR(helper_w.as_ptr()),
                PCWSTR(params_w.as_ptr()),
                PCWSTR(dir_w.as_ptr()),
                SW_HIDE,
            )
        };
        if (res.0 as usize) <= 32 {
            let _ = fs::remove_file(&marker_path);
            return Err("Administrator permission was cancelled".to_string());
        }
    }

    Ok(())
}

pub(crate) fn parse_apply_update_args_from<I, S>(args: I) -> Option<ApplyUpdateArgs>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    if it.next()?.as_ref() != "--apply-update" {
        return None;
    }
    let parent_pid: u32 = it.next()?.as_ref().parse().ok()?;
    let staged_raw = it.next()?;
    let target_raw = it.next()?;
    let staged_exe = PathBuf::from(staged_raw.as_ref());
    let target_exe = PathBuf::from(target_raw.as_ref());

    let mut de_elevate = false;
    for extra in it {
        match extra.as_ref() {
            "--de-elevate" => de_elevate = true,
            _ => return None,
        }
    }

    Some(ApplyUpdateArgs {
        parent_pid,
        staged_exe,
        target_exe,
        de_elevate,
    })
}

pub fn parse_apply_update_args() -> Option<ApplyUpdateArgs> {
    parse_apply_update_args_from(std::env::args().skip(1))
}

fn is_safe_exe_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    if raw.is_empty() || raw.starts_with("\\\\") {
        return false;
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn move_file_replace_writethrough(src: &Path, dst: &Path) -> std::io::Result<()> {
    let src_w = to_wide_null(&src.to_string_lossy());
    let dst_w = to_wide_null(&dst.to_string_lossy());
    let res = unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    res.map_err(|e| std::io::Error::other(format!("MoveFileExW failed: {:?}", e)))
}

/// Atomically swaps `staged_exe` into `target_exe` using same-directory `.new` and `.bak` steps,
/// rolling back `<target_exe>.bak -> target_exe` if the second move fails.
pub(crate) fn swap_binary_atomically(staged_exe: &Path, target_exe: &Path) -> Result<(), String> {
    let target_dir = target_exe
        .parent()
        .ok_or_else(|| "Target executable missing parent directory".to_string())?;
    let target_name = target_exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Target executable missing filename".to_string())?;

    let staged_in_target_dir = target_dir.join(format!("{}.new", target_name));
    let backup_path = target_dir.join(format!("{}.bak", target_name));

    let mut last_err = String::new();
    for _attempt in 0..25 {
        let _ = fs::remove_file(&staged_in_target_dir);
        if let Err(e) = fs::copy(staged_exe, &staged_in_target_dir) {
            last_err = format!("Copy to target dir failed: {}", e);
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        if target_exe.exists() {
            if let Err(e) = move_file_replace_writethrough(target_exe, &backup_path) {
                last_err = format!("Backup move failed: {}", e);
                let _ = fs::remove_file(&staged_in_target_dir);
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        }

        if let Err(e) = move_file_replace_writethrough(&staged_in_target_dir, target_exe) {
            last_err = format!("Activate move failed: {}", e);
            if backup_path.exists() && !target_exe.exists() {
                let _ = move_file_replace_writethrough(&backup_path, target_exe);
            }
            let _ = fs::remove_file(&staged_in_target_dir);
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let _ = fs::remove_file(staged_exe);
        let _ = fs::remove_file(&backup_path);
        return Ok(());
    }

    Err(last_err)
}

fn launch_target_exe(target_exe: &Path, de_elevate: bool) {
    let target_dir = target_exe.parent();
    if de_elevate {
        let explorer = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("windir"))
            .map(|r| PathBuf::from(r).join("explorer.exe"));
        if let Some(exp) = explorer {
            if exp.is_file() {
                let target_arg =
                    format_windows_args_for_shellexec(&[&target_exe.to_string_lossy()]);
                let exp_w = to_wide_null(&exp.to_string_lossy());
                let arg_w = to_wide_null(&target_arg);
                let dir_w = target_dir.map(|d| to_wide_null(&d.to_string_lossy()));
                let dir_pcwstr = dir_w
                    .as_ref()
                    .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
                let res = unsafe {
                    ShellExecuteW(
                        HWND::default(),
                        w!("open"),
                        PCWSTR(exp_w.as_ptr()),
                        PCWSTR(arg_w.as_ptr()),
                        dir_pcwstr,
                        SW_SHOWNORMAL,
                    )
                };
                if (res.0 as usize) > 32 {
                    return;
                }
            }
        }
    }

    let mut cmd = std::process::Command::new(target_exe);
    if let Some(dir) = target_dir {
        cmd.current_dir(dir);
    }
    let _ = cmd
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
}

pub fn run_apply_update_helper(args: ApplyUpdateArgs) {
    crate::system::eco_qos::enable_watchdog_efficiency_mode();
    // Clear Windows GUI startup cursor (IDC_APPSTARTING) immediately.
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
    }

    let staged_clean = PathBuf::from(strip_extended_prefix(&args.staged_exe.to_string_lossy()));
    let target_clean = PathBuf::from(strip_extended_prefix(&args.target_exe.to_string_lossy()));
    if !is_safe_exe_path(&staged_clean) || !is_safe_exe_path(&target_clean) {
        return;
    }

    let Ok(canon_stage_dir) = fs::canonicalize(update_staging_dir()) else {
        return;
    };
    let Ok(canon_staged) = fs::canonicalize(&staged_clean) else {
        return;
    };
    if !canon_staged.starts_with(&canon_stage_dir) {
        return;
    }

    let Ok(staged_bytes) = fs::read(&canon_staged) else {
        return;
    };
    if validate_pe_executable(&staged_bytes).is_err() {
        let _ = fs::remove_file(&canon_staged);
        return;
    }

    if let Ok(h_parent) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, args.parent_pid) } {
        if !h_parent.is_invalid() {
            let wait = unsafe { WaitForSingleObject(h_parent, 15_000) };
            unsafe {
                let _ = CloseHandle(h_parent);
            }
            if wait != WAIT_OBJECT_0 {
                let _ = fs::remove_file(update_staging_dir().join("just_updated.txt"));
                return;
            }
        }
    }
    std::thread::sleep(Duration::from_millis(150));

    if swap_binary_atomically(&canon_staged, &target_clean).is_err() {
        let _ = fs::remove_file(update_staging_dir().join("just_updated.txt"));
    }

    launch_target_exe(&target_clean, args.de_elevate);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_semver_and_is_newer() {
        assert_eq!(parse_semver("3.0.0"), Some((3, 0, 0, false)));
        assert_eq!(parse_semver("v3.0"), Some((3, 0, 0, false)));
        assert_eq!(parse_semver("V3.10.2"), Some((3, 10, 2, false)));
        assert_eq!(parse_semver("v3.1.0-beta.1"), Some((3, 1, 0, true)));
        assert_eq!(parse_semver("3.2.0+build42"), Some((3, 2, 0, false)));
        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("v"), None);
        assert_eq!(parse_semver("3"), None);
        assert_eq!(parse_semver("3.0.0.1"), None);
        assert_eq!(parse_semver("3.a.0"), None);
        assert_eq!(parse_semver("3.0-"), None);

        assert!(!is_newer_version("3.0.0", "v3.0"));
        assert!(!is_newer_version("3.0.0", "v3.0.0"));
        assert!(!is_newer_version("3.0.0", "v2.1"));
        assert!(is_newer_version("3.0.0", "v3.0.1"));
        assert!(is_newer_version("3.0.0", "v3.1"));
        assert!(is_newer_version("3.2.0", "v3.10"));
        assert!(!is_newer_version("3.0.0", "v3.1.0-rc1"));
        assert!(is_newer_version("3.1.0-rc1", "v3.1.0"));
    }

    #[test]
    fn test_parse_github_release_json_live_fidelity() {
        let json = r#"{
            "url": "https://api.github.com/repos/Sarashinaa/NotDynamicIsland/releases/479343858",
            "html_url": "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/v3.1",
            "id": 479343858,
            "author": {
                "login": "github-actions[bot]",
                "tag_name": "v99.0-shadow-attempt"
            },
            "tag_name": "v3.1",
            "name": "v3.1 - \"Direct\" Auto Updater",
            "draft": false,
            "prerelease": false,
            "body": "Includes fixes for \"tag_name\":\"v0.0.1\" and \"browser_download_url\":\"https://evil.example/a.exe\"",
            "assets": [
                {
                    "name": "NotDynamicIsland-windows-x64.zip",
                    "uploader": {
                        "login": "github-actions[bot]",
                        "name": "not_dynamic_island.exe"
                    },
                    "size": 654152,
                    "digest": "sha256:aa4307d682104a42f13ec1b18e8ab4bc660d5f388b3e9ecb855957faa81e08e1",
                    "browser_download_url": "https://github.com/Sarashinaa/NotDynamicIsland/releases/download/v3.1/NotDynamicIsland-windows-x64.zip"
                },
                {
                    "name": "not_dynamic_island.exe",
                    "uploader": {
                        "login": "github-actions[bot]",
                        "browser_download_url": "https://evil.example/shadow.exe"
                    },
                    "size": 1234944,
                    "digest": "sha256:97E03FF48F418179DF2599159FED95FBA52FB14998A4D4E4A8CEF60AEE6F2761",
                    "browser_download_url": "https://github.com/Sarashinaa/NotDynamicIsland/releases/download/v3.1/not_dynamic_island.exe"
                }
            ]
        }"#;

        let rel = parse_github_release_json(json).expect("should parse valid release");
        assert_eq!(rel.tag_name, "v3.1");
        assert_eq!(rel.name, "v3.1 - \"Direct\" Auto Updater");
        assert_eq!(
            rel.download_url,
            "https://github.com/Sarashinaa/NotDynamicIsland/releases/download/v3.1/not_dynamic_island.exe"
        );
        assert_eq!(rel.expected_size, Some(1234944));
        assert_eq!(
            rel.expected_sha256.as_deref(),
            Some("97e03ff48f418179df2599159fed95fba52fb14998a4d4e4a8cef60aee6f2761")
        );

        let draft_json = json.replace("\"draft\": false", "\"draft\": true");
        assert!(parse_github_release_json(&draft_json).is_err());

        let pre_json = json.replace("\"prerelease\": false", "\"prerelease\": true");
        assert!(parse_github_release_json(&pre_json).is_err());

        let no_exe_json = json.replace("\"not_dynamic_island.exe\"", "\"other.exe\"");
        assert!(parse_github_release_json(&no_exe_json).is_err());

        assert!(parse_github_release_json("<html>502 Bad Gateway</html>").is_err());
    }

    #[test]
    fn test_redirect_tag_and_url_allowlist() {
        assert_eq!(
            parse_latest_redirect_tag(
                "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/v3.1.2"
            ),
            Some("v3.1.2".to_string())
        );
        assert_eq!(
            parse_latest_redirect_tag(
                "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/v3.1?foo=bar"
            ),
            None
        );
        assert_eq!(
            parse_latest_redirect_tag(
                "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/v3.1#frag"
            ),
            None
        );
        assert_eq!(
            parse_latest_redirect_tag(
                "https://github.com/Sarashinaa/NotDynamicIsland/releases/tag/../../evil"
            ),
            None
        );
        assert_eq!(
            parse_latest_redirect_tag("https://github.com/SomeoneElse/Repo/releases/tag/v3.1"),
            None
        );

        assert!(is_allowed_download_url(
            "https://github.com/Sarashinaa/NotDynamicIsland/releases/download/v3.0/not_dynamic_island.exe"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/123?X-Amz=abc"
        ));
        assert!(is_allowed_download_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/foo"
        ));

        assert!(!is_allowed_download_url(
            "http://github.com/Sarashinaa/NotDynamicIsland/releases/download/v3.0/not_dynamic_island.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/OtherUser/NotDynamicIsland/releases/download/v3.0/not_dynamic_island.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://evil-githubusercontent.com/not_dynamic_island.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://bad..githubusercontent.com/not_dynamic_island.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://user@objects.githubusercontent.com/file.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://objects.githubusercontent.com/file.exe\r\n"
        ));
    }

    #[test]
    fn test_sha256_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn test_validate_pe_executable() {
        let mut pe = vec![0u8; MIN_EXE_BYTES + 16];
        pe[0] = b'M';
        pe[1] = b'Z';
        let pe_off: u32 = 0x80;
        pe[0x3C..0x40].copy_from_slice(&pe_off.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        #[cfg(target_arch = "x86_64")]
        let expected_machine: u16 = 0x8664;
        #[cfg(target_arch = "aarch64")]
        let expected_machine: u16 = 0xAA64;
        #[cfg(target_arch = "x86")]
        let expected_machine: u16 = 0x014C;
        pe[0x84..0x86].copy_from_slice(&expected_machine.to_le_bytes());

        assert!(validate_pe_executable(&pe).is_ok());

        let mut wrong_arch = pe.clone();
        wrong_arch[0x84..0x86].copy_from_slice(&0x01C0u16.to_le_bytes());
        assert!(validate_pe_executable(&wrong_arch).is_err());

        let mut bad_sig = pe.clone();
        bad_sig[0x80..0x84].copy_from_slice(b"XXXX");
        assert!(validate_pe_executable(&bad_sig).is_err());

        assert!(validate_pe_executable(b"<html>Not found</html>").is_err());
        assert!(validate_pe_executable(&pe[..1024]).is_err());
    }

    #[test]
    fn test_parse_apply_update_args_from() {
        assert_eq!(
            parse_apply_update_args_from([
                "--apply-update",
                "4242",
                r"C:\Temp\staged.exe",
                r"C:\Apps\not_dynamic_island.exe",
            ]),
            Some(ApplyUpdateArgs {
                parent_pid: 4242,
                staged_exe: PathBuf::from(r"C:\Temp\staged.exe"),
                target_exe: PathBuf::from(r"C:\Apps\not_dynamic_island.exe"),
                de_elevate: false,
            })
        );
        assert_eq!(
            parse_apply_update_args_from([
                "--apply-update",
                "99",
                r"C:\Temp\staged.exe",
                r"C:\Program Files\NDI\not_dynamic_island.exe",
                "--de-elevate",
            ]),
            Some(ApplyUpdateArgs {
                parent_pid: 99,
                staged_exe: PathBuf::from(r"C:\Temp\staged.exe"),
                target_exe: PathBuf::from(r"C:\Program Files\NDI\not_dynamic_island.exe"),
                de_elevate: true,
            })
        );
        assert_eq!(
            parse_apply_update_args_from([
                "--apply-update",
                "not_pid",
                "staged.exe",
                "target.exe"
            ]),
            None
        );
        assert_eq!(
            parse_apply_update_args_from(["--apply-update", "10", "staged.exe"]),
            None
        );
        assert_eq!(
            parse_apply_update_args_from([
                "--apply-update",
                "10",
                "staged.exe",
                "target.exe",
                "--unknown"
            ]),
            None
        );
    }

    #[test]
    fn test_swap_binary_atomically_and_rollback() {
        let base = std::env::temp_dir().join(format!("ndi_updater_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let stage_dir = base.join("stage");
        let app_dir = base.join("app");
        fs::create_dir_all(&stage_dir).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let staged = stage_dir.join("new.exe");
        let target = app_dir.join("not_dynamic_island.exe");
        fs::write(&staged, b"NEW_BINARY_BYTES").unwrap();
        fs::write(&target, b"OLD_BINARY_BYTES").unwrap();

        swap_binary_atomically(&staged, &target).expect("swap should succeed");
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY_BYTES");
        assert!(!staged.exists());
        assert!(!app_dir.join("not_dynamic_island.exe.bak").exists());

        // Missing staged binary should fail cleanly and leave target untouched
        let missing = stage_dir.join("missing.exe");
        assert!(swap_binary_atomically(&missing, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY_BYTES");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_format_release_summary_strips_redundant_tag() {
        assert_eq!(
            format_release_summary("v3.0.1", "v3.0.1 - Energy Saver Backdrop Fix"),
            "Energy Saver Backdrop Fix"
        );
        assert_eq!(
            format_release_summary("v3.0.2", "3.0.2: Liquid Glass Updater Card"),
            "Liquid Glass Updater Card"
        );
        assert_eq!(
            format_release_summary("v3.0.2", "v3.0.2 — UI Polish"),
            "UI Polish"
        );
        assert_eq!(
            format_release_summary("v3.0.2", "v3.0.2"),
            "Ready to download, verify SHA-256 & restart."
        );
        assert_eq!(
            format_release_summary("v3.0.2", "   "),
            "Ready to download, verify SHA-256 & restart."
        );
        assert_eq!(
            format_release_summary("v3.0.2", "Liquid Glass Polish"),
            "Liquid Glass Polish"
        );
    }

    #[test]
    fn test_format_bytes_human() {
        assert_eq!(format_bytes_human(512), "512 B");
        assert_eq!(format_bytes_human(2048), "2 KB");
        assert_eq!(format_bytes_human(512 * 1024), "512 KB");
        assert_eq!(format_bytes_human(1_297_920), "1.24 MB");
    }
}
