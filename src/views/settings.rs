use crate::camera;
use crate::capture;
use crate::components::*;
use crate::config;
use crate::globals;
use crate::model;
use crate::notification::AppNotifications;
use crate::Route;
use dioxus::prelude::*;
use std::time;
use tokio::sync::oneshot;
use tokio::time::sleep;
use tracing::{error as log_error, warn};

#[component]
pub fn Settings() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| match evt.key() {
        Key::Escape => {
            nav.push(Route::Home {});
        }
        _ => {}
    };

    let mut devices = use_signal(|| vec![]);
    let mut supported_formats = use_signal(|| Vec::<String>::new());
    let mut current_format = use_signal(|| String::new());

    let mut windows = use_signal(|| Vec::<xcap::Window>::new());

    let cap_status = use_context::<globals::Cap>();
    let models_status = use_context::<globals::Models>();
    let mut config = use_context::<config::Config>();
    let mut temp_crop_coords = use_signal(|| (config.capture.crop_coords)());

    use_hook(|| {
        spawn(async move {
            loop {
                devices.set(camera::enumerate_devices());
                match xcap::Window::all() {
                    Ok(wins) => windows.set(wins),
                    Err(e) => {
                        warn!("Failed to enumerate windows: {}", e);
                    }
                }
                sleep(time::Duration::from_secs(1)).await;
            }
        })
    });

    use_effect(move || {
        if let Ok(mut cam) = camera::PlatformCamera::open(
            (config.capture.device_idx)(),
            (config.capture.resolution)(),
        ) {
            current_format.set(cam.current_format_string());
            if let Ok(fmts) = cam.enumerate_formats() {
                let fmt_strings: Vec<String> = fmts.iter().map(|f| f.to_string()).collect();
                supported_formats.set(fmt_strings);
            }
        }
    });

    rsx! {
        div {
            onmounted: move |evt| {
                _ = evt.set_focus(true);
            },
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            class: "page-container",

            h1 { class: "page-title", "Settings" }

            div {
                class: "card",
                div {
                    class: "grid-2",

                    div { class: "form-group",
                        label { class: "form-label", "Capture Source" }
                        select {
                            class: "form-control",
                            value: match (config.capture.source)() {
                                config::CaptureSource::Camera => "Camera",
                                config::CaptureSource::Window => "Window",
                            },
                            onchange: move |evt| {
                                let src = if evt.value() == "Window" {
                                    config::CaptureSource::Window
                                } else {
                                    config::CaptureSource::Camera
                                };
                                let (reply_tx, reply_rx) = oneshot::channel();
                                let req = capture::CapRequest {
                                    command: capture::CapCommand::UpdateSource(src),
                                    reply: reply_tx
                                };
                                let _ = (cap_status.cmd_tx)().send(req);
                                config.capture.source.set(src);
                            },
                            option { value: "Camera", "Camera" }
                            option { value: "Window", "Window Capture" }
                        }
                    }

                    match (config.capture.source)() {
                        config::CaptureSource::Camera => rsx! {
                            div { class: "form-group",
                                label { class: "form-label", "Camera Device" }
                                select {
                                    class: "form-control",
                                    value: "{config.capture.device_idx}",
                                    onchange: move |evt| {
                                        let mut notifs = use_context::<AppNotifications>();
                                        match evt.value().parse::<usize>() {
                                            Ok(idx) => {
                                                spawn(async move {
                                                    let (reply_tx, reply_rx) = oneshot::channel();
                                                    let req = capture::CapRequest {
                                                        command: capture::CapCommand::UpdateDevice{device_idx: idx, resolution: (config.capture.resolution)()},
                                                        reply: reply_tx
                                                    };
                                                    let _ = (cap_status.cmd_tx)().send(req);
                                                    match reply_rx.await {
                                                        Ok(true) => {
                                                            config.capture.device_idx.set(idx);
                                                        }
                                                        Ok(false) => {
                                                        }
                                                        Err(_) => {
                                                        }
                                                    }
                                                });
                                            },
                                            Err(e) => {
                                                log_error!("Device index parse failed: {}", e);
                                                notifs.error(format!("Invalid device index: {}", evt.value()));
                                            }
                                        }
                                    },
                                    for device in devices.read().iter() {
                                        option { value: device.index, "{device.index} - {device.name}" }
                                    }
                                }
                            }

                            div { class: "form-group",
                                label { class: "form-label", "Pixel Format" }
                                select {
                                    class: "form-control",
                                    value: "{current_format}",
                                    onchange: move |evt| {
                                        let fmt = evt.value();
                                        spawn(async move {
                                            let (reply_tx, reply_rx) = oneshot::channel();
                                            let req = capture::CapRequest {
                                                command: capture::CapCommand::UpdateFormat(fmt.clone()),
                                                reply: reply_tx
                                            };
                                            let _ = (cap_status.cmd_tx)().send(req);
                                            match reply_rx.await {
                                                Ok(true) => {
                                                    current_format.set(fmt);
                                                }
                                                Ok(false) => {
                                                }
                                                Err(_) => {
                                                }
                                            }
                                        });
                                    },
                                    for fmt_str in supported_formats.read().iter() {
                                        option { value: "{fmt_str}", "{fmt_str}" }
                                    }
                                }
                            }
                        },
                        config::CaptureSource::Window => rsx! {
                            div { class: "form-group",
                                label { class: "form-label", "Target Window" }
                                select {
                                    class: "form-control",
                                    value: "{(config.capture.window_id)()}",
                                    onchange: move |evt| {
                                        if let Ok(wid) = evt.value().parse::<usize>() {
                                            let (reply_tx, reply_rx) = oneshot::channel();
                                            let req = capture::CapRequest {
                                                command: capture::CapCommand::UpdateWindow(wid),
                                                reply: reply_tx
                                            };
                                            let _ = (cap_status.cmd_tx)().send(req);
                                            config.capture.window_id.set(wid as usize);
                                        }
                                    },
                                    for win in windows.read().iter() {
                                        option {
                                            value: "{win.id().unwrap_or_default()}",
                                            "{win.title().unwrap_or_default()}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div {
                class: "card",
                div { class: "form-group",
                    label { class: "form-label", "Active Model" }
                    select {
                        class: "form-control",
                        value: "{config.view.settings.current_model}",
                        onchange: move |evt| {
                            let mut notifs = use_context::<AppNotifications>();
                            match model::Model::new(evt.value().into(), (models_status.tensorrt_cache_path)(), Some((models_status.onnx_lib_path)())) {
                                Ok(new_model) => {
                                    let (reply_tx, reply_rx) = oneshot::channel();
                                    let req = capture::CapRequest {
                                        command: capture::CapCommand::UpdateModel(new_model),
                                        reply: reply_tx
                                    };
                                    let _ = (cap_status.cmd_tx)().send(req);
                                    config.view.settings.current_model.set(evt.value());
                                },
                                Err(e) => {
                                    log_error!("Model switch failed: {}", e);
                                    notifs.error(format!("Failed to load model: {}", e));
                                }
                            }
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

                div { class: "form-group",
                    label { class: "form-label", "Dual Display Mode" }
                    Switch {
                        checked: (config.view.home.dual_display)(),
                        on_checked_change: move |value| { config.view.home.dual_display.set(value); },
                        SwitchThumb {}
                    }
                }
            }

            div {
                class: "card",
                label { class: "form-label", "Crop Area (TL & BR)" }

                div {
                    style: "display: flex; gap: 15px; align-items: flex-end;",

                    div {
                        class: "grid-4",
                        input { class: "form-control", r#type: "number", placeholder: "X1", value: "{(temp_crop_coords)().0.0}", oninput: move |evt| {
                            if let Ok(val) = evt.value().parse::<i64>() {
                                temp_crop_coords.write().0.0 = val;
                            }
                        }}
                        input { class: "form-control", r#type: "number", placeholder: "Y1", value: "{(temp_crop_coords)().0.1}", oninput: move |evt| {
                            if let Ok(val) = evt.value().parse::<i64>() {
                                temp_crop_coords.write().0.1 = val;
                            }
                        }}
                        input { class: "form-control", r#type: "number", placeholder: "X2", value: "{(temp_crop_coords)().1.0}", oninput: move |evt| {
                            if let Ok(val) = evt.value().parse::<i64>() {
                                temp_crop_coords.write().1.0 = val;
                            }
                        }}
                        input { class: "form-control", r#type: "number", placeholder: "Y2", value: "{(temp_crop_coords)().1.1}", oninput: move |evt| {
                            if let Ok(val) = evt.value().parse::<i64>() {
                                temp_crop_coords.write().1.1 = val;
                            }
                        }}
                    }

                    button {
                        class: "btn btn-primary",
                        onclick: move |_| {
                            let new_coords = (temp_crop_coords)();

                            let (reply_tx, reply_rx) = oneshot::channel();
                            let req = capture::CapRequest {
                                command: capture::CapCommand::UpdateCrop(new_coords),
                                reply: reply_tx
                            };
                            let _ = (cap_status.cmd_tx)().send(req);

                            config.capture.crop_coords.set(new_coords);
                        },
                        "Apply Crop"
                    }
                }
            }
        }
    }
}
