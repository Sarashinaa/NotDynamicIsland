//! Dock configuration persistence, schema migration, and JSON serialization.
use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedDockApp {
    pub name: String,
    pub target_path: String,
    pub resolved_exe: String,
    pub args: String,
    pub icon_path: String,
    pub icon_index: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockConfig {
    pub schema_version: u32,
    pub enabled: bool,
    pub show_system_tray: bool,
    pub tray_use_24h: bool,
    pub smart_autohide: bool,
    pub magnification: bool,
    pub show_in_screenshots: bool,
    pub icon_size_px: u32,
    pub pinned_apps: Vec<PinnedDockApp>,
    pub(super) config_path: PathBuf,
    pub(super) loaded_from_disk: bool,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_DOCK_SCHEMA_VERSION,
            enabled: false, // Disabled by default on fresh install
            show_system_tray: true,
            tray_use_24h: false,
            smart_autohide: true,
            magnification: true,
            show_in_screenshots: true,
            icon_size_px: DEFAULT_ICON_SIZE_PX,
            pinned_apps: Vec::new(),
            config_path: resolve_dock_config_path(),
            loaded_from_disk: false,
        }
    }
}

pub fn resolve_dock_config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .or_else(|_| std::env::var("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_else(|| PathBuf::from("."))
        });
    base.join("NotDynamicIsland").join("dock_config.json")
}

impl DockConfig {
    pub fn load() -> Self {
        Self::load_from_path(resolve_dock_config_path())
    }

    pub fn load_from_path(path: PathBuf) -> Self {
        if let Ok(raw) = fs::read_to_string(&path) {
            let mut cfg = Self::parse_json(&raw);
            cfg.config_path = path;
            cfg.loaded_from_disk = true;
            if cfg.schema_version < CURRENT_DOCK_SCHEMA_VERSION {
                cfg.schema_version = CURRENT_DOCK_SCHEMA_VERSION;
                if cfg.enabled || !cfg.pinned_apps.is_empty() {
                    let imported = import_windows_taskbar_pins();
                    if !imported.is_empty() {
                        cfg.pinned_apps = imported;
                    }
                    cfg.save();
                }
            }
            return cfg;
        }
        Self {
            config_path: path,
            ..Self::default()
        }
    }

    pub fn ensure_default_pins_if_needed(&mut self) -> bool {
        if !self.loaded_from_disk && self.pinned_apps.is_empty() {
            self.pinned_apps = import_windows_taskbar_pins();
            self.loaded_from_disk = true;
            self.save();
            return true;
        }
        false
    }

    pub fn reimport_windows_pins(&mut self) {
        let imported = import_windows_taskbar_pins();
        if !imported.is_empty() {
            self.pinned_apps = imported;
            self.save();
        }
    }

    pub fn save(&self) {
        if let Some(parent) = self.config_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&self.config_path, self.serialize_json());
    }

    pub fn add_pinned_path(&mut self, path: &Path) -> bool {
        let app = if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            resolve_lnk_to_pinned(path)
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "exe" | "bat" | "cmd" | "url" | "appref-ms") {
                return false;
            }
            let target = sanitize_single_line(&path.to_string_lossy());
            if target.is_empty() {
                return false;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "App".to_string());
            Some(PinnedDockApp {
                name,
                resolved_exe: normalize_exe_key(&target),
                target_path: target.clone(),
                args: String::new(),
                icon_path: target,
                icon_index: 0,
            })
        };

        let Some(app) = app else {
            return false;
        };

        if self.is_already_pinned(&app) {
            return false;
        }
        self.pinned_apps.push(app);
        self.save();
        true
    }

    pub fn add_pinned_app_from_running(&mut self, exe_path: &str, title: &str) -> bool {
        let clean_exe = sanitize_single_line(exe_path);
        if clean_exe.is_empty() {
            return false;
        }
        let lower = clean_exe.to_ascii_lowercase();
        let is_shell_target =
            lower.starts_with("shell:appsfolder\\") || lower.starts_with("ms-settings:");
        if !is_shell_target && !Path::new(&clean_exe).exists() {
            return false;
        }
        let app = if is_shell_target {
            let name = sanitize_single_line(title);
            let name = if name.is_empty() {
                "App".to_string()
            } else {
                name
            };
            let resolved_exe = infer_uwp_exe_hint(&name, &clean_exe);
            PinnedDockApp {
                name,
                resolved_exe,
                target_path: clean_exe.clone(),
                args: String::new(),
                icon_path: clean_exe,
                icon_index: 0,
            }
        } else {
            let friendly = friendly_name_from_exe(&clean_exe, title);
            PinnedDockApp {
                name: friendly,
                resolved_exe: normalize_exe_key(&clean_exe),
                target_path: clean_exe.clone(),
                args: String::new(),
                icon_path: clean_exe,
                icon_index: 0,
            }
        };
        if self.is_already_pinned(&app) {
            return false;
        }
        self.pinned_apps.push(app);
        self.save();
        true
    }

    pub fn unpin_app(&mut self, index: usize) -> bool {
        if index < self.pinned_apps.len() {
            self.pinned_apps.remove(index);
            self.save();
            true
        } else {
            false
        }
    }

    pub fn swap_pinned_in_memory(&mut self, a: usize, b: usize) -> bool {
        if a < self.pinned_apps.len() && b < self.pinned_apps.len() && a != b {
            self.pinned_apps.swap(a, b);
            true
        } else {
            false
        }
    }

    pub(super) fn is_already_pinned(&self, candidate: &PinnedDockApp) -> bool {
        let cand_target = candidate.target_path.to_ascii_lowercase();
        let cand_args = candidate.args.to_ascii_lowercase();
        let cand_exe = candidate.resolved_exe.to_ascii_lowercase();
        self.pinned_apps.iter().any(|existing| {
            let same_target = existing.target_path.to_ascii_lowercase() == cand_target
                && existing.args.to_ascii_lowercase() == cand_args;
            let same_exe_no_args = !cand_exe.is_empty()
                && existing.resolved_exe.to_ascii_lowercase() == cand_exe
                && existing.args.is_empty()
                && cand_args.is_empty();
            same_target || same_exe_no_args
        })
    }

    pub fn serialize_json(&self) -> String {
        let mut out = String::from("{\n");
        out.push_str(&format!(
            "  \"schema_version\": {},\n",
            CURRENT_DOCK_SCHEMA_VERSION
        ));
        out.push_str(&format!("  \"enabled\": {},\n", self.enabled));
        out.push_str(&format!(
            "  \"show_system_tray\": {},\n",
            self.show_system_tray
        ));
        out.push_str(&format!("  \"tray_use_24h\": {},\n", self.tray_use_24h));
        out.push_str(&format!("  \"smart_autohide\": {},\n", self.smart_autohide));
        out.push_str(&format!("  \"magnification\": {},\n", self.magnification));
        out.push_str(&format!(
            "  \"show_in_screenshots\": {},\n",
            self.show_in_screenshots
        ));
        out.push_str(&format!("  \"icon_size_px\": {},\n", self.icon_size_px));
        out.push_str("  \"pinned_apps\": [");
        for (i, app) in self.pinned_apps.iter().enumerate() {
            if i == 0 {
                out.push('\n');
            }
            out.push_str("    {\n");
            out.push_str(&format!(
                "      \"name\": \"{}\",\n",
                escape_json_str(&app.name)
            ));
            out.push_str(&format!(
                "      \"target_path\": \"{}\",\n",
                escape_json_str(&app.target_path)
            ));
            out.push_str(&format!(
                "      \"resolved_exe\": \"{}\",\n",
                escape_json_str(&app.resolved_exe)
            ));
            out.push_str(&format!(
                "      \"args\": \"{}\",\n",
                escape_json_str(&app.args)
            ));
            out.push_str(&format!(
                "      \"icon_path\": \"{}\",\n",
                escape_json_str(&app.icon_path)
            ));
            out.push_str(&format!("      \"icon_index\": {}\n", app.icon_index));
            if i + 1 < self.pinned_apps.len() {
                out.push_str("    },\n");
            } else {
                out.push_str("    }\n  ");
            }
        }
        out.push_str("]\n}\n");
        out
    }

    pub fn parse_json(raw: &str) -> Self {
        let mut cfg = Self {
            schema_version: extract_top_level_i32(raw, "schema_version")
                .map(|v| v.max(1) as u32)
                .unwrap_or(1),
            ..Default::default()
        };
        if let Some(v) = extract_top_level_bool(raw, "enabled") {
            cfg.enabled = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "show_system_tray") {
            cfg.show_system_tray = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "tray_use_24h") {
            cfg.tray_use_24h = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "smart_autohide") {
            cfg.smart_autohide = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "magnification") {
            cfg.magnification = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "show_in_screenshots") {
            cfg.show_in_screenshots = v;
        }
        if let Some(v) = extract_top_level_i32(raw, "icon_size_px") {
            cfg.icon_size_px = v.clamp(32, 56) as u32;
        }
        for obj in extract_top_level_array_objects(raw, "pinned_apps") {
            let name = extract_object_string(&obj, "name").unwrap_or_default();
            let target_path = extract_object_string(&obj, "target_path").unwrap_or_default();
            let resolved_exe = extract_object_string(&obj, "resolved_exe")
                .unwrap_or_else(|| normalize_exe_key(&target_path));
            let args = extract_object_string(&obj, "args").unwrap_or_default();
            let icon_path =
                extract_object_string(&obj, "icon_path").unwrap_or_else(|| target_path.clone());
            let icon_index = extract_object_i32(&obj, "icon_index").unwrap_or(0);
            if !target_path.is_empty() {
                cfg.pinned_apps.push(PinnedDockApp {
                    name: if name.is_empty() {
                        "App".to_string()
                    } else {
                        name
                    },
                    target_path,
                    resolved_exe,
                    args,
                    icon_path,
                    icon_index,
                });
            }
        }
        cfg
    }
}
