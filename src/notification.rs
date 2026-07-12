use dioxus::prelude::*;
use std::time::Instant;

/// Notification severity level – drives icon and colour in the UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NotificationLevel {
    Info,
    Warning,
    Error,
}

/// A single notification entry.
#[derive(Debug, Clone)]
pub struct AppNotification {
    pub id: u64,
    pub level: NotificationLevel,
    pub message: String,
    pub timestamp: Instant,
}

/// Global notification queue, stored as a Dioxus context.
#[derive(Clone, Copy)]
pub struct AppNotifications {
    pub items: Signal<Vec<AppNotification>>,
    next_id: Signal<u64>,
}

impl AppNotifications {
    pub fn new() -> Self {
        Self {
            items: Signal::new(Vec::new()),
            next_id: Signal::new(0),
        }
    }

    /// Push a notification at the given severity level.
    pub fn push(&mut self, level: NotificationLevel, message: impl Into<String>) {
        let id = (self.next_id)();
        self.next_id.set(id + 1);
        self.items.write().push(AppNotification {
            id,
            level,
            message: message.into(),
            timestamp: Instant::now(),
        });
    }

    /// Remove a notification by id (e.g. when the user dismisses it).
    pub fn dismiss(&mut self, id: u64) {
        self.items.write().retain(|n| n.id != id);
    }

    // ── Convenience helpers ──────────────────────────────────────────────

    pub fn error(&mut self, message: impl Into<String>) {
        self.push(NotificationLevel::Error, message);
    }

    pub fn warning(&mut self, message: impl Into<String>) {
        self.push(NotificationLevel::Warning, message);
    }

    pub fn info(&mut self, message: impl Into<String>) {
        self.push(NotificationLevel::Info, message);
    }
}
