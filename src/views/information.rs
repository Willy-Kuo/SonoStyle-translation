use dioxus::prelude::*;
use crate::Route;
use crate::globals;

#[component]
pub fn Information() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        match evt.key() {
            Key::Escape => {
                nav.push(Route::Home {  });
            },
            _ => {}
        }
    };
    let cap_status = use_context::<globals::Cap>();
    let sys_status = use_context::<globals::Sys>();
    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "width: 100vw; height: 100vh; display: flex; flex-direction: column; overflow: hidden;",
            
            div{
                style: "flex: 1;",
                h1 {
                    "fps: {cap_status.fps}"
                    br {  }
                    "latency: {cap_status.latency} ms"
                    br {  }
                    "model latency: {cap_status.model_latency} ms"
                    br {  }
                    "memory: {sys_status.used_memory} / {sys_status.total_memory} MB"
                    br {  }
                    "vram: {sys_status.used_vram} / {sys_status.total_vram} MB"
                }
            }

            div {
                style: "
                    height: 150px;
                    background-color: #1e1e1e;
                    color: #00ff00;
                    font-family: monospace;
                    font-size: 14px;
                    padding: 10px;
                    border-top: 2px solid #444;
                    overflow-y: auto;
                ",
                
                strong { style: "color: #fff; display: block; margin-bottom: 5px;", "[Error Message]" }
            }
        }
    }
}