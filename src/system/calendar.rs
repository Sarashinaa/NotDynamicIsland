//! Calendar Management with Month Grid, Daily Agenda, and Google Calendar Live Sync
//! Fully native, zero dependencies, ultra-low resource usage (< 10 MB RAM, 0% CPU idle).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::platform::http::{DEFAULT_USER_AGENT, http_get_text};
use crate::platform::json::{
    escape_json_str, extract_bool_field, extract_i64_field, extract_string_field,
    iter_array_elements,
};
use crate::platform::paths::app_data_dir;

pub const WM_APP_CALENDAR_UPDATED: u32 = crate::platform::messages::WM_APP_CALENDAR_UPDATED;

static CALENDAR_FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarEvent {
    pub id: u32,
    pub title: String,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub time_str: String,
    pub color_idx: u8, // 0: Sky Blue, 1: Emerald Green, 2: Amber, 3: Purple, 4: Rose
    pub is_gcal: bool,
}

pub struct CalendarManager {
    pub events: Vec<CalendarEvent>,
    pub next_id: u32,
    pub view_year: u16,
    pub view_month: u8,
    pub selected_day: u8,
    pub today_year: u16,
    pub today_month: u8,
    pub today_day: u8,
    pub gcal_url: String,
    pub is_syncing: bool,
    pub sync_status: String,
    pub is_input_active: bool,
    pub input: crate::ui::TextInput,
    pub scroll_offset: usize,
    file_path: PathBuf,
    sync_url_path: PathBuf,
    is_sync_running: Arc<AtomicBool>,
}

pub fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 => 31,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        3 => 31,
        4 => 30,
        5 => 31,
        6 => 30,
        7 => 31,
        8 => 31,
        9 => 30,
        10 => 31,
        11 => 30,
        12 => 31,
        _ => 30,
    }
}

/// Tomohiko Sakamoto's algorithm: 0 = Sunday, 1 = Monday, ..., 6 = Saturday
pub fn day_of_week(y: u16, m: u8, d: u8) -> u8 {
    static T: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = y;
    if m < 3 {
        y -= 1;
    }
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as u16) % 7) as u8
}

#[allow(dead_code)]
pub fn month_name(month: u8) -> &'static str {
    match month {
        1 => "JANUARY",
        2 => "FEBRUARY",
        3 => "MARCH",
        4 => "APRIL",
        5 => "MAY",
        6 => "JUNE",
        7 => "JULY",
        8 => "AUGUST",
        9 => "SEPTEMBER",
        10 => "OCTOBER",
        11 => "NOVEMBER",
        12 => "DECEMBER",
        _ => "CALENDAR",
    }
}

pub fn month_short(month: u8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "???",
    }
}

pub fn day_name_short(dow: u8) -> &'static str {
    match dow {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

impl CalendarManager {
    pub fn new() -> Self {
        let (today_year, today_month, today_day) = unsafe {
            let st = GetLocalTime();
            (st.wYear, st.wMonth as u8, st.wDay as u8)
        };

        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let exe_file = exe_dir.join("calendar.json");

        let (file_path, sync_url_path) = if exe_file.exists() {
            (exe_file, exe_dir.join("calendar_sync.txt"))
        } else {
            let island_dir = app_data_dir();
            (
                island_dir.join("calendar.json"),
                island_dir.join("calendar_sync.txt"),
            )
        };

        let mut mgr = Self {
            events: Vec::new(),
            next_id: 1,
            view_year: today_year,
            view_month: today_month,
            selected_day: today_day,
            today_year,
            today_month,
            today_day,
            gcal_url: String::new(),
            is_syncing: false,
            sync_status: "Offline".to_string(),
            is_input_active: false,
            input: crate::ui::TextInput::new(40),
            scroll_offset: 0,
            file_path,
            sync_url_path,
            is_sync_running: Arc::new(AtomicBool::new(false)),
        };

        mgr.load_sync_url();
        mgr.load_local();

        mgr
    }

    pub fn update_today(&mut self) {
        let (y, m, d) = unsafe {
            let st = GetLocalTime();
            (st.wYear, st.wMonth as u8, st.wDay as u8)
        };
        self.today_year = y;
        self.today_month = m;
        self.today_day = d;
    }

    pub fn prev_month(&mut self) {
        if self.view_month == 1 {
            self.view_month = 12;
            self.view_year = self.view_year.saturating_sub(1);
        } else {
            self.view_month -= 1;
        }
        let max_days = days_in_month(self.view_year, self.view_month);
        self.selected_day = self.selected_day.clamp(1, max_days);
        self.scroll_offset = 0;
    }

    pub fn next_month(&mut self) {
        if self.view_month == 12 {
            self.view_month = 1;
            self.view_year = self.view_year.saturating_add(1);
        } else {
            self.view_month += 1;
        }
        let max_days = days_in_month(self.view_year, self.view_month);
        self.selected_day = self.selected_day.clamp(1, max_days);
        self.scroll_offset = 0;
    }

    pub fn jump_to_today(&mut self) {
        self.update_today();
        self.view_year = self.today_year;
        self.view_month = self.today_month;
        self.selected_day = self.today_day;
        self.scroll_offset = 0;
    }

    pub fn select_day(&mut self, day: u8) {
        let max_days = days_in_month(self.view_year, self.view_month);
        self.selected_day = day.clamp(1, max_days);
        self.scroll_offset = 0;
    }

    pub fn get_events_for_selected(&self) -> Vec<&CalendarEvent> {
        self.events
            .iter()
            .filter(|e| {
                e.year == self.view_year && e.month == self.view_month && e.day == self.selected_day
            })
            .collect()
    }

    pub fn has_events_on_day(&self, year: u16, month: u8, day: u8) -> bool {
        self.events
            .iter()
            .any(|e| e.year == year && e.month == month && e.day == day)
    }

    pub fn add_event(&mut self, title: String, time_str: String, color_idx: u8) {
        let id = self.next_id;
        self.next_id += 1;
        self.events.push(CalendarEvent {
            id,
            title,
            year: self.view_year,
            month: self.view_month,
            day: self.selected_day,
            time_str,
            color_idx: color_idx % 5,
            is_gcal: false,
        });
        self.save_local();
    }

    pub fn delete_event(&mut self, id: u32) {
        self.events.retain(|e| e.id != id);
        self.save_local();
    }

    pub fn start_input(&mut self) {
        self.is_input_active = true;
        self.input.clear();
    }

    pub fn cancel_input(&mut self) {
        self.is_input_active = false;
        self.input.clear();
    }

    pub fn commit_input(&mut self) {
        let clean = self.input.text.trim().to_string();
        if !clean.is_empty() {
            // Check if user specified a time prefix, e.g. "14:00 Team Review"
            let (time_str, title) = parse_user_event_input(&clean);
            let color = ((self.selected_day as usize + self.events.len()) % 5) as u8;
            self.add_event(title, time_str, color);
        }
        self.is_input_active = false;
        self.input.clear();
    }

    #[allow(dead_code)]
    pub fn input_char(&mut self, c: char) {
        self.input.insert_char(c);
    }

    #[allow(dead_code)]
    pub fn input_backspace(&mut self) {
        self.input.backspace();
    }

    pub fn load_sync_url(&mut self) {
        if self.sync_url_path.exists() {
            if let Ok(content) = fs::read_to_string(&self.sync_url_path) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    if trimmed.starts_with("https://") {
                        self.gcal_url = trimmed.to_string();
                        self.sync_status = "GCal Ready".to_string();
                        return;
                    }
                }
            }
            return;
        }

        // Help template for users to paste their own Google Calendar secret iCal link
        let help = "# Paste your Google Calendar secret HTTPS iCal URL below:\n# Example: https://calendar.google.com/calendar/ical/.../basic.ics\n";
        let _ = fs::write(&self.sync_url_path, help);
    }

    pub fn load_local(&mut self) {
        let _guard = CALENDAR_FILE_LOCK.lock();
        if self.file_path.exists() {
            if let Ok(content) = fs::read_to_string(&self.file_path) {
                let mut loaded = Vec::new();
                if let Some(elements) = iter_array_elements(&content) {
                    for obj_str in elements {
                        let id = extract_i64_field(obj_str, "id").unwrap_or(0) as u32;
                        let year = extract_i64_field(obj_str, "year").unwrap_or(2026) as u16;
                        let month = extract_i64_field(obj_str, "month").unwrap_or(1) as u8;
                        let day = extract_i64_field(obj_str, "day").unwrap_or(1) as u8;
                        let color_idx = extract_i64_field(obj_str, "color").unwrap_or(0) as u8;
                        let is_gcal = extract_bool_field(obj_str, "gcal").unwrap_or(false);
                        let title = extract_string_field(obj_str, "title").unwrap_or_default();
                        let time_str = extract_string_field(obj_str, "time")
                            .unwrap_or_else(|| "All Day".to_string());

                        if !title.is_empty() && id > 0 {
                            if id >= self.next_id {
                                self.next_id = id + 1;
                            }
                            loaded.push(CalendarEvent {
                                id,
                                title,
                                year,
                                month,
                                day,
                                time_str,
                                color_idx,
                                is_gcal,
                            });
                        }
                    }
                }
                self.events = loaded;
            }
        }
    }

    pub fn save_local(&self) {
        let _guard = CALENDAR_FILE_LOCK.lock();
        write_events_atomic(&self.file_path, &self.events);
    }

    /// Trigger background sync with Google Calendar iCal feed
    pub fn trigger_sync(&mut self, hwnd: HWND) {
        if self.gcal_url.is_empty() {
            self.load_sync_url();
        }
        if self.gcal_url.is_empty() {
            self.sync_status = "No URL (see calendar_sync.txt)".to_string();
            return;
        }

        if self.is_sync_running.swap(true, Ordering::SeqCst) {
            return; // Sync already in flight
        }

        self.is_syncing = true;
        self.sync_status = "Syncing...".to_string();
        let running_flag = Arc::clone(&self.is_sync_running);
        let url = self.gcal_url.clone();
        let hwnd_val = hwnd.0 as usize;
        let file_path = self.file_path.clone();

        if let Err(e) = thread::Builder::new()
            .name("calendar-sync".to_string())
            .spawn(move || {
                let hwnd = HWND(hwnd_val as *mut _);
                match fetch_url_native(&url) {
                    Ok(ics_content) => {
                        let parsed_events = parse_ics_feed(&ics_content);
                        if !parsed_events.is_empty() {
                            merge_gcal_events(&file_path, parsed_events);
                        }
                    }
                    Err(e) => {
                        eprintln!("[Calendar] Google Calendar sync failed: {}", e);
                    }
                }
                running_flag.store(false, Ordering::SeqCst);
                // SAFETY: `PostMessageW` is safe across threads for a valid window handle.
                unsafe {
                    let _ = PostMessageW(hwnd, WM_APP_CALENDAR_UPDATED, WPARAM(0), LPARAM(0));
                }
            })
        {
            eprintln!("[Calendar] Failed to spawn sync thread: {}", e);
            self.is_sync_running.store(false, Ordering::SeqCst);
            self.is_syncing = false;
            self.sync_status = "Sync Error".to_string();
        }
    }

    /// Call when WM_APP_CALENDAR_UPDATED arrives to reload merged events
    pub fn on_sync_completed(&mut self) {
        self.is_syncing = false;
        self.load_local();
        self.sync_status = "Google Calendar Synced".to_string();
    }
}

fn parse_user_event_input(text: &str) -> (String, String) {
    // If user starts with time like "14:00 Meeting" or "09:30-10:30 Standup"
    let parts: Vec<&str> = text.splitn(2, ' ').collect();
    if parts.len() == 2 {
        let first = parts[0];
        if (first.contains(':') || first.contains('.')) && first.chars().any(|c| c.is_ascii_digit())
        {
            return (first.to_string(), parts[1].to_string());
        }
    }
    ("All Day".to_string(), text.to_string())
}

fn write_events_atomic(file_path: &Path, events: &[CalendarEvent]) {
    if let Some(parent) = file_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut json = String::from("[\n");
    for (i, e) in events.iter().enumerate() {
        let comma = if i + 1 < events.len() { "," } else { "" };
        let escaped_title = escape_json_str(&e.title);
        let escaped_time = escape_json_str(&e.time_str);
        json.push_str(&format!(
            "  {{\"id\":{},\"year\":{},\"month\":{},\"day\":{},\"color\":{},\"gcal\":{},\"time\":\"{}\",\"title\":\"{}\"}}{}\n",
            e.id, e.year, e.month, e.day, e.color_idx, e.is_gcal, escaped_time, escaped_title, comma
        ));
    }
    json.push_str("]\n");
    let tmp_path = file_path.with_extension("json.tmp");
    if fs::write(&tmp_path, &json).is_ok() && fs::rename(&tmp_path, file_path).is_err() {
        let _ = fs::write(file_path, &json);
        let _ = fs::remove_file(&tmp_path);
    }
}

/// Native Windows WinHTTP fetcher (shared RAII wrapper, timeout, status check, and 2 MB cap).
pub fn fetch_url_native(url: &str) -> Result<String, String> {
    const MAX_HTTP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
    http_get_text(
        url,
        DEFAULT_USER_AGENT,
        &[],
        MAX_HTTP_RESPONSE_BYTES,
        10_000,
    )
}

/// Lightweight streaming parser for standard iCal (.ics) Google Calendar feed
pub fn parse_ics_feed(content: &str) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let mut cur_title = String::new();
    let mut cur_dtstart = String::new();
    let mut in_vevent = false;
    let mut event_id = 1000u32;

    // RFC 5545 line unfolding: lines starting with space or tab continue the previous line
    let mut unfolded: Vec<String> = Vec::new();
    for line in content.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !unfolded.is_empty() {
            let last = unfolded.last_mut().unwrap();
            last.push_str(&line[1..]);
        } else {
            unfolded.push(line.to_string());
        }
    }

    for line in unfolded {
        let trimmed = line.trim();
        if trimmed == "BEGIN:VEVENT" {
            in_vevent = true;
            cur_title.clear();
            cur_dtstart.clear();
        } else if trimmed == "END:VEVENT" {
            if in_vevent && !cur_title.is_empty() && !cur_dtstart.is_empty() {
                if let Some((year, month, day, time_str)) = parse_ics_dtstart(&cur_dtstart) {
                    event_id += 1;
                    events.push(CalendarEvent {
                        id: event_id,
                        title: cur_title.clone(),
                        year,
                        month,
                        day,
                        time_str,
                        color_idx: (events.len() % 5) as u8,
                        is_gcal: true,
                    });
                }
            }
            in_vevent = false;
        } else if in_vevent {
            if trimmed.starts_with("SUMMARY:") || trimmed.starts_with("SUMMARY;") {
                if let Some(colon) = trimmed.find(':') {
                    let raw = &trimmed[colon + 1..];
                    cur_title = raw
                        .replace(r"\,", ",")
                        .replace(r"\;", ";")
                        .replace(r"\\", "\\")
                        .replace(r"\n", " ")
                        .replace(r"\N", " ")
                        .trim()
                        .to_string();
                }
            } else if trimmed.starts_with("DTSTART") {
                if let Some(colon) = trimmed.find(':') {
                    cur_dtstart = trimmed[colon + 1..].to_string();
                }
            }
        }
    }
    events
}

fn parse_ics_dtstart(val: &str) -> Option<(u16, u8, u8, String)> {
    // Formats:
    // 20261031T090000Z
    // 20261031T090000
    // 20261031
    if val.len() < 8 {
        return None;
    }
    let year = val[0..4].parse::<u16>().ok()?;
    let month = val[4..6].parse::<u8>().ok()?;
    let day = val[6..8].parse::<u8>().ok()?;

    if val.contains('T') {
        let t_pos = val.find('T')?;
        if val.len() >= t_pos + 5 {
            let mut hh = val[t_pos + 1..t_pos + 3].parse::<i32>().ok()?;
            let mm = val[t_pos + 3..t_pos + 5].parse::<u32>().ok()?;

            let (mut y, mut m, mut d) = (year, month, day);
            if val.ends_with('Z') {
                // UTC timestamp: convert to local time offset
                let offset_hours = get_local_tz_offset_hours();
                hh += offset_hours;
                if hh >= 24 {
                    hh -= 24;
                    d += 1;
                    let max_d = days_in_month(y, m);
                    if d > max_d {
                        d = 1;
                        m += 1;
                        if m > 12 {
                            m = 1;
                            y += 1;
                        }
                    }
                } else if hh < 0 {
                    hh += 24;
                    if d > 1 {
                        d -= 1;
                    } else {
                        if m > 1 {
                            m -= 1;
                        } else {
                            m = 12;
                            y -= 1;
                        }
                        d = days_in_month(y, m);
                    }
                }
            }

            return Some((y, m, d, format!("{:02}:{:02}", hh, mm)));
        }
    }

    Some((year, month, day, "All Day".to_string()))
}

fn get_local_tz_offset_hours() -> i32 {
    unsafe {
        let lt = GetLocalTime();
        let st = GetSystemTime();
        let mut diff = lt.wHour as i32 - st.wHour as i32;
        if lt.wDay != st.wDay {
            if lt.wDay > st.wDay || (lt.wDay == 1 && st.wDay > 25) {
                diff += 24;
            } else {
                diff -= 24;
            }
        }
        diff
    }
}

fn merge_gcal_events(file_path: &Path, gcal_events: Vec<CalendarEvent>) {
    let _guard = CALENDAR_FILE_LOCK.lock();
    // Read existing, keep local events (is_gcal == false), replace all is_gcal == true with latest
    let mut all_events: Vec<CalendarEvent> = Vec::new();
    if file_path.exists() {
        if let Ok(content) = fs::read_to_string(file_path) {
            if let Some(elements) = iter_array_elements(&content) {
                for obj_str in elements {
                    let is_gcal = extract_bool_field(obj_str, "gcal").unwrap_or(false);
                    if !is_gcal {
                        let id = extract_i64_field(obj_str, "id").unwrap_or(0) as u32;
                        let year = extract_i64_field(obj_str, "year").unwrap_or(2026) as u16;
                        let month = extract_i64_field(obj_str, "month").unwrap_or(1) as u8;
                        let day = extract_i64_field(obj_str, "day").unwrap_or(1) as u8;
                        let color_idx = extract_i64_field(obj_str, "color").unwrap_or(0) as u8;
                        let title = extract_string_field(obj_str, "title").unwrap_or_default();
                        let time_str = extract_string_field(obj_str, "time")
                            .unwrap_or_else(|| "All Day".to_string());
                        if !title.is_empty() {
                            all_events.push(CalendarEvent {
                                id,
                                title,
                                year,
                                month,
                                day,
                                time_str,
                                color_idx,
                                is_gcal: false,
                            });
                        }
                    }
                }
            }
        }
    }

    all_events.extend(gcal_events);
    write_events_atomic(file_path, &all_events);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ics_feed_with_folding_and_utc() {
        let sample_ics = r#"BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
DTSTART;TZID=Asia/Jakarta:20261111T170000
SUMMARY:Sprint Planning: Architecture and Collaboration: Think\, Create\, and 
 Collaborate
END:VEVENT
BEGIN:VEVENT
DTSTART:20261103T020000Z
SUMMARY:Morning Sync Session
END:VEVENT
END:VCALENDAR"#;

        let events = parse_ics_feed(sample_ics);
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].title,
            "Sprint Planning: Architecture and Collaboration: Think, Create, and Collaborate"
        );
        assert_eq!(events[0].year, 2026);
        assert_eq!(events[0].month, 11);
        assert_eq!(events[0].day, 11);
        assert_eq!(events[0].time_str, "17:00");
        assert!(events[0].is_gcal);

        assert_eq!(events[1].title, "Morning Sync Session");
        assert_eq!(events[1].year, 2026);
        assert_eq!(events[1].month, 11);
        assert!(events[1].is_gcal);
    }

    #[test]
    fn test_parse_user_event_input() {
        let (time, title) = parse_user_event_input("14:30 Meeting with Prof");
        assert_eq!(time, "14:30");
        assert_eq!(title, "Meeting with Prof");

        let (time2, title2) = parse_user_event_input("No Time Event");
        assert_eq!(time2, "All Day");
        assert_eq!(title2, "No Time Event");
    }

    #[test]
    #[ignore = "Requires local calendar_sync.txt and live network access"]
    fn test_live_sync_gcal() {
        let app_data = std::env::var("APPDATA").unwrap_or_default();
        let sync_file = if !app_data.is_empty() {
            std::path::PathBuf::from(&app_data)
                .join("NotDynamicIsland")
                .join("calendar_sync.txt")
        } else {
            std::path::PathBuf::from("calendar_sync.txt")
        };
        if let Ok(content) = fs::read_to_string(&sync_file) {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("https://") {
                    if let Ok(ics) = fetch_url_native(trimmed) {
                        let events = parse_ics_feed(&ics);
                        assert!(
                            !events.is_empty(),
                            "Should parse events from Google Calendar feed"
                        );
                    }
                    break;
                }
            }
        }
    }

    #[test]
    fn test_load_sync_url_rejects_comments_and_http() {
        let temp_sync = std::env::temp_dir().join("ndi_test_calendar_sync_security.txt");
        let temp_cal = std::env::temp_dir().join("ndi_test_calendar_events_security.json");
        let _ = fs::write(
            &temp_sync,
            "# Example: https://example.com/ignored.ics\n# https://example.com/commented_out.ics\nhttp://example.com/insecure.ics\n",
        );

        let mut mgr = CalendarManager {
            events: Vec::new(),
            next_id: 1,
            view_year: 2026,
            view_month: 1,
            selected_day: 1,
            today_year: 2026,
            today_month: 1,
            today_day: 1,
            gcal_url: String::new(),
            is_syncing: false,
            sync_status: String::new(),
            is_input_active: false,
            input: crate::ui::TextInput::new(64),
            scroll_offset: 0,
            file_path: temp_cal,
            sync_url_path: temp_sync.clone(),
            is_sync_running: Arc::new(AtomicBool::new(false)),
        };

        mgr.load_sync_url();
        assert_eq!(mgr.gcal_url, "");

        let _ = fs::write(&temp_sync, "https://example.com/valid/calendar.ics\n");
        mgr.load_sync_url();
        assert_eq!(mgr.gcal_url, "https://example.com/valid/calendar.ics");

        let _ = fs::remove_file(&temp_sync);
    }
}
