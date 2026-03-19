use dioxus::prelude::*;
use v4l::{
    context,
    video::Capture
};
use crate::Route;
use crate::globals;
use crate::config;
use crate::capture;
use crate::model;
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
    let mut supported_formats = use_signal(|| Vec::<String>::new());
    let mut current_format = use_signal(|| String::new());

    let cap_status = use_context::<globals::Cap>();
    let models_status = use_context::<globals::Models>();
    let mut config = use_context::<config::Config>();
    let mut temp_crop_coords = use_signal(|| (config.capture.crop_coords)());

    use_hook(|| {
        spawn(async move {
            loop {
                devices.set(context::enum_devices());
                sleep(time::Duration::from_secs(1)).await;
            }
        })
    });

    use_effect(move || {
        if let Ok(dev) = v4l::Device::new((config.capture.device_idx)()) {
            if let Ok(fmts) = dev.enum_formats() {
                let fmt_strings = fmts.into_iter().map(|f| f.fourcc.to_string()).collect();
                supported_formats.set(fmt_strings);
                if let Ok(fmt) = dev.format() {
                    current_format.set(fmt.fourcc.to_string());
                }
            }
        }
    });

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
                            let _ = (cap_status.cmd_tx)().send(capture::CapCommand::UpdateDevice{device_idx: (config.capture.device_idx)(), resolution: (config.capture.resolution)()});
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
                    "Pixel Format"
                    select {
                        value: "{current_format}",
                        onchange: move |evt| {
                            let mut format_arr = [0u8; 4];
                            let bytes = evt.value();
                            let len = bytes.len().min(4);
                            format_arr[..len].copy_from_slice(&bytes.as_bytes()[..len]);

                            let _ = (cap_status.cmd_tx)().send(capture::CapCommand::UpdateCapFmt { 
                                image_format: format_arr, 
                                resolution: (config.capture.resolution)() 
                            });
                            current_format.set(bytes);
                        },
                        for fmt_str in supported_formats.read().iter() {
                            option { 
                                value: "{fmt_str}",
                                "{fmt_str}"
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
                    select {
                        value: "{config.view.settings.current_model}",
                        onchange: move |evt| {
                            let _ = (cap_status.cmd_tx)().send(capture::CapCommand::UpdateModel(model::Model::new(evt.value()).unwrap()));
                            config.view.settings.current_model.set(evt.value());
                        },
                        for path in models_status.model_folder_paths.read().iter() {
                            if let (Some(folder_path), Some(folder_name)) = (path.to_str(), path.file_name()) {
                                option {
                                    value: "{folder_path}/{folder_name.to_string_lossy()}.onnx",
                                    "{folder_name.to_string_lossy()}"
                                }
                            }
                        }
                    }
                }
                p { "Crop Area" }
                div {
                    style: "display: flex; gap: 15px; align-items: stretch;",

                    div {
                        style: "display: flex; flex-direction: column; gap: 10px; padding: 10px; border: 1px solid #555; border-radius: 4px;",
                        
                        div {
                            style: "display: flex; gap: 10px; align-items: center;",
                            span { style: "width: 60px; font-size: 0.8em;", "TL(x1, y1):" }
                            input {
                                r#type: "number",
                                style: "width: 70px; padding: 5px;",
                                placeholder: "x1",
                                value: "{(temp_crop_coords)().0.0}",
                                oninput: move |evt| {
                                    if let Ok(val) = evt.value().parse::<i64>() {
                                        temp_crop_coords.write().0.0 = val;
                                    }
                                }
                            }
                            input {
                                r#type: "number",
                                style: "width: 70px; padding: 5px;",
                                placeholder: "y1",
                                value: "{(temp_crop_coords)().0.1}",
                                oninput: move |evt| {
                                    if let Ok(val) = evt.value().parse::<i64>() {
                                        temp_crop_coords.write().0.1 = val;
                                    }
                                }
                            }
                        }

                        div {
                            style: "display: flex; gap: 10px; align-items: center;",
                            span { style: "width: 62px; font-size: 0.8em;", "BR(x2, y2):" }
                            input {
                                r#type: "number",
                                style: "width: 70px; padding: 5px;",
                                placeholder: "x2",
                                value: "{(temp_crop_coords)().1.0}",
                                oninput: move |evt| {
                                    if let Ok(val) = evt.value().parse::<i64>() {
                                        temp_crop_coords.write().1.0 = val;
                                    }
                                }
                            }
                            input {
                                r#type: "number",
                                style: "width: 70px; padding: 5px;",
                                placeholder: "y2",
                                value: "{(temp_crop_coords)().1.1}",
                                oninput: move |evt| {
                                    if let Ok(val) = evt.value().parse::<i64>() {
                                        temp_crop_coords.write().1.1 = val;
                                    }
                                }
                            }
                        }
                    }

                    button {
                        style: "padding: 0 20px; background-color: #000000; color: white; border: none; border-radius: 4px; cursor: pointer; font-weight: bold;",
                        onclick: move |_| {
                            let new_coords = (temp_crop_coords)();
                            
                            config.capture.crop_coords.set(new_coords);
                            
                            let _ = (cap_status.cmd_tx)().send(capture::CapCommand::UpdateCrop(new_coords));
                        },
                        "Apply"
                    }
                }
            }
        }
    }
}