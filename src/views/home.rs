use super::{use_tools_window, Dashboard, Settings};
use crate::{config, globals};
use dioxus::prelude::*;

#[component]
pub fn Home() -> Element {
    let open_tools = use_tools_window();
    let mut keyboard_navigation = use_signal(|| false);
    let cap_status = use_context::<globals::Cap>();
    let config = use_context::<config::Config>();
    rsx! {
        main {
            id: "capture-workspace",
            onmounted: move |evt| async move {
                let _ = evt.set_focus(true).await;
            },
            tabindex: "0",
            onkeydown: move |evt| match evt.key() {
                Key::Tab => keyboard_navigation.set(true),
                Key::Escape => {
                    keyboard_navigation.set(false);
                    document::eval("document.getElementById('capture-workspace').focus()");
                }
                _ => {}
            },
            onpointermove: move |_| {
                if *keyboard_navigation.peek() {
                    keyboard_navigation.set(false);
                }
            },
            class: if keyboard_navigation() { "home-container keyboard-navigation" } else { "home-container" },
            div { class: "video-view-container",
                if (config.view.home.dual_display)() {
                    VideoFeed { label: "Original Feed", source: cap_status.original_image_src }
                }
                VideoFeed { label: "AI Inference", source: cap_status.predicted_image_src }
            }
            Settings { on_open_tools: open_tools }
            Dashboard {}
        }
    }
}

#[component]
fn VideoFeed(label: &'static str, source: Signal<String>) -> Element {
    let has_frame = !source.read().is_empty() && !source.read().ends_with("base64,");

    rsx! {
        div { class: "video-card",
            div { class: "video-badge",
                if has_frame {
                    span { class: "live-dot" }
                }
                "{label}"
            }
            if has_frame {
                img { class: "video-image", alt: label, src: "{source}" }
            } else {
                div { class: "video-placeholder",
                    span { "Waiting for video" }
                    p { "Your capture will appear here when it is ready." }
                }
            }
        }
    }
}
