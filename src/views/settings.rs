use dioxus::prelude::*;
use v4l::context;
use crate::Route;
use crate::globals;
use crate::config;
use crate::capture;
use tokio::time::sleep;
use std::time;
use crate::components::*;

#[component]
pub fn Settings() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        match evt.key() {
            Key::Escape => {
                nav.push(Route::Home {  });
            },
            _ => {}
        }
    };

    let mut devices = use_signal(|| vec![]);

    use_hook(|| {
        spawn(async move {
            loop {
                devices.set(context::enum_devices());
                sleep(time::Duration::from_secs(1)).await;
            }
        })
    });

    let mut cap_status = use_context::<globals::Cap>();
    let mut config = use_context::<config::Config>();

    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "width: 100vw; height: 100vh; display: flex; flex-direction: column; overflow: hidden;",
            div{
                h1 { 
                    "General"
                }
                p {
                    "Device Index"
                    select {
                        value: "{config.capture.device_idx}",
                        onchange: move |evt| {
                            config.capture.device_idx.set(evt.value().parse::<usize>().expect(""));
                            let _ = (cap_status.cmd_tx)().send(capture::CapCommand::UpdateDevice{device_idx: (config.capture.device_idx)(), size: (config.capture.size)()});
                        },
                        for device in devices.read().iter(){
                            option { 
                                value: device.index(),
                                "{device.index()} - {device.name().unwrap_or_default()}"
                            }
                        }
                    }
                }
                p {
                    "Dual Display"
                    Switch {
                        checked: (config.view.home.dual_display)(),
                        aria_label: "Switch Demo",
                        on_checked_change: move |value| {
                            config.view.home.dual_display.set(value);
                        },
                        SwitchThumb {}
                    }
                }
                p {
                    "Model"
                    // select {
                    //     value: "{}",
                    //     onchange: move |evt| {
                            
                    //     },
                    //     for  in {
                    //         option { 
                    //             value: ,
                    //             ""
                    //         }
                    //     }
                    // }
                }
            }
        }
    }
}