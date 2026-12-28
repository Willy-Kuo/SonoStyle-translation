use crate::log_buffer::LogBuffer;
use dioxus::prelude::*;
use std::time::Duration;

#[component]
pub(super) fn SystemLogs() -> Element {
    let buffer = use_context::<LogBuffer>();
    let mut entries = use_signal(|| buffer.entries());
    use_future(move || {
        let buffer = buffer.clone();
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                entries.set(buffer.entries());
            }
        }
    });
    rsx! {
        div { class: "logs-heading",
            div {
                h2 { "System logs" }
                p { "Live capture, model and application activity." }
            }
            span { class: "status-label",
                span { class: "live-dot" }
                "Live"
            }
        }
        div {
            class: "log-console",
            role: "log",
            aria_label: "System logs",
            tabindex: "0",
            if entries.read().is_empty() {
                p { class: "empty-state", "Ready and waiting for capture streams…" }
            }
            for entry in entries.read().iter() {
                {
                    let level_class = match entry.level {
                        tracing::Level::ERROR => "log-error",
                        tracing::Level::WARN => "log-warn",
                        tracing::Level::INFO => "log-info",
                        tracing::Level::DEBUG => "log-debug",
                        tracing::Level::TRACE => "log-trace",
                    };
                    rsx! {
                        div { class: "log-entry",
                            span { class: "log-time", "{entry.timestamp} " }
                            span { class: "log-level {level_class}", "{entry.level} " }
                            span { class: "log-target", "{entry.target}: " }
                            span { "{entry.message}" }
                        }
                    }
                }
            }
        }
    }
}
