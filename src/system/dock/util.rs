//! Process identity, environment expansion, and JSON helpers for Dock.
use super::*;
// =========================================================================
// Helpers: Process Path, Env Expansion, Strings, and Depth-Aware JSON Scanner
// =========================================================================

pub(super) fn query_process_identity(pid: u32) -> (Option<String>, String) {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, String::new());
        };
        let mut buf = vec![0u16; 520];
        let mut len = buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
            && len > 0
        {
            Some(sanitize_single_line(&String::from_utf16_lossy(
                &buf[..len as usize],
            )))
        } else {
            None
        };

        let mut aumid_buf = [0u16; 260];
        let mut aumid_len = aumid_buf.len() as u32;
        let aumid_rc = GetApplicationUserModelId(handle, &mut aumid_len, aumid_buf.as_mut_ptr());
        let proc_aumid = if aumid_rc == 0 && aumid_len > 1 {
            let slice_end = (aumid_len as usize - 1).min(aumid_buf.len());
            sanitize_single_line(&from_wide_null(&aumid_buf[..slice_end]))
        } else {
            String::new()
        };

        let _ = CloseHandle(handle);
        (exe_path, proc_aumid)
    }
}

pub(super) fn friendly_name_from_exe(exe_path: &str, title: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match stem.as_str() {
        "msedge" => "Microsoft Edge".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "firefox" => "Firefox".to_string(),
        "explorer" => "File Explorer".to_string(),
        "windowsterminal" | "wt" => "Terminal".to_string(),
        "code" => "VS Code".to_string(),
        "systemsettings" => "Settings".to_string(),
        "notepad" => "Notepad".to_string(),
        "spotify" => "Spotify".to_string(),
        "discord" => "Discord".to_string(),
        _ if !stem.is_empty() && stem != "applicationframehost" => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                None => title.to_string(),
            }
        }
        _ => title.split(" - ").last().unwrap_or(title).to_string(),
    }
}

pub(super) fn normalize_exe_key(path: &str) -> String {
    sanitize_single_line(path)
        .replace('/', "\\")
        .to_ascii_lowercase()
}

pub(super) fn file_stem_lower(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub(super) fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let var: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if let Ok(val) = std::env::var(&var) {
                    out.push_str(&val);
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    sanitize_single_line(&out)
}

pub(super) fn sanitize_single_line(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

pub(super) fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(super) fn from_wide_null(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub(super) fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            other => out.push(other),
        }
    }
    out
}

pub(super) fn unescape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Finds a key specifically at object depth 1 inside a JSON object string (ignoring nested keys).
pub(super) fn find_depth1_key_value_start(json: &str, key: &str) -> Option<usize> {
    let bytes = json.as_bytes();
    let mut depth_brace = 0usize;
    let mut depth_bracket = 0usize;
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                let str_start = i + 1;
                i += 1;
                let mut k_esc = false;
                while i < bytes.len() {
                    let kb = bytes[i];
                    if k_esc {
                        k_esc = false;
                    } else if kb == b'\\' {
                        k_esc = true;
                    } else if kb == b'"' {
                        break;
                    }
                    i += 1;
                }
                let str_end = i;
                if depth_brace == 1 && depth_bracket == 0 && &json[str_start..str_end] == key {
                    let mut j = str_end + 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b':' {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        return Some(j);
                    }
                }
            }
            b'{' => depth_brace += 1,
            b'}' => depth_brace = depth_brace.saturating_sub(1),
            b'[' => depth_bracket += 1,
            b']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) fn extract_top_level_bool(json: &str, key: &str) -> Option<bool> {
    let start = find_depth1_key_value_start(json, key)?;
    let rest = &json[start..];
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub(super) fn extract_top_level_i32(json: &str, key: &str) -> Option<i32> {
    let start = find_depth1_key_value_start(json, key)?;
    let rest = &json[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub(super) fn extract_top_level_array_objects(json: &str, key: &str) -> Vec<String> {
    let Some(start) = find_depth1_key_value_start(json, key) else {
        return Vec::new();
    };
    let bytes = json.as_bytes();
    if start >= bytes.len() || bytes[start] != b'[' {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut i = start + 1;
    let mut in_str = false;
    let mut esc = false;
    let mut obj_depth = 0usize;
    let mut obj_start = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if obj_depth == 0 {
                    obj_start = i;
                }
                obj_depth += 1;
            }
            b'}' => {
                if obj_depth > 0 {
                    obj_depth -= 1;
                    if obj_depth == 0 {
                        out.push(json[obj_start..=i].to_string());
                    }
                }
            }
            b']' if obj_depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    out
}

pub(super) fn extract_object_string(obj: &str, key: &str) -> Option<String> {
    let start = find_depth1_key_value_start(obj, key)?;
    let bytes = obj.as_bytes();
    if start >= bytes.len() || bytes[start] != b'"' {
        return None;
    }
    let mut i = start + 1;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if esc {
            esc = false;
        } else if b == b'\\' {
            esc = true;
        } else if b == b'"' {
            return Some(unescape_json_str(&obj[start + 1..i]));
        }
        i += 1;
    }
    None
}

pub(super) fn extract_object_i32(obj: &str, key: &str) -> Option<i32> {
    extract_top_level_i32(obj, key)
}
