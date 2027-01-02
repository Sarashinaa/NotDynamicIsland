//! To-do List Management with persistence, scrolling, and seamless inline input

use std::fs;
use std::path::PathBuf;

pub const WM_APP_TODO_UPDATED: u32 = crate::platform::messages::WM_APP_TODO_UPDATED;

use crate::platform::json::{
    escape_json_str, extract_bool_field, extract_i64_field, extract_string_field,
    iter_array_elements,
};
use crate::platform::paths::app_data_dir;

#[derive(Clone, Debug, PartialEq)]
pub struct TodoItem {
    pub id: u32,
    pub text: String,
    pub done: bool,
}

pub struct TodoList {
    pub items: Vec<TodoItem>,
    pub next_id: u32,
    pub scroll_offset: usize,
    pub is_input_active: bool,
    pub input: crate::ui::TextInput,
    file_path: PathBuf,
}

impl TodoList {
    pub fn new() -> Self {
        // Determine file path:
        // 1. Portable mode: if tasks.json exists right next to exe, use it!
        // 2. Standard Windows mode: store in %APPDATA%\NotDynamicIsland\tasks.json (keeps Desktop & Downloads clean!)
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let exe_file = exe_dir.join("tasks.json");

        let file_path = if exe_file.exists() {
            exe_file
        } else {
            app_data_dir().join("tasks.json")
        };

        let mut list = Self {
            items: Vec::new(),
            next_id: 1,
            scroll_offset: 0,
            is_input_active: false,
            input: crate::ui::TextInput::new(50),
            file_path,
        };
        list.load();
        list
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
            self.add(clean);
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

    pub fn load(&mut self) {
        if self.file_path.exists() {
            if let Ok(content) = fs::read_to_string(&self.file_path) {
                let mut loaded = Vec::new();
                if let Some(elements) = iter_array_elements(&content) {
                    for obj_str in elements {
                        let is_done = extract_bool_field(obj_str, "done").unwrap_or(false);
                        let id = extract_i64_field(obj_str, "id").unwrap_or(0) as u32;
                        let text = extract_string_field(obj_str, "text").unwrap_or_default();
                        if !text.is_empty() {
                            loaded.push(TodoItem {
                                id,
                                text,
                                done: is_done,
                            });
                        }
                    }
                }

                // Always honor persisted tasks.json state (including an empty list).
                self.items = loaded;
                self.next_id = self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                return;
            }
        }

        // Start cleanly with an empty list on fresh installs.
        self.items = Vec::new();
        self.next_id = 1;
        self.save();
    }

    pub fn save(&self) {
        if let Some(parent) = self.file_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::from("[\n");
        for (i, item) in self.items.iter().enumerate() {
            let escaped_text = escape_json_str(&item.text);
            let line = format!(
                "  {{\"id\":{},\"done\":{},\"text\":\"{}\"}}{}\n",
                item.id,
                item.done,
                escaped_text,
                if i + 1 < self.items.len() { "," } else { "" }
            );
            out.push_str(&line);
        }
        out.push_str("]\n");
        let _ = fs::write(&self.file_path, out);
    }

    pub fn toggle(&mut self, id: u32) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.done = !item.done;
            self.save();
        }
    }

    pub fn add(&mut self, text: String) {
        let clean = text.trim();
        if clean.is_empty() {
            return;
        }
        if self.items.len() >= 100 {
            self.items.remove(0);
        }
        self.items.push(TodoItem {
            id: self.next_id,
            text: clean.to_string(),
            done: false,
        });
        self.next_id += 1;
        self.save();
    }

    pub fn clear_done(&mut self) {
        self.items.retain(|i| !i.done);
        self.scroll_offset = 0;
        self.save();
    }

    pub fn scroll_up(&mut self) {
        self.scroll_offset = self.scroll_offset.saturating_sub(1);
    }

    pub fn scroll_down(&mut self) {
        if self.scroll_offset + 1 < self.items.len() {
            self.scroll_offset += 1;
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        let done = self.items.iter().filter(|i| i.done).count();
        (done, self.items.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_todo_save_and_load_roundtrip() {
        let test_path = std::env::temp_dir().join("test_notdynamicisland_tasks.json");
        let _ = fs::remove_file(&test_path);

        let mut list = TodoList {
            items: Vec::new(),
            next_id: 1,
            scroll_offset: 0,
            is_input_active: false,
            input: crate::ui::TextInput::new(50),
            file_path: test_path.clone(),
        };

        // 1. Initial load starts cleanly with no default placeholder tasks
        list.load();
        assert!(list.items.is_empty());

        // 2. Add custom tasks with special characters (quotes, braces, backslashes)
        list.add("Buy coffee & milk \"Fresh\"".to_string());
        list.add("Check {config} and \\path".to_string());
        assert_eq!(list.items.len(), 2);

        // 3. Toggle task done
        list.toggle(1);
        assert!(list.items.iter().find(|i| i.id == 1).unwrap().done);

        // 4. Reload from disk into a fresh instance
        let mut reloaded = TodoList {
            items: Vec::new(),
            next_id: 1,
            scroll_offset: 0,
            is_input_active: false,
            input: crate::ui::TextInput::new(50),
            file_path: test_path.clone(),
        };
        reloaded.load();

        assert_eq!(reloaded.items.len(), 2);
        assert_eq!(reloaded.items[0].text, "Buy coffee & milk \"Fresh\"");
        assert!(reloaded.items[0].done);
        assert_eq!(reloaded.items[1].text, "Check {config} and \\path");
        assert!(!reloaded.items[1].done);

        // 5. Test clear done
        reloaded.clear_done();
        let remaining = reloaded.items.len();

        let mut reloaded_after_clear = TodoList {
            items: Vec::new(),
            next_id: 1,
            scroll_offset: 0,
            is_input_active: false,
            input: crate::ui::TextInput::new(50),
            file_path: test_path.clone(),
        };
        reloaded_after_clear.load();
        assert_eq!(reloaded_after_clear.items.len(), remaining);

        let _ = fs::remove_file(&test_path);
    }

    #[test]
    fn test_todo_scrolling() {
        let mut list = TodoList {
            items: vec![
                TodoItem {
                    id: 1,
                    text: "Task 1".to_string(),
                    done: false,
                },
                TodoItem {
                    id: 2,
                    text: "Task 2".to_string(),
                    done: false,
                },
                TodoItem {
                    id: 3,
                    text: "Task 3".to_string(),
                    done: false,
                },
            ],
            next_id: 4,
            scroll_offset: 0,
            is_input_active: false,
            input: crate::ui::TextInput::new(50),
            file_path: std::env::temp_dir().join("test_scroll.json"),
        };

        // Scroll down step by step
        list.scroll_down();
        assert_eq!(list.scroll_offset, 1);
        list.scroll_down();
        assert_eq!(list.scroll_offset, 2);
        // At end: cannot scroll past last item
        list.scroll_down();
        assert_eq!(list.scroll_offset, 2);

        // Scroll back up
        list.scroll_up();
        assert_eq!(list.scroll_offset, 1);
        list.scroll_up();
        assert_eq!(list.scroll_offset, 0);
        list.scroll_up();
        assert_eq!(list.scroll_offset, 0);
    }
}
