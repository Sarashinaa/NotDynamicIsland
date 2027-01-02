//! Shared zero-dependency structural JSON scanner, escaper, and unescaper.
//! Supports quote-aware brace/bracket balancing, full JSON escape decoding including UTF-16
//! surrogate pairs, and depth-1 entry iteration to prevent nested key shadowing.

pub fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

/// Escapes a string for safe embedding inside JSON double quotes.
pub fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            other => out.push(other),
        }
    }
    out
}

/// Parses a JSON string starting at byte index `start` (which must point to `"`).
/// Returns `(decoded_string, byte_index_after_closing_quote)`.
pub fn parse_json_string_at(s: &str, start: usize) -> Option<(String, usize)> {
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
                                            i += 7;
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

/// Returns the byte index right after the closing quote of a JSON string starting at `start`.
pub fn skip_json_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// Returns the byte index right after any JSON value starting at or after `start`.
pub fn skip_json_value(s: &str, start: usize) -> Option<usize> {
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
                && !matches!(
                    bytes[idx],
                    b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'
                )
            {
                idx += 1;
            }
            if idx == i { None } else { Some(idx) }
        }
    }
}

/// Iterates top-level (depth-1) entries of a JSON object slice.
/// Callback returns `false` to stop early.
pub fn iter_object_entries<'a>(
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

/// Splits a JSON array slice into its direct element slices.
pub fn iter_array_elements(arr_src: &str) -> Option<Vec<&str>> {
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

/// Parses a standalone JSON string value (including surrounding quotes).
pub fn parse_json_string_value(val_src: &str) -> Option<String> {
    let trimmed = val_src.trim();
    let (s, end) = parse_json_string_at(trimmed, 0)?;
    if end == trimmed.len() { Some(s) } else { None }
}

/// Extracts the raw JSON value slice for a top-level key inside an object.
pub fn get_object_field<'a>(obj_src: &'a str, target_key: &str) -> Option<&'a str> {
    let mut found = None;
    iter_object_entries(obj_src, |k, v| {
        if k == target_key {
            found = Some(v);
            false
        } else {
            true
        }
    });
    found
}

/// Extracts a decoded top-level string field from a JSON object.
pub fn extract_string_field(obj_src: &str, key: &str) -> Option<String> {
    parse_json_string_value(get_object_field(obj_src, key)?)
}

/// Extracts a top-level boolean field from a JSON object.
pub fn extract_bool_field(obj_src: &str, key: &str) -> Option<bool> {
    match get_object_field(obj_src, key)?.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Extracts a top-level `f64` numeric field from a JSON object.
#[cfg(test)]
pub fn extract_f64_field(obj_src: &str, key: &str) -> Option<f64> {
    get_object_field(obj_src, key)?.trim().parse::<f64>().ok()
}

/// Extracts a top-level `i64` integer field from a JSON object.
pub fn extract_i64_field(obj_src: &str, key: &str) -> Option<i64> {
    get_object_field(obj_src, key)?.trim().parse::<i64>().ok()
}

/// Extracts a top-level object slice `{...}` for `key`.
pub fn extract_object_slice<'a>(obj_src: &'a str, key: &str) -> Option<&'a str> {
    let v = get_object_field(obj_src, key)?.trim();
    if v.starts_with('{') && v.ends_with('}') {
        Some(v)
    } else {
        None
    }
}

/// Extracts direct object elements from a top-level array field.
pub fn extract_array_objects(obj_src: &str, key: &str) -> Vec<String> {
    let Some(arr) = get_object_field(obj_src, key) else {
        return Vec::new();
    };
    iter_array_elements(arr)
        .unwrap_or_default()
        .into_iter()
        .filter(|el| el.trim_start().starts_with('{'))
        .map(|el| el.trim().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_and_parse_roundtrip() {
        let original = "hello \"world\" \\\n\tline2\x07";
        let escaped = escape_json_str(original);
        let parsed = parse_json_string_value(&format!("\"{escaped}\"")).unwrap();
        assert_eq!(parsed, original);
    }

    #[test]
    fn test_surrogate_pair_decode() {
        let parsed = parse_json_string_value(r#""\uD83D\uDE00 ok""#).unwrap();
        assert_eq!(parsed, "\u{1F600} ok");
    }

    #[test]
    fn test_depth1_prevents_key_shadowing() {
        let json = r#"{"daily_units":{"temperature_2m":"°C"},"daily":{"temperature_2m_max":[31.5]},"current":{"temperature_2m":28.4}}"#;
        let current = extract_object_slice(json, "current").unwrap();
        assert_eq!(extract_f64_field(current, "temperature_2m"), Some(28.4));
        assert_eq!(extract_f64_field(current, "temperature_2m_max"), None);
        assert_eq!(extract_string_field(json, "temperature_2m"), None);
    }
}
