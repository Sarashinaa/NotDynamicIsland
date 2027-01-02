//! Pinned vs running window matching (Win32, Chromium profiles, PWAs, UWP).
use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockWindowEntry {
    pub hwnd: isize,
    pub title: String,
    pub is_active: bool,
    pub is_minimized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningAppGroup {
    pub exe_key: String,
    pub title: String,
    pub exe_path: String,
    pub hwnds: Vec<isize>,
    pub windows: Vec<DockWindowEntry>,
    pub is_active: bool,
    pub aumid: String,
    pub is_pwa: bool,
    pub has_pkg_aumid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockItemKind {
    Pinned,
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockItem {
    pub id: String,
    pub label: String,
    pub kind: DockItemKind,
    pub pinned_index: Option<usize>,
    pub target_path: String,
    pub resolved_exe: String,
    pub args: String,
    pub icon_key: String,
    pub icon_path: String,
    pub icon_index: i32,
    pub hwnds: Vec<isize>,
    pub windows: Vec<DockWindowEntry>,
    pub is_focused: bool,
}

pub fn is_browser_exe(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "brave"
            | "chrome"
            | "msedge"
            | "firefox"
            | "opera"
            | "vivaldi"
            | "arc"
            | "zen"
            | "chromium"
    )
}

pub fn extract_pwa_app_id(args: &str, target_path: &str) -> Option<String> {
    let lower_args = args.to_ascii_lowercase();
    if let Some(pos) = lower_args.find("--app-id=") {
        let tail = &lower_args[pos + "--app-id=".len()..];
        let trimmed = tail.trim_start_matches('"');
        let id: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    for src in [target_path, args] {
        let lower = src.to_ascii_lowercase();
        if let Some(pos) = lower.find("_crx_") {
            let tail = &lower[pos + "_crx_".len()..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

pub fn extract_profile_dir_arg(args: &str) -> Option<String> {
    let lower = args.to_ascii_lowercase();
    let flag = "--profile-directory=";
    let pos = lower.find(flag)?;
    let tail = &args[pos + flag.len()..];
    let raw = if let Some(rest) = tail.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        tail.split_whitespace().next().unwrap_or("")
    };
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

pub fn has_regular_browser_title_suffix(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.ends_with(" - brave")
        || lower.ends_with(" - google chrome")
        || lower.ends_with(" - microsoft edge")
        || lower.ends_with(" - opera")
        || lower.ends_with(" - vivaldi")
        || lower.ends_with(" - mozilla firefox")
        || lower.ends_with(" - chromium")
        || lower.ends_with(" \u{2014} mozilla firefox")
}

pub fn is_pwa_window(aumid: &str, exe_stem: &str, title: &str) -> bool {
    let aumid_lower = aumid.to_ascii_lowercase();
    if aumid_lower.contains("_crx_") {
        return true;
    }
    if is_browser_exe(exe_stem) {
        if aumid.contains('!')
            && !aumid_lower.starts_with("microsoft.microsoftedge")
            && !has_regular_browser_title_suffix(title)
        {
            return true;
        }
        return false;
    }
    false
}

pub(super) fn aumid_matches_profile(aumid: &str, profile_norm: &str) -> bool {
    if aumid.is_empty() {
        return profile_norm == "default";
    }
    let norm: String = aumid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if norm.ends_with(profile_norm) {
        return true;
    }
    profile_norm == "default" && !norm.contains("profile")
}

pub(super) fn push_group_into_slot(
    r: &RunningAppGroup,
    matched_hwnds: &mut Vec<isize>,
    matched_windows: &mut Vec<DockWindowEntry>,
    is_focused: &mut bool,
) {
    matched_hwnds.extend_from_slice(&r.hwnds);
    matched_windows.extend(r.windows.iter().cloned());
    *is_focused |= r.is_active;
}

pub fn merge_pinned_and_running(
    pinned: &[PinnedDockApp],
    running: &[RunningAppGroup],
) -> Vec<DockItem> {
    let mut consumed = vec![false; running.len()];
    let mut matched_hwnds: Vec<Vec<isize>> = vec![Vec::new(); pinned.len()];
    let mut matched_windows: Vec<Vec<DockWindowEntry>> = vec![Vec::new(); pinned.len()];
    let mut pin_focused = vec![false; pinned.len()];

    pub(super) struct PinMeta {
        exe_key: String,
        stem: String,
        name: String,
        is_shell_apps: bool,
        shell_aumid: Option<String>,
        pwa_id: Option<String>,
        is_pwa_pin: bool,
        profile_dir: Option<String>,
    }

    let metas: Vec<PinMeta> = pinned
        .iter()
        .map(|pin| {
            let target_lower = pin.target_path.to_ascii_lowercase();
            let exe_key = if !pin.resolved_exe.is_empty() {
                pin.resolved_exe.to_ascii_lowercase()
            } else if target_lower.ends_with(".lnk") {
                if file_stem_lower(&pin.icon_path) == "explorer" {
                    normalize_exe_key(&pin.icon_path)
                } else {
                    String::new()
                }
            } else if target_lower.starts_with("shell:appsfolder\\")
                || target_lower.starts_with("ms-settings:")
            {
                String::new()
            } else {
                normalize_exe_key(&pin.target_path)
            };
            let stem = file_stem_lower(&exe_key);
            let name = pin.name.to_ascii_lowercase();
            let args_lower = pin.args.to_ascii_lowercase();
            let is_shell_apps = target_lower.starts_with("shell:appsfolder\\");
            let shell_aumid = target_lower
                .strip_prefix("shell:appsfolder\\")
                .map(|s| s.to_string());
            let pwa_id = extract_pwa_app_id(&pin.args, &pin.target_path);
            let is_pwa_pin =
                pwa_id.is_some() || stem.ends_with("_proxy") || args_lower.contains("--app=");
            let profile_dir = extract_profile_dir_arg(&pin.args);
            PinMeta {
                exe_key,
                stem,
                name,
                is_shell_apps,
                shell_aumid,
                pwa_id,
                is_pwa_pin,
                profile_dir,
            }
        })
        .collect();

    // Pass 1: Specific pins first (installed PWAs + profile-pinned browsers + AppsFolder PWAs)
    for (idx, meta) in metas.iter().enumerate() {
        if !meta.is_pwa_pin && meta.profile_dir.is_none() && !meta.is_shell_apps {
            continue;
        }
        for (r_idx, r) in running.iter().enumerate() {
            if consumed[r_idx] {
                continue;
            }
            let r_stem = file_stem_lower(&r.exe_key);
            let is_match = if meta.is_pwa_pin {
                if !r.is_pwa {
                    false
                } else if let Some(ref pid) = meta.pwa_id {
                    r.aumid.to_ascii_lowercase().contains(pid)
                } else {
                    !has_regular_browser_title_suffix(&r.title)
                        && !meta.name.is_empty()
                        && r.title.to_ascii_lowercase().contains(&meta.name)
                }
            } else if let Some(ref prof) = meta.profile_dir {
                !r.is_pwa
                    && ((!meta.exe_key.is_empty() && r.exe_key == meta.exe_key)
                        || (!meta.stem.is_empty() && meta.stem == r_stem))
                    && aumid_matches_profile(&r.aumid, prof)
            } else if meta.is_shell_apps {
                let exact_aumid = meta
                    .shell_aumid
                    .as_deref()
                    .map(|sa| !sa.is_empty() && r.aumid.eq_ignore_ascii_case(sa))
                    .unwrap_or(false);
                let pwa_title_match = r.is_pwa
                    && !has_regular_browser_title_suffix(&r.title)
                    && !meta.name.is_empty()
                    && r.title.to_ascii_lowercase().contains(&meta.name);
                exact_aumid || pwa_title_match
            } else {
                false
            };

            if is_match {
                consumed[r_idx] = true;
                push_group_into_slot(
                    r,
                    &mut matched_hwnds[idx],
                    &mut matched_windows[idx],
                    &mut pin_focused[idx],
                );
            }
        }
    }

    // Pass 2: General pins (never let regular browser tabs swallow PWA/UWP pins or cross into PWAs)
    for (idx, (pin, meta)) in pinned.iter().zip(metas.iter()).enumerate() {
        if meta.is_pwa_pin || meta.profile_dir.is_some() {
            continue;
        }
        let target_lower = pin.target_path.to_ascii_lowercase();
        for (r_idx, r) in running.iter().enumerate() {
            if consumed[r_idx] || r.is_pwa {
                continue;
            }
            let r_stem = file_stem_lower(&r.exe_key);
            let r_is_browser = is_browser_exe(&r_stem);
            let exact_exe = !meta.exe_key.is_empty() && r.exe_key == meta.exe_key;
            let same_stem =
                !meta.stem.is_empty() && meta.stem == r_stem && meta.stem != "applicationframehost";
            let uwp_settings_match = (pin.target_path.eq_ignore_ascii_case("ms-settings:")
                || (meta.is_shell_apps && target_lower.contains("immersivecontrolpanel")))
                && r_stem == "systemsettings";
            let shell_uwp_match = meta.is_shell_apps
                && !r_is_browser
                && ((!meta.name.is_empty() && r.title.to_ascii_lowercase().contains(&meta.name))
                    || (!r_stem.is_empty()
                        && r_stem != "applicationframehost"
                        && target_lower.contains(&r_stem)));
            let uwp_name_match = meta.stem.is_empty()
                && !r_is_browser
                && !meta.name.is_empty()
                && !has_regular_browser_title_suffix(&r.title)
                && r.title.to_ascii_lowercase().contains(&meta.name);

            if exact_exe || same_stem || uwp_settings_match || shell_uwp_match || uwp_name_match {
                consumed[r_idx] = true;
                push_group_into_slot(
                    r,
                    &mut matched_hwnds[idx],
                    &mut matched_windows[idx],
                    &mut pin_focused[idx],
                );
            }
        }
    }

    let mut items = Vec::with_capacity(pinned.len() + running.len());
    for (idx, (pin, meta)) in pinned.iter().zip(metas).enumerate() {
        let mut wins = std::mem::take(&mut matched_windows[idx]);
        wins.sort_by_key(|w| (!w.is_active, w.is_minimized));
        let hwnds: Vec<isize> = if wins.is_empty() {
            std::mem::take(&mut matched_hwnds[idx])
        } else {
            wins.iter().map(|w| w.hwnd).collect()
        };

        let icon_path = if !pin.icon_path.is_empty() {
            pin.icon_path.clone()
        } else {
            pin.target_path.clone()
        };
        let icon_key = format!(
            "pin:{}:{}:{}",
            icon_path.to_ascii_lowercase(),
            pin.icon_index,
            pin.name.to_ascii_lowercase()
        );
        items.push(DockItem {
            id: format!("pin:{}:{}", idx, pin.target_path.to_ascii_lowercase()),
            label: pin.name.clone(),
            kind: DockItemKind::Pinned,
            pinned_index: Some(idx),
            target_path: pin.target_path.clone(),
            resolved_exe: meta.exe_key,
            args: pin.args.clone(),
            icon_key,
            icon_path,
            icon_index: pin.icon_index,
            hwnds,
            windows: wins,
            is_focused: pin_focused[idx],
        });
    }

    // Pass 3: Merge remaining unmatched running groups that belong to the same non-PWA app
    // (e.g. an unpinned multi-profile browser with 2+ windows, or multi-window UWP apps)
    let mut merged_running_indices: Vec<Vec<usize>> = Vec::new();
    let mut group_slot_by_key: HashMap<String, usize> = HashMap::new();
    for (r_idx, r) in running.iter().enumerate() {
        if consumed[r_idx] {
            continue;
        }
        let merge_key = if r.is_pwa && !r.aumid.is_empty() {
            format!("pwa:{}", r.aumid.to_ascii_lowercase())
        } else if !r.exe_key.is_empty() && !r.exe_key.starts_with("uwp:") {
            format!("exe:{}", r.exe_key)
        } else if !r.aumid.is_empty() {
            format!("aumid:{}", r.aumid.to_ascii_lowercase())
        } else {
            format!("idx:{}", r_idx)
        };
        if let Some(&slot) = group_slot_by_key.get(&merge_key) {
            merged_running_indices[slot].push(r_idx);
        } else {
            let slot = merged_running_indices.len();
            group_slot_by_key.insert(merge_key, slot);
            merged_running_indices.push(vec![r_idx]);
        }
    }

    for indices in merged_running_indices {
        let primary = &running[indices[0]];
        let mut wins = Vec::new();
        let mut hwnds = Vec::new();
        let mut is_focused = false;
        let mut best_title = primary.title.clone();
        for &r_idx in &indices {
            let r = &running[r_idx];
            wins.extend(r.windows.iter().cloned());
            hwnds.extend_from_slice(&r.hwnds);
            if r.is_active {
                is_focused = true;
                best_title = r.title.clone();
            }
        }
        wins.sort_by_key(|w| (!w.is_active, w.is_minimized));
        if !wins.is_empty() {
            hwnds = wins.iter().map(|w| w.hwnd).collect();
        }
        let first_hwnd = hwnds.first().copied().unwrap_or(0);
        let is_uwp_or_store = primary.exe_path.is_empty()
            || primary
                .exe_path
                .to_ascii_lowercase()
                .contains("\\windowsapps\\")
            || file_stem_lower(&primary.exe_path) == "applicationframehost"
            || primary.has_pkg_aumid;
        let resolved_icon_path = if (is_uwp_or_store || primary.is_pwa)
            && !primary.aumid.is_empty()
            && (is_uwp_or_store || primary.aumid.contains('!'))
        {
            format!("shell:AppsFolder\\{}", primary.aumid)
        } else {
            primary.exe_path.clone()
        };
        let icon_key = if primary.is_pwa && !primary.aumid.is_empty() {
            format!("run:pwa:{}", primary.aumid.to_ascii_lowercase())
        } else if is_uwp_or_store && !primary.aumid.is_empty() {
            format!("run:appx:{}", primary.aumid.to_ascii_lowercase())
        } else if !primary.exe_key.is_empty() {
            format!("run:{}", primary.exe_key)
        } else {
            format!("hwnd:{}", first_hwnd)
        };
        let label = if primary.is_pwa && !best_title.is_empty() {
            best_title
        } else {
            friendly_name_from_exe(&primary.exe_path, &best_title)
        };
        items.push(DockItem {
            id: if primary.is_pwa && !primary.aumid.is_empty() {
                format!(
                    "run:pwa:{}:{}",
                    primary.aumid.to_ascii_lowercase(),
                    first_hwnd
                )
            } else {
                format!("run:{}:{}", primary.exe_key, first_hwnd)
            },
            label,
            kind: DockItemKind::Running,
            pinned_index: None,
            target_path: if resolved_icon_path.is_empty() {
                primary.exe_path.clone()
            } else {
                resolved_icon_path.clone()
            },
            resolved_exe: primary.exe_key.clone(),
            args: String::new(),
            icon_key,
            icon_path: resolved_icon_path,
            icon_index: 0,
            hwnds,
            windows: wins,
            is_focused,
        });
    }

    items
}
