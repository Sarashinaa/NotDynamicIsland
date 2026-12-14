//! Synced Lyrics Fetcher & Synchronizer
//! Uses LRCLIB (open lyrics database) via WinHTTP API
//! Matches lyrics.png in follow_this_design

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
};
use crate::system::romaji::{contains_cjk_or_hangul, fetch_google_romaji_all, offline_romanize};

#[derive(Clone, Debug, Default)]
pub struct SyncedLyrics {
    #[allow(dead_code)]
    pub track_title: String,
    pub lines: Vec<(f32, String)>, // (timestamp in seconds, lyric line text)
    pub romaji_lines: Vec<(f32, String)>, // (timestamp in seconds, romanized text)
    pub has_cjk: bool,
}

/// Compensates typical Windows GSMTC + WASAPI audio pipeline buffer lead (~0.40s)
/// so synced lyrics highlight in lockstep with audible vocals.
pub const LYRIC_TIMING_OFFSET_SECS: f32 = -0.40;

impl SyncedLyrics {
    /// Returns true if romanized lyrics are available for Japanese or Korean songs
    pub fn has_romaji(&self) -> bool {
        self.has_cjk && !self.romaji_lines.is_empty()
    }
    /// Returns the active index in `lines` based on current high-resolution playback time.
    pub fn get_active_index(&self, position_secs: f32) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let effective_time = (position_secs + LYRIC_TIMING_OFFSET_SECS).max(0.0);
        let mut active_idx = 0;
        for (i, (t, _)) in self.lines.iter().enumerate() {
            if *t <= effective_time {
                active_idx = i;
            } else {
                break;
            }
        }
        active_idx
    }

    /// Returns (previous_line, current_active_line, next_line)
    #[allow(dead_code)]
    pub fn get_current_lines(&self, position_secs: f32) -> (String, String, String) {
        if self.lines.is_empty() {
            return (
                String::new(),
                "♪ Enjoying the music ♪".to_string(),
                String::new(),
            );
        }

        let active_idx = self.get_active_index(position_secs);

        let prev = if active_idx > 0 {
            self.lines[active_idx - 1].1.clone()
        } else {
            String::new()
        };

        let curr = self.lines[active_idx].1.clone();

        let next = if active_idx + 1 < self.lines.len() {
            self.lines[active_idx + 1].1.clone()
        } else {
            String::new()
        };

        (prev, curr, next)
    }
}

pub struct LyricsManager {
    current: Arc<Mutex<Arc<SyncedLyrics>>>,
    last_fetched_key: Arc<Mutex<String>>,
    version: Arc<AtomicU64>,
}

impl LyricsManager {
    pub fn new() -> Self {
        Self {
            current: Arc::new(Mutex::new(Arc::new(SyncedLyrics::default()))),
            last_fetched_key: Arc::new(Mutex::new(String::new())),
            version: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn get_lyrics_arc(&self) -> (u64, Arc<SyncedLyrics>) {
        let ver = self.version.load(Ordering::Acquire);
        let arc = self
            .current
            .lock()
            .map(|l| Arc::clone(&*l))
            .unwrap_or_else(|_| Arc::new(SyncedLyrics::default()));
        (ver, arc)
    }

    pub fn get_lyrics(&self) -> SyncedLyrics {
        (*self.get_lyrics_arc().1).clone()
    }

    /// Lightweight query used by the resting pill: only clones the active single line when index or lyrics version changes.
    pub fn get_active_line_if_changed(
        &self,
        position_secs: f32,
        show_romaji: bool,
        last_version: u64,
        last_idx: Option<usize>,
    ) -> Option<(u64, Option<(usize, String)>)> {
        let cur_ver = self.version.load(Ordering::Acquire);
        let Ok(guard) = self.current.lock() else {
            return None;
        };
        if guard.lines.is_empty() {
            if last_version != cur_ver || last_idx.is_some() {
                return Some((cur_ver, None));
            }
            return None;
        }
        let idx = guard.get_active_index(position_secs);
        if cur_ver != last_version || last_idx != Some(idx) {
            let active_list = if show_romaji && guard.has_romaji() {
                &guard.romaji_lines
            } else {
                &guard.lines
            };
            let text = active_list
                .get(idx)
                .map(|(_, s)| s.trim().to_string())
                .unwrap_or_default();
            return Some((cur_ver, Some((idx, text))));
        }
        None
    }

    pub fn fetch_for_track(&self, title: &str, artist: &str) {
        let title_clean = title.trim().to_string();
        let artist_clean = artist.trim().to_string();

        if title_clean.is_empty() {
            return;
        }

        let track_key = format!("{}||{}", title_clean, artist_clean);
        let generation;
        {
            let mut last = self.last_fetched_key.lock().unwrap();
            if *last == track_key {
                return; // already fetching/fetched
            }
            *last = track_key.clone();
            // Clear stale lyrics immediately so the previous track's lines never bleed onto a new song
            if let Ok(mut lock) = self.current.lock() {
                *lock = Arc::new(SyncedLyrics {
                    track_title: title_clean.clone(),
                    ..Default::default()
                });
            }
            generation = self.version.fetch_add(1, Ordering::AcqRel) + 1;
        }

        // 1. Instant Cache Hit: check if lyrics (and romaji) are already cached on disk
        if let Some(cached) = load_lyrics_from_disk(&title_clean, &artist_clean) {
            if !cached.has_cjk || (!cached.romaji_lines.is_empty() && cached.romaji_lines.len() == cached.lines.len()) {
                if let Ok(mut lock) = self.current.lock() {
                    *lock = Arc::new(cached);
                }
                self.version.fetch_add(1, Ordering::AcqRel);
                return;
            }
        }

        let current_arc = self.current.clone();
        let key_arc = self.last_fetched_key.clone();
        let ver_arc = self.version.clone();
        let _ = generation;

        thread::spawn(move || {
            let mut lyrics = fetch_lrclib_lyrics(&title_clean, &artist_clean);
            let still_current = key_arc.lock().map(|k| *k == track_key).unwrap_or(true);
            if !still_current {
                return;
            }

            let has_cjk = lyrics.lines.iter().any(|(_, text)| contains_cjk_or_hangul(text));
            lyrics.has_cjk = has_cjk;

            if has_cjk {
                // Generate immediate offline romaji so button & lyrics are available instantly
                lyrics.romaji_lines = lyrics
                    .lines
                    .iter()
                    .map(|(t, text)| (*t, offline_romanize(text)))
                    .collect();
            }

            if let Ok(mut lock) = current_arc.lock() {
                *lock = Arc::new(lyrics.clone());
            }
            ver_arc.fetch_add(1, Ordering::AcqRel);

            // In background, enrich with context-aware Google Translate transliteration for Kanji/Hangul
            if has_cjk && !lyrics.lines.is_empty() {
                let raw_lines: Vec<String> = lyrics.lines.iter().map(|(_, t)| t.clone()).collect();
                let enriched = fetch_google_romaji_all(&raw_lines);
                let still_current_after = key_arc.lock().map(|k| *k == track_key).unwrap_or(true);
                if still_current_after && enriched.len() == lyrics.lines.len() {
                    let mut updated_romaji = Vec::with_capacity(lyrics.lines.len());
                    for (i, (t, _)) in lyrics.lines.iter().enumerate() {
                        let text = if !enriched[i].trim().is_empty() {
                            enriched[i].clone()
                        } else {
                            lyrics.romaji_lines[i].1.clone()
                        };
                        updated_romaji.push((*t, text));
                    }
                    lyrics.romaji_lines = updated_romaji;
                    if let Ok(mut lock) = current_arc.lock() {
                        *lock = Arc::new(lyrics.clone());
                    }
                    ver_arc.fetch_add(1, Ordering::AcqRel);
                    save_lyrics_to_disk(&title_clean, &artist_clean, &lyrics);
                }
            } else if !lyrics.lines.is_empty() {
                save_lyrics_to_disk(&title_clean, &artist_clean, &lyrics);
            }
        });
    }
}

fn get_cache_file_path(title: &str, artist: &str) -> Option<std::path::PathBuf> {
    let app_data = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let cache_dir = app_data.join("NotDynamicIsland").join("lyrics_cache");
    let _ = std::fs::create_dir_all(&cache_dir);

    let clean_artist = artist.trim();
    let clean_title = title.trim();
    let mut safe_name = String::with_capacity(clean_artist.len() + clean_title.len() + 1);
    for c in format!("{}_{}", clean_artist, clean_title).chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            safe_name.push(c);
        } else if !safe_name.ends_with('_') {
            safe_name.push('_');
        }
    }
    let truncated: String = safe_name.chars().take(80).collect();
    let trimmed = truncated.trim_matches('_');
    if trimmed.is_empty() {
        return None;
    }
    Some(cache_dir.join(format!("{}.txt", trimmed)))
}

fn load_lyrics_from_disk(title: &str, artist: &str) -> Option<SyncedLyrics> {
    let path = get_cache_file_path(title, artist)?;
    let content = std::fs::read_to_string(path).ok()?;
    let mut lines = Vec::new();
    let mut romaji_lines = Vec::new();
    let mut has_cjk = false;

    for line in content.lines() {
        if let Some(val) = line.strip_prefix("HAS_CJK=") {
            has_cjk = val.trim() == "1";
        } else if let Some(val) = line.strip_prefix("LINE=") {
            // format: timestamp|original|romaji
            let parts: Vec<&str> = val.splitn(3, '|').collect();
            if parts.len() >= 2 {
                if let Ok(t) = parts[0].parse::<f32>() {
                    let orig = parts[1].to_string();
                    let ro = if parts.len() == 3 && !parts[2].is_empty() {
                        parts[2].to_string()
                    } else {
                        orig.clone()
                    };
                    lines.push((t, orig));
                    romaji_lines.push((t, ro));
                }
            }
        }
    }

    if lines.is_empty() {
        return None;
    }

    Some(SyncedLyrics {
        track_title: title.to_string(),
        lines,
        romaji_lines,
        has_cjk,
    })
}

fn save_lyrics_to_disk(title: &str, artist: &str, lyrics: &SyncedLyrics) {
    if lyrics.lines.is_empty() {
        return;
    }
    let Some(path) = get_cache_file_path(title, artist) else {
        return;
    };
    let mut content = String::with_capacity(lyrics.lines.len() * 64);
    content.push_str(&format!("TITLE={}\n", title));
    content.push_str(&format!("HAS_CJK={}\n", if lyrics.has_cjk { "1" } else { "0" }));
    for (i, (t, orig)) in lyrics.lines.iter().enumerate() {
        let ro = if i < lyrics.romaji_lines.len() {
            &lyrics.romaji_lines[i].1
        } else {
            orig
        };
        content.push_str(&format!("LINE={:.2}|{}|{}\n", t, orig, ro));
    }
    let _ = std::fs::write(path, content);
}

fn http_get_lrclib(path_str: &str) -> Option<String> {
    let mut path_wide: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = None;
    unsafe {
        let session = WinHttpOpen(
            w!("NotDynamicIsland/1.0"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            None,
            None,
            0,
        );
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 10000, 10000);

        let connect = WinHttpConnect(session, w!("lrclib.net"), 443, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return None;
        }

        let request = WinHttpOpenRequest(
            connect,
            w!("GET"),
            PCWSTR(path_wide.as_mut_ptr()),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );

        if !request.is_null() {
            let sent = WinHttpSendRequest(request, None, None, 0, 0, 0);
            if sent.is_ok() {
                let rec = WinHttpReceiveResponse(request, std::ptr::null_mut());
                if rec.is_ok() {
                    const MAX_LYRICS_BYTES: usize = 512 * 1024;
                    let mut body = Vec::new();
                    let mut buf = [0u8; 4096];
                    let mut read_bytes = 0u32;
                    while WinHttpReadData(
                        request,
                        buf.as_mut_ptr() as *mut _,
                        buf.len() as u32,
                        &mut read_bytes,
                    )
                    .is_ok()
                        && read_bytes > 0
                    {
                        let remaining = MAX_LYRICS_BYTES.saturating_sub(body.len());
                        if remaining == 0 {
                            break;
                        }
                        let take = (read_bytes as usize).min(remaining);
                        body.extend_from_slice(&buf[..take]);
                    }
                    if let Ok(s) = String::from_utf8(body) {
                        out = Some(s);
                    }
                }
            }
            let _ = WinHttpCloseHandle(request);
        }
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
    }
    out
}

fn strip_bracketed_noise(input: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        if ch == open {
            if let Some(rel_end) = input[i + ch.len_utf8()..].find(close) {
                let inner = &input[i + ch.len_utf8()..i + ch.len_utf8() + rel_end];
                let lower = inner.to_ascii_lowercase();
                let is_noise = [
                    "official",
                    "video",
                    "audio",
                    "lyric",
                    "mv",
                    "m/v",
                    "hd",
                    "4k",
                    "visualizer",
                    "visualiser",
                    "live",
                    "feat.",
                    "ft.",
                    "feat ",
                    "ft ",
                    "explicit",
                ]
                .iter()
                .any(|kw| lower.contains(kw));
                if is_noise {
                    i += ch.len_utf8() + rel_end + close.len_utf8();
                    continue;
                }
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn clean_lyrics_query(title: &str, artist: &str) -> (String, String) {
    let mut t = strip_bracketed_noise(title, '(', ')');
    t = strip_bracketed_noise(&t, '[', ']');
    t = strip_bracketed_noise(&t, '【', '】');
    if let Some(idx) = t.find('|') {
        t = t[..idx].to_string();
    }
    let mut t_clean = t.split_whitespace().collect::<Vec<_>>().join(" ");
    for marker in [" - official", " official mv", " official video", " official audio"] {
        if let Some(idx) = t_clean.to_ascii_lowercase().find(marker) {
            t_clean.truncate(idx);
            t_clean = t_clean.trim().to_string();
        }
    }

    let mut a_clean = artist.trim().to_string();
    if let Some(stripped) = a_clean.strip_suffix(" - Topic") {
        a_clean = stripped.trim().to_string();
    }
    let a_lower = a_clean.to_ascii_lowercase();
    if matches!(
        a_lower.as_str(),
        "" | "youtube" | "youtube music" | "spotify" | "soundcloud" | "unknown" | "-"
    ) {
        a_clean.clear();
    } else if a_lower.ends_with("vevo") && a_clean.len() > 4 {
        let candidate = a_clean[..a_clean.len() - 4].trim().to_string();
        if !candidate.is_empty() {
            a_clean = candidate;
        }
    }

    if a_clean.is_empty() {
        if let Some((left, right)) = t_clean.split_once(" - ") {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                a_clean = l.to_string();
                t_clean = r.to_string();
            }
        }
    }

    (t_clean.trim().to_string(), a_clean.trim().to_string())
}

fn fetch_lrclib_lyrics(title: &str, artist: &str) -> SyncedLyrics {
    let mut result = SyncedLyrics {
        track_title: title.to_string(),
        lines: Vec::new(),
        romaji_lines: Vec::new(),
        has_cjk: false,
    };

    let (c_title, c_artist) = clean_lyrics_query(title, artist);
    let q_title = if c_title.is_empty() { title } else { c_title.as_str() };
    let enc_title = url_encode(q_title);
    let enc_artist = url_encode(&c_artist);

    if !c_artist.is_empty() {
        let get_path = format!("/api/get?track_name={}&artist_name={}", enc_title, enc_artist);
        if let Some(json_str) = http_get_lrclib(&get_path) {
            result.lines = parse_lrc_json(&json_str);
        }
    }
    if result.lines.is_empty() {
        let search_path = if c_artist.is_empty() {
            format!("/api/search?track_name={}", enc_title)
        } else {
            format!(
                "/api/search?track_name={}&artist_name={}",
                enc_title, enc_artist
            )
        };
        if let Some(json_str) = http_get_lrclib(&search_path) {
            result.lines = parse_lrc_json(&json_str);
        }
    }
    if result.lines.is_empty() {
        let fallback_q = format!("/api/search?q={}", enc_title);
        if let Some(json_str) = http_get_lrclib(&fallback_q) {
            result.lines = parse_lrc_json(&json_str);
        }
    }

    result
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn parse_lrc_json(json: &str) -> Vec<(f32, String)> {
    let mut lines = Vec::new();
    let marker = "\"syncedLyrics\":\"";
    let mut search_pos = 0usize;
    while let Some(rel_idx) = json[search_pos..].find(marker) {
        let start_idx = search_pos + rel_idx + marker.len();
        let content = &json[start_idx..];
        let mut end_idx = content.len();
        let bytes = content.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                end_idx = i;
                break;
            }
            i += 1;
        }
        let lrc_raw = &content[..end_idx];

        let unescaped = lrc_raw.replace("\\n", "\n").replace("\\\"", "\"");
        let mut global_offset_secs: f32 = 0.0;

        for raw_line in unescaped.lines() {
            let line = raw_line.trim();
            if line.to_lowercase().starts_with("[offset:") {
                if let Some(close) = line.find(']') {
                    let offset_str = line[8..close].trim();
                    if let Ok(ms) = offset_str.parse::<f32>() {
                        global_offset_secs = ms / 1000.0;
                    }
                }
                continue;
            }

            // Support multiple timestamps per line, e.g. [00:12.00][01:02.50] Chorus
            let mut rest = line;
            let mut timestamps = Vec::new();
            while rest.starts_with('[') {
                if let Some(close_bracket) = rest.find(']') {
                    let time_part = &rest[1..close_bracket];
                    if let Some(secs) = parse_lrc_time(time_part) {
                        timestamps.push(secs);
                        rest = rest[close_bracket + 1..].trim_start();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            let text_part = rest.trim();
            if !timestamps.is_empty() && !text_part.is_empty() {
                for secs in timestamps {
                    let adjusted = (secs + global_offset_secs).max(0.0);
                    lines.push((adjusted, text_part.to_string()));
                }
            }
        }

        if !lines.is_empty() {
            break;
        }
        search_pos = start_idx + end_idx;
        if search_pos >= json.len() {
            break;
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines
}

fn parse_lrc_time(t: &str) -> Option<f32> {
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() == 2 {
        let mins: f32 = parts[0].trim().parse().ok()?;
        let secs: f32 = parts[1].trim().parse().ok()?;
        Some(mins * 60.0 + secs)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lyrics_cache_roundtrip() {
        let test_lyrics = SyncedLyrics {
            track_title: "Test Song".to_string(),
            lines: vec![
                (1.5, "君に出会う前の自分を忘れたみたいに".to_string()),
                (4.2, "君が居た頃の記憶を忘れられたなら".to_string()),
            ],
            romaji_lines: vec![
                (1.5, "Kimi ni deau mae no jibun o wasureta mitai ni".to_string()),
                (4.2, "kimi ga ita koro no kioku o wasure raretanara".to_string()),
            ],
            has_cjk: true,
        };

        save_lyrics_to_disk("Test Song", "Test Artist", &test_lyrics);
        let loaded = load_lyrics_from_disk("Test Song", "Test Artist").expect("Must load cached lyrics");

        assert_eq!(loaded.track_title, "Test Song");
        assert!(loaded.has_cjk);
        assert_eq!(loaded.lines.len(), 2);
        assert_eq!(loaded.romaji_lines.len(), 2);
        assert_eq!(loaded.romaji_lines[0].1, "Kimi ni deau mae no jibun o wasureta mitai ni");

        // Clean up test cache file
        if let Some(p) = get_cache_file_path("Test Song", "Test Artist") {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn test_parse_lrc_multi_timestamp_and_sorting() {
        let json = r#"[{"id":1,"syncedLyrics":null},{"id":2,"syncedLyrics":"[00:40.00][00:10.50] Chorus line\n[00:05.00] Intro line"}]"#;
        let parsed = parse_lrc_json(json);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0], (5.0, "Intro line".to_string()));
        assert_eq!(parsed[1], (10.5, "Chorus line".to_string()));
        assert_eq!(parsed[2], (40.0, "Chorus line".to_string()));
    }

    #[test]
    fn test_clean_lyrics_query_strips_youtube_noise() {
        assert_eq!(
            clean_lyrics_query("Night Dancer (Official Music Video) [HD]", "imase - Topic"),
            ("Night Dancer".to_string(), "imase".to_string())
        );
        assert_eq!(
            clean_lyrics_query("YOASOBI - アイドル (Official Video) | Anime OP", "YouTube"),
            ("アイドル".to_string(), "YOASOBI".to_string())
        );
        assert_eq!(
            clean_lyrics_query("Hype Boy (feat. Someone)", "NewJeansVEVO"),
            ("Hype Boy".to_string(), "NewJeans".to_string())
        );
    }

    #[test]
    fn test_get_active_index_timing_calibration() {
        let lyrics = SyncedLyrics {
            track_title: "Calibration".to_string(),
            lines: vec![
                (5.0, "First line".to_string()),
                (10.0, "Second line".to_string()),
                (16.0, "Third line".to_string()),
            ],
            romaji_lines: Vec::new(),
            has_cjk: false,
        };
        assert_eq!(lyrics.get_active_index(9.8), 0);
        assert_eq!(lyrics.get_active_index(10.1), 0);
        assert_eq!(lyrics.get_active_index(10.45), 1);
    }
}
