//! Windows Taskbar pin auto-import (Taskband\Favorites PIDL parser and .lnk resolver).
use super::*;
// =========================================================================
// Accurate Taskbar Pin Auto-Import (Taskband Favorites PIDLs + .lnk fallback)
// =========================================================================

pub(super) struct ComApartmentGuard(bool);

impl ComApartmentGuard {
    pub(super) fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.0 >= 0)
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub(super) fn is_self_pinned_target(name: &str, target_path: &str, resolved_exe: &str) -> bool {
    let self_stem = std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
        })
        .unwrap_or_else(|| "not_dynamic_island".to_string());
    let check = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("not_dynamic_island")
            || (!self_stem.is_empty() && file_stem_lower(&lower) == self_stem)
    };
    check(name) || check(target_path) || check(resolved_exe)
}

/// Parses Windows Explorer `Taskband\Favorites` binary PIDL stream `[tag:u8][len:u32 LE][pidl]...[0xFF]`.
pub fn parse_taskband_favorites_pidls(blob: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < blob.len() {
        let tag = blob[pos];
        if tag == 0xFF {
            break;
        }
        if pos + 5 > blob.len() {
            break;
        }
        let len = u32::from_le_bytes([blob[pos + 1], blob[pos + 2], blob[pos + 3], blob[pos + 4]])
            as usize;
        let start = pos + 5;
        let end = start.saturating_add(len);
        if end > blob.len() {
            break;
        }
        if tag == 0x00 && len >= 4 {
            out.push(&blob[start..end]);
        }
        pos = end;
    }
    out
}

pub(super) fn read_taskband_favorites_blob() -> Option<Vec<u8>> {
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
    let val_name = to_wide_null("Favorites");
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }

    let mut byte_len = 0u32;
    let q_size = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    if q_size.is_err() || byte_len == 0 || byte_len > 262_144 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u8; byte_len as usize];
    let q_data = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q_data.is_ok() {
        buf.truncate(byte_len as usize);
        Some(buf)
    } else {
        None
    }
}

unsafe fn take_cotask_pwstr(pw: PWSTR) -> String {
    if pw.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *pw.0.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(pw.0, len));
        CoTaskMemFree(Some(pw.0 as *const _));
        sanitize_single_line(&s)
    }
}

pub(super) fn normalize_apps_folder_target(raw_parsing: &str) -> String {
    let clean = sanitize_single_line(raw_parsing);
    let lower = clean.to_ascii_lowercase();
    pub(super) const APPS_GUID_PREFIX: &str = "::{4234d49b-0245-4df3-b780-3893943456e1}\\";
    if lower.starts_with("shell:appsfolder\\") {
        clean
    } else if lower.starts_with(APPS_GUID_PREFIX) {
        format!("shell:AppsFolder\\{}", &clean[APPS_GUID_PREFIX.len()..])
    } else if clean.contains('!') {
        format!("shell:AppsFolder\\{}", clean)
    } else {
        clean
    }
}

pub(super) fn infer_uwp_exe_hint(name: &str, parsing_target: &str) -> String {
    let hay = format!("{} {}", name, parsing_target).to_ascii_lowercase();
    if hay.contains("windowsterminal") || hay == "terminal " || hay.starts_with("terminal ") {
        "windowsterminal.exe".to_string()
    } else if hay.contains("spotify") {
        "spotify.exe".to_string()
    } else if hay.contains("whatsapp") {
        "whatsapp.exe".to_string()
    } else if hay.contains("immersivecontrolpanel") || hay.contains("windows.settings") {
        "systemsettings.exe".to_string()
    } else if hay.contains("msedge") {
        "msedge.exe".to_string()
    } else if hay.contains("windowscalculator") {
        "calculatorapp.exe".to_string()
    } else {
        String::new()
    }
}

pub(super) fn import_from_taskband_favorites() -> Vec<PinnedDockApp> {
    let mut pins = Vec::new();
    let Some(blob) = read_taskband_favorites_blob() else {
        return pins;
    };
    let pidls = parse_taskband_favorites_pidls(&blob);
    for pidl_bytes in pidls {
        // Ensure zero terminator safety
        let mut aligned = Vec::with_capacity(pidl_bytes.len() + 2);
        aligned.extend_from_slice(pidl_bytes);
        aligned.extend_from_slice(&[0u8, 0u8]);
        let Some(item) = (unsafe { create_shell_item_from_pidl(&aligned) }) else {
            continue;
        };

        let display_name = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY).ok() }
            .map(|pw| unsafe { take_cotask_pwstr(pw) })
            .unwrap_or_default();

        let fs_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok() }
            .map(|pw| unsafe { take_cotask_pwstr(pw) })
            .unwrap_or_default();

        let resolved = if !fs_path.is_empty() {
            let p = PathBuf::from(&fs_path);
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
            {
                resolve_lnk_to_pinned(&p).map(|mut app| {
                    if !display_name.is_empty() {
                        app.name = display_name.clone();
                    }
                    app
                })
            } else if p.exists() {
                let name = if !display_name.is_empty() {
                    display_name.clone()
                } else {
                    p.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string()
                };
                Some(PinnedDockApp {
                    name,
                    target_path: fs_path.clone(),
                    resolved_exe: normalize_exe_key(&fs_path),
                    args: String::new(),
                    icon_path: fs_path,
                    icon_index: 0,
                })
            } else {
                None
            }
        } else {
            let parsing = unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok() }
                .map(|pw| unsafe { take_cotask_pwstr(pw) })
                .unwrap_or_default();
            let target = normalize_apps_folder_target(&parsing);
            if target.is_empty() {
                None
            } else {
                let name = if !display_name.is_empty() {
                    display_name.clone()
                } else {
                    "App".to_string()
                };
                let hint = infer_uwp_exe_hint(&name, &target);
                Some(PinnedDockApp {
                    name,
                    target_path: target.clone(),
                    resolved_exe: hint,
                    args: String::new(),
                    icon_path: target,
                    icon_index: 0,
                })
            }
        };

        if let Some(app) = resolved {
            if is_self_pinned_target(&app.name, &app.target_path, &app.resolved_exe) {
                continue;
            }
            if !pins.iter().any(|p: &PinnedDockApp| {
                p.target_path.eq_ignore_ascii_case(&app.target_path)
                    && p.args.eq_ignore_ascii_case(&app.args)
            }) {
                pins.push(app);
            }
        }
    }
    pins
}

pub fn import_windows_taskbar_pins() -> Vec<PinnedDockApp> {
    let _com = ComApartmentGuard::enter();
    let mut pins = import_from_taskband_favorites();

    if pins.is_empty() {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let taskbar_dir = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Internet Explorer")
                .join("Quick Launch")
                .join("User Pinned")
                .join("TaskBar");

            if let Ok(entries) = fs::read_dir(&taskbar_dir) {
                let mut lnk_paths: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|de| de.path()))
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("lnk"))
                                .unwrap_or(false)
                    })
                    .collect();
                lnk_paths.sort_by_key(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.to_ascii_lowercase())
                        .unwrap_or_default()
                });

                for lnk in lnk_paths {
                    if let Some(app) = resolve_lnk_to_pinned(&lnk) {
                        if is_self_pinned_target(&app.name, &app.target_path, &app.resolved_exe) {
                            continue;
                        }
                        if !pins.iter().any(|p: &PinnedDockApp| {
                            p.target_path.eq_ignore_ascii_case(&app.target_path)
                                && p.args.eq_ignore_ascii_case(&app.args)
                        }) {
                            pins.push(app);
                        }
                    }
                }
            }
        }
    }

    if pins.is_empty() {
        pins = build_portable_fallback_pins();
    }
    pins
}

pub(super) fn build_portable_fallback_pins() -> Vec<PinnedDockApp> {
    let mut out = Vec::new();
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_default();

    if !sys_root.is_empty() {
        let explorer = PathBuf::from(&sys_root).join("explorer.exe");
        if explorer.exists() {
            let p = explorer.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "File Explorer".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(pf) = std::env::var(env_key) {
            let edge = PathBuf::from(pf)
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe");
            if edge.exists() {
                let p = edge.to_string_lossy().to_string();
                out.push(PinnedDockApp {
                    name: "Microsoft Edge".to_string(),
                    resolved_exe: normalize_exe_key(&p),
                    target_path: p.clone(),
                    args: String::new(),
                    icon_path: p,
                    icon_index: 0,
                });
                break;
            }
        }
    }

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if wt.exists() {
            let p = wt.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "Terminal".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    if !sys_root.is_empty() {
        let notepad = PathBuf::from(&sys_root)
            .join("System32")
            .join("notepad.exe");
        if notepad.exists() {
            let p = notepad.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "Notepad".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    out.push(PinnedDockApp {
        name: "Settings".to_string(),
        target_path: "ms-settings:".to_string(),
        resolved_exe: "systemsettings.exe".to_string(),
        args: String::new(),
        icon_path: String::new(),
        icon_index: 0,
    });
    out
}

pub(super) fn resolve_lnk_to_pinned(lnk_path: &Path) -> Option<PinnedDockApp> {
    let lnk_str = sanitize_single_line(&lnk_path.to_string_lossy());
    if lnk_str.is_empty() || !lnk_path.exists() {
        return None;
    }
    let name = lnk_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_single_line)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "App".to_string());

    let mut target = String::new();
    let mut args = String::new();
    let mut icon_path = String::new();
    let mut icon_index = 0i32;
    let mut lnk_aumid = String::new();

    unsafe {
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        {
            if let Ok(pf) = link.cast::<IPersistFile>() {
                let wide = to_wide_null(&lnk_str);
                if pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_ok() {
                    let mut buf = vec![0u16; 520];
                    if link.GetPath(&mut buf, null_mut(), 0).is_ok() {
                        target = expand_env_vars(&from_wide_null(&buf));
                    }
                    let mut abuf = vec![0u16; 520];
                    if link.GetArguments(&mut abuf).is_ok() {
                        args = sanitize_single_line(&from_wide_null(&abuf));
                    }
                    let mut ibuf = vec![0u16; 520];
                    let mut iidx = 0i32;
                    if link.GetIconLocation(&mut ibuf, &mut iidx).is_ok() {
                        let raw_icon = expand_env_vars(&from_wide_null(&ibuf));
                        if !raw_icon.is_empty() && Path::new(&raw_icon).exists() {
                            icon_path = raw_icon;
                            icon_index = iidx;
                        }
                    }
                    if target.is_empty() {
                        if let Ok(ps) = link.cast::<IPropertyStore>() {
                            if let Ok(val) = ps.GetValue(&PKEY_APP_USER_MODEL_ID) {
                                let raw_aumid = sanitize_single_line(&val.to_string());
                                if raw_aumid.contains('!') {
                                    lnk_aumid = raw_aumid;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut resolved_exe = if !target.is_empty() && Path::new(&target).exists() {
        normalize_exe_key(&target)
    } else {
        String::new()
    };

    let (final_target, final_icon) = if !resolved_exe.is_empty() {
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            target.clone()
        };
        (target, icon)
    } else if !lnk_aumid.is_empty() {
        let normalized = normalize_apps_folder_target(&lnk_aumid);
        resolved_exe = infer_uwp_exe_hint(&name, &normalized);
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            normalized.clone()
        };
        (normalized, icon)
    } else {
        if file_stem_lower(&icon_path) == "explorer" {
            resolved_exe = normalize_exe_key(&icon_path);
        }
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            lnk_str.clone()
        };
        (lnk_str, icon)
    };

    Some(PinnedDockApp {
        name,
        target_path: final_target,
        resolved_exe,
        args,
        icon_path: final_icon,
        icon_index,
    })
}
