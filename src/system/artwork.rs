//! Online Artwork Fetcher & Cacher
//! Fetches posters/thumbnails for video streaming (e.g. Netflix, Disney+, Prime Video, movies & TV series)
//! using 100% free, public APIs (TVMaze & Wikipedia) via native WinHTTP and Windows Imaging Component (WIC).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::platform::com::ComGuard;
use crate::platform::http::{DEFAULT_USER_AGENT, http_get_bytes};
use crate::platform::json::{
    extract_object_slice, extract_string_field, iter_array_elements, parse_json_string_value,
};
use crate::platform::url::url_encode;
use crate::system::media::{MediaTrackInfo, WM_APP_MEDIA_CHANGED, decode_image_wic};

type ArtworkBitmap = (Vec<u32>, usize, usize);

/// Global artwork manager for streaming media (Netflix, etc.)
pub struct ArtworkManager {
    cache: Arc<Mutex<HashMap<String, Option<ArtworkBitmap>>>>,
    in_flight: Arc<Mutex<HashSet<String>>>,
}

impl ArtworkManager {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(HashMap::new())),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// Checks if artwork for the given title is already cached in memory
    pub fn get_cached(&self, title: &str) -> Option<(Vec<u32>, usize, usize)> {
        let clean = clean_media_title(title);
        if clean.is_empty() {
            return None;
        }
        let cache = self.cache.lock().ok()?;
        cache.get(&clean).cloned().flatten()
    }

    /// Spawns a background thread to fetch online artwork if not already in-flight or cached
    pub fn fetch_for_media(
        &self,
        hwnd: isize,
        raw_title: &str,
        raw_artist: &str,
        info_arc: Arc<Mutex<MediaTrackInfo>>,
    ) {
        let clean = clean_media_title(raw_title);
        if clean.is_empty() {
            return;
        }

        // Avoid re-fetching if already cached or in-flight
        {
            if let Ok(cache) = self.cache.lock() {
                if cache.contains_key(&clean) {
                    return;
                }
            }
            let mut in_flight = match self.in_flight.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            if in_flight.contains(&clean) {
                return;
            }
            in_flight.insert(clean.clone());
        }

        let cache_arc = self.cache.clone();
        let in_flight_arc = self.in_flight.clone();
        let target_title = raw_title.to_string();
        let target_artist = raw_artist.to_string();

        thread::spawn(move || {
            let _com = ComGuard::init_mta();

            let result = fetch_artwork_online(&clean, &target_artist);

            // Store in bounded cache (max 8 entries)
            if let Ok(mut cache) = cache_arc.lock() {
                if cache.len() >= 8 && !cache.contains_key(&clean) {
                    if let Some(old_key) = cache.keys().next().cloned() {
                        cache.remove(&old_key);
                    }
                }
                cache.insert(clean.clone(), result.clone());
            }

            // Remove from in-flight
            if let Ok(mut in_flight) = in_flight_arc.lock() {
                in_flight.remove(&clean);
            }

            // If artwork was found, update current MediaTrackInfo and notify window
            if let Some((pixels, w, h)) = result {
                let mut updated = false;
                if let Ok(mut info) = info_arc.lock() {
                    // Only update if the media title hasn't changed to another show in the meantime
                    if info.title == target_title {
                        info.artwork_pixels = Some(pixels);
                        info.artwork_w = w;
                        info.artwork_h = h;
                        updated = true;
                    }
                }

                if updated {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd as *mut _),
                            WM_APP_MEDIA_CHANGED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
    }
}

/// Cleans raw streaming title to extract the core show or movie name.
/// Examples:
/// - "Stranger Things: Season 4: Chapter One - Netflix" -> "Stranger Things"
/// - "Squid Game: Season 1" -> "Squid Game"
/// - "Glass Onion: A Knives Out Mystery - Netflix" -> "Glass Onion: A Knives Out Mystery"
/// - "Watch Extraction 2 | Netflix" -> "Extraction 2"
/// - "Avatar: The Way of Water (2022)" -> "Avatar: The Way of Water"
pub fn clean_media_title(raw: &str) -> String {
    let mut title = raw.trim().to_string();

    // 1. Strip common streaming site suffixes
    let suffixes = [
        " - Netflix",
        " | Netflix",
        " - Watch on Netflix",
        " | Watch on Netflix",
        " - YouTube",
        " | YouTube",
        " - Disney+",
        " | Disney+",
        " - Prime Video",
        " | Prime Video",
        " - HBO Max",
        " | HBO Max",
        " - Apple TV",
        " | Apple TV",
        " - Hulu",
        " | Hulu",
    ];
    for suf in &suffixes {
        let lower_title = title.to_lowercase();
        let lower_suf = suf.to_lowercase();
        if lower_title.ends_with(&lower_suf) {
            let mut cut = title.len().saturating_sub(suf.len());
            while cut > 0 && !title.is_char_boundary(cut) {
                cut -= 1;
            }
            if cut > 0 {
                title = title[..cut].trim().to_string();
            }
        }
    }

    // 2. Strip browser prefixes like "Watch "
    if title.to_lowercase().starts_with("watch ") {
        title = title[6..].trim().to_string();
    }

    // 3. Strip trailing 4-digit year in parentheses: e.g. " (2022)" or " (1999)"
    if title.ends_with(')') {
        if let Some(open) = title.rfind('(') {
            let inner = &title[open + 1..title.len() - 1].trim();
            if inner.len() == 4 && inner.chars().all(|c| c.is_ascii_digit()) {
                title = title[..open].trim().to_string();
            }
        }
    }

    // 4. Strip season / episode markers if present
    let season_markers = [
        ": Season",
        " - Season",
        ": season",
        " - season",
        ": Series",
        " - Series",
        ": Part",
        " - Part",
        ": Chapter",
        " - Chapter",
        ": Episode",
        " - Episode",
        " - S0",
        " - S1",
        " - S2",
        " - S3",
        " - S4",
        " - S5",
        ": S0",
        ": S1",
        ": S2",
        ": S3",
        ": S4",
        ": S5",
        " S0",
        " S1",
        " S2",
        " S3",
        " S4",
        " S5",
    ];

    for marker in &season_markers {
        if let Some(pos) = title.find(marker) {
            let candidate = title[..pos].trim();
            // Don't strip if it leaves title empty or too short
            if candidate.len() >= 2 {
                title = candidate.to_string();
                break;
            }
        }
    }

    // Reject generic names that are not real movie/show titles
    let lower = title.to_lowercase();
    if lower == "netflix"
        || lower == "chrome"
        || lower == "msedge"
        || lower == "firefox"
        || lower == "opera"
        || lower.is_empty()
    {
        return String::new();
    }

    title
}

/// Searches TVMaze and Wikipedia for artwork and returns decoded 96x96 BGRA pixels
fn fetch_artwork_online(title: &str, _artist: &str) -> Option<(Vec<u32>, usize, usize)> {
    if title.is_empty() {
        return None;
    }

    // --- Strategy 1: TVMaze API (Best for TV shows, anime & series) ---
    let tvmaze_url = format!(
        "https://api.tvmaze.com/singlesearch/shows?q={}",
        url_encode(title)
    );
    if let Some(body) = winhttp_get_bytes(&tvmaze_url) {
        if let Ok(json) = std::str::from_utf8(&body) {
            if let Some(img_url) = extract_tvmaze_image(json) {
                if let Some(img_bytes) = winhttp_get_bytes(&img_url) {
                    if let Some(decoded) = decode_image_wic(&img_bytes, 96, 96) {
                        return Some(decoded);
                    }
                }
            }
        }
    }

    // --- Strategy 2: Wikipedia REST API Summary (Best for movies & global series) ---
    let wiki_title = title.replace(' ', "_");
    let wiki_url = format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
        url_encode(&wiki_title)
    );
    if let Some(body) = winhttp_get_bytes(&wiki_url) {
        if let Ok(json) = std::str::from_utf8(&body) {
            if let Some(img_url) = extract_wikipedia_thumbnail(json) {
                if let Some(img_bytes) = winhttp_get_bytes(&img_url) {
                    if let Some(decoded) = decode_image_wic(&img_bytes, 96, 96) {
                        return Some(decoded);
                    }
                }
            }
        }
    }

    // --- Strategy 3: Wikipedia Opensearch Fallback (for slight spelling or subtitle differences) ---
    let search_url = format!(
        "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=1&format=json",
        url_encode(title)
    );
    if let Some(body) = winhttp_get_bytes(&search_url) {
        if let Ok(json) = std::str::from_utf8(&body) {
            if let Some(best_title) = extract_wikipedia_opensearch_title(json) {
                let best_wiki = best_title.replace(' ', "_");
                let sum_url = format!(
                    "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
                    url_encode(&best_wiki)
                );
                if let Some(sum_body) = winhttp_get_bytes(&sum_url) {
                    if let Ok(sum_json) = std::str::from_utf8(&sum_body) {
                        if let Some(img_url) = extract_wikipedia_thumbnail(sum_json) {
                            if let Some(img_bytes) = winhttp_get_bytes(&img_url) {
                                if let Some(decoded) = decode_image_wic(&img_bytes, 96, 96) {
                                    return Some(decoded);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

/// Performs a secure GET request via shared WinHTTP client with timeout and size cap.
fn winhttp_get_bytes(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") {
        return None;
    }
    const MAX_ARTWORK_BYTES: usize = 2 * 1024 * 1024;
    let body = http_get_bytes(url, DEFAULT_USER_AGENT, &[], MAX_ARTWORK_BYTES, 8000).ok()?;
    if body.is_empty() { None } else { Some(body) }
}

/// Extracts image URL from TVMaze JSON response
fn extract_tvmaze_image(json: &str) -> Option<String> {
    let img_obj = extract_object_slice(json, "image")?;
    extract_string_field(img_obj, "medium").or_else(|| extract_string_field(img_obj, "original"))
}

/// Extracts thumbnail source URL from Wikipedia Summary JSON response
fn extract_wikipedia_thumbnail(json: &str) -> Option<String> {
    let thumb_obj = extract_object_slice(json, "thumbnail")?;
    extract_string_field(thumb_obj, "source")
}

/// Extracts top title from Wikipedia Opensearch JSON response `["query",["Title"],...]`
fn extract_wikipedia_opensearch_title(json: &str) -> Option<String> {
    let top_elems = iter_array_elements(json)?;
    let titles_arr = top_elems.get(1)?;
    let titles = iter_array_elements(titles_arr)?;
    let first = titles.first()?;
    let decoded = parse_json_string_value(first)?;
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_media_title() {
        assert_eq!(
            clean_media_title("Stranger Things: Season 4: Chapter One - Netflix"),
            "Stranger Things"
        );
        assert_eq!(clean_media_title("Squid Game: Season 1"), "Squid Game");
        assert_eq!(
            clean_media_title("Glass Onion: A Knives Out Mystery - Netflix"),
            "Glass Onion: A Knives Out Mystery"
        );
        assert_eq!(
            clean_media_title("Watch Extraction 2 | Netflix"),
            "Extraction 2"
        );
        assert_eq!(
            clean_media_title("Avatar: The Way of Water (2022)"),
            "Avatar: The Way of Water"
        );
    }
}
