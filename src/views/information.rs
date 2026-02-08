use dioxus::prelude::*;
use crate::Route;
use crate::globals;
use std::time;
use sysinfo::System;
use tokio::time::sleep;
use nvml_wrapper::Nvml;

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

    use_hook(|| {
        spawn(async move {
            let mut sys = System::new_all();
            let mut sys_status = use_context::<globals::Sys>();
            let nvml = Nvml::init().expect("");
            let device = nvml.device_by_index(0).expect("");
            
            loop {
                sys.refresh_all(); 
                let vram_info = device.memory_info().expect("");
                
                sys_status.total_memory.set(sys.total_memory() / 1024 / 1024);
                sys_status.used_memory.set(sys.used_memory() / 1024 / 1024);
                sys_status.total_vram.set(vram_info.total / 1024 / 1024);
                sys_status.used_vram.set(vram_info.used / 1024 / 1024);

                sleep(time::Duration::from_secs(1)).await;
            }
        });
    });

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
                    "FPS: {cap_status.fps}"
                    br {  }
                    "Latency: {cap_status.latency} ms"
                    br {  }
                    "Model Latency: {cap_status.model_latency} ms"
                    br {  }
                    "Memory: {sys_status.used_memory} / {sys_status.total_memory} MB"
                    br {  }
                    "VRAM: {sys_status.used_vram} / {sys_status.total_vram} MB"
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