use dioxus::prelude::*;
use crate::Route;
use crate::{globals, config};

#[component]
pub fn Home() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        match evt.key() {
            Key::Escape => {
                nav.push(Route::Dashboard {  });
            },
            _ => {}
        }
    };
    let cap_status = use_context::<globals::Cap>();
    let config = use_context::<config::Config>();
    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            
            class: "home-container", 
            style: "outline: none;", 

            div {
                class: "video-view-container",
                
                if (config.view.home.dual_display)() {
                    div { 
                        class: "video-card dual",
                        div { 
                            class: "video-badge", 
                            span { class: "live-dot" }
                            "Original Feed" 
                        }
                        img {
                            class: "video-image",
                            src: "{cap_status.original_image_src}",
                        }
                    }
                    
                    div { 
                        class: "video-card dual",
                        div { 
                            class: "video-badge", 
                            span { class: "live-dot" }
                            "AI Inference" 
                        }
                        img {
                            class: "video-image",
                            src: "{cap_status.predicted_image_src}",
                        }
                    }
                } else {
                    div { 
                        class: "video-card single",
                        div { 
                            class: "video-badge", 
                            span { class: "live-dot" }
                            "AI Inference" 
                        }
                        img {
                            class: "video-image",
                            src: "{cap_status.predicted_image_src}",
                        }
                    }
                }
            }
        }
    }
}
