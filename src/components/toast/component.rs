use dioxus::prelude::*;
use crate::notification::{AppNotifications, NotificationLevel};

const TOAST_CSS: Asset = asset!("./style.css");

/// Auto-dismiss delay in seconds for non-error notifications.
const AUTO_DISMISS_SECS: u64 = 6;

/// Renders the global toast notification stack (fixed, top-right corner).
#[component]
pub fn ToastContainer() -> Element {
    let mut notifs = use_context::<AppNotifications>();

    // Auto-dismiss: spawn a periodic cleaner that removes old info/warning toasts.
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let now = std::time::Instant::now();
            notifs.items.write().retain(|n| {
                if n.level == NotificationLevel::Error {
                    return true; // errors stay until manually dismissed
                }
                now.duration_since(n.timestamp).as_secs() < AUTO_DISMISS_SECS
            });
        }
    });

    let items = notifs.items.read().clone();

    rsx! {
        document::Link { rel: "stylesheet", href: TOAST_CSS }

        div {
            class: "toast-container",
            for notification in items.iter().rev() {
                {
                    let id = notification.id;
                    let level_class = match notification.level {
                        NotificationLevel::Info => "toast-info",
                        NotificationLevel::Warning => "toast-warning",
                        NotificationLevel::Error => "toast-error",
                    };
                    let icon = match notification.level {
                        NotificationLevel::Info => "ℹ️",
                        NotificationLevel::Warning => "⚠️",
                        NotificationLevel::Error => "❌",
                    };
                    rsx! {
                        div {
                            class: "toast {level_class}",
                            key: "{id}",
                            span { class: "toast-icon", "{icon}" }
                            span { class: "toast-message", "{notification.message}" }
                            button {
                                class: "toast-dismiss",
                                onclick: move |_| {
                                    notifs.dismiss(id);
                                },
                                "✕"
                            }
                        }
                    }
                }
            }
        }
    }
}
