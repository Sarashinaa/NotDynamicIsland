//! Real-time Windows Notification Listener using WinRT `UserNotificationListener`.
//! Subscribes to push events when available and falls back to 800ms toast polling for unpackaged desktop builds.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::Management::UserNotificationListener;
use windows::UI::Notifications::{
    KnownNotificationBindings, NotificationKinds, UserNotification,
    UserNotificationChangedEventArgs, UserNotificationChangedKind,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::platform::com::ComGuard;

pub const WM_APP_NOTIFICATION_ARRIVED: u32 = crate::platform::messages::WM_APP_NOTIFICATION_ARRIVED;

const MAX_SEEN_IDS: usize = 512;
const MAX_PENDING_NOTIFICATIONS: usize = 32;

static PENDING_NOTIFICATIONS: Mutex<VecDeque<ToastNotificationPayload>> =
    Mutex::new(VecDeque::new());

/// Drains queued toast notification payloads posted by background listeners.
pub fn take_pending_notifications() -> Vec<ToastNotificationPayload> {
    PENDING_NOTIFICATIONS
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

fn enqueue_notification(hwnd_raw: isize, payload: ToastNotificationPayload) {
    if let Ok(mut q) = PENDING_NOTIFICATIONS.lock() {
        if q.len() >= MAX_PENDING_NOTIFICATIONS {
            q.pop_front();
        }
        q.push_back(payload);
    }
    // SAFETY: `PostMessageW` is thread-safe and carries no raw pointers.
    unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_APP_NOTIFICATION_ARRIVED,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

#[derive(Clone, Debug)]
pub struct ToastNotificationPayload {
    pub app_name: String,
    pub title: String,
    pub message: String,
}

pub struct NotificationListener {
    running: Arc<AtomicBool>,
}

impl NotificationListener {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start(&mut self, hwnd: HWND) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let hwnd_raw = hwnd.0 as isize;
        let running = Arc::clone(&self.running);

        let _ = thread::Builder::new()
            .name("notification-listener".to_string())
            .spawn(move || {
                let _com = ComGuard::init_mta();

                let listener = match UserNotificationListener::Current() {
                    Ok(l) => l,
                    Err(_) => {
                        running.store(false, Ordering::SeqCst);
                        return;
                    }
                };

                if let Ok(op) = listener.RequestAccessAsync() {
                    let _ = op.get();
                }

                let listener_clone = listener.clone();
                let mut event_subscribed = false;

                let token = listener.NotificationChanged(&TypedEventHandler::<
                    UserNotificationListener,
                    UserNotificationChangedEventArgs,
                >::new(
                    move |_sender, args| {
                        if let Some(args) = args {
                            if let Ok(kind) = args.ChangeKind() {
                                if kind == UserNotificationChangedKind::Added {
                                    if let Ok(id) = args.UserNotificationId() {
                                        if let Ok(notif) = listener_clone.GetNotification(id) {
                                            if let Some(payload) = parse_user_notification(&notif) {
                                                enqueue_notification(hwnd_raw, payload);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Ok(())
                    },
                ));

                if token.is_ok() {
                    event_subscribed = true;
                }

                // Seed initial notifications to avoid replaying historical toasts on launch.
                let mut seen_ids = HashSet::new();
                let mut seen_order = VecDeque::new();
                let record_id = |id: u32, set: &mut HashSet<u32>, order: &mut VecDeque<u32>| {
                    if set.insert(id) {
                        order.push_back(id);
                        if order.len() > MAX_SEEN_IDS {
                            if let Some(old) = order.pop_front() {
                                set.remove(&old);
                            }
                        }
                        true
                    } else {
                        false
                    }
                };

                if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
                    if let Ok(notifs) = op.get() {
                        if let Ok(count) = notifs.Size() {
                            for i in 0..count {
                                if let Ok(n) = notifs.GetAt(i) {
                                    if let Ok(id) = n.Id() {
                                        record_id(id, &mut seen_ids, &mut seen_order);
                                    }
                                }
                            }
                        }
                    }
                }

                while running.load(Ordering::Relaxed) {
                    if !event_subscribed {
                        if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
                            if let Ok(notifs) = op.get() {
                                if let Ok(count) = notifs.Size() {
                                    for i in 0..count {
                                        if let Ok(n) = notifs.GetAt(i) {
                                            if let Ok(id) = n.Id() {
                                                if record_id(id, &mut seen_ids, &mut seen_order) {
                                                    if let Some(payload) =
                                                        parse_user_notification(&n)
                                                    {
                                                        enqueue_notification(hwnd_raw, payload);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        thread::sleep(std::time::Duration::from_millis(800));
                    } else {
                        thread::sleep(std::time::Duration::from_secs(1));
                    }
                }

                if let Ok(tok) = token {
                    let _ = listener.RemoveNotificationChanged(tok);
                }
            });
    }
}

impl Drop for NotificationListener {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

fn parse_user_notification(notif: &UserNotification) -> Option<ToastNotificationPayload> {
    let app_name = notif
        .AppInfo()
        .and_then(|info| info.DisplayInfo())
        .and_then(|disp| disp.DisplayName())
        .map(|h| h.to_string())
        .unwrap_or_else(|_| "Notification".to_string());

    let mut title = String::new();
    let mut message = String::new();

    if let Ok(visual) = notif.Notification().and_then(|n| n.Visual()) {
        if let Ok(binding_id) = KnownNotificationBindings::ToastGeneric() {
            if let Ok(binding) = visual.GetBinding(&binding_id) {
                if let Ok(texts) = binding.GetTextElements() {
                    if let Ok(count) = texts.Size() {
                        if count > 0 {
                            if let Ok(elem) = texts.GetAt(0) {
                                if let Ok(t) = elem.Text() {
                                    title = t.to_string();
                                }
                            }
                        }
                        if count > 1 {
                            if let Ok(elem) = texts.GetAt(1) {
                                if let Ok(t) = elem.Text() {
                                    message = t.to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !title.is_empty() || !message.is_empty() {
        Some(ToastNotificationPayload {
            app_name,
            title,
            message,
        })
    } else {
        None
    }
}
