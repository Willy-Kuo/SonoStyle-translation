use crate::camera;
use crate::capture;
use crate::components::*;
use crate::config;
use crate::globals;
use crate::model;
use crate::notification::AppNotifications;
use dioxus::prelude::*;
use std::time;
use tokio::sync::oneshot;
use tokio::time::sleep;
use tracing::{error as log_error, warn};

#[component]
pub fn Settings(on_open_tools: EventHandler<()>) -> Element {
    let mut panel_active = use_signal(|| false);
    let mut devices = use_signal(|| vec![]);
    let mut windows = use_signal(|| Vec::<xcap::Window>::new());
    let cap_status = use_context::<globals::Cap>();
    let supported_formats = cap_status.supported_formats;
    let current_format = cap_status.current_format;
    let models_status = use_context::<globals::Models>();
    let mut config = use_context::<config::Config>();
    let mut temp_crop_coords = use_signal(|| (config.capture.crop_coords)());

    // Device discovery is only needed while the controls are in use.
    use_hook(|| {
        spawn(async move {
            loop {
                if *panel_active.peek() {
                    devices.set(camera::enumerate_devices());
                    if *config.capture.source.peek() == config::CaptureSource::Window {
                        match xcap::Window::all() {
                            Ok(wins) => windows.set(wins),
                            Err(e) => warn!("Failed to enumerate windows: {}", e),
                        }
                    }
                }
                sleep(time::Duration::from_secs(1)).await;
            }
        })
    });

    rsx! {
        section {
            class: "edge-dock settings-dock",
            aria_label: "Capture settings",
            onmouseenter: move |_| panel_active.set(true),
            onmouseleave: move |_| panel_active.set(false),
            onfocusin: move |_| panel_active.set(true),
            onfocusout: move |_| panel_active.set(false),
            button {
                class: "edge-trigger settings-trigger",
                aria_label: "Show capture settings",
                aria_controls: "settings-bar",
            }
            div { id: "settings-bar", class: "settings-bar edge-panel",
                div { class: "settings-primary",
                    div { class: "form-group",
                        label { class: "form-label", r#for: "capture-source", "Source" }
                        select {
                            class: "form-control",
                            id: "capture-source",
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
                                let (reply_tx, _reply_rx) = oneshot::channel();
                                let req = capture::CapRequest {
                                    command: capture::CapCommand::UpdateSource(src),
                                    reply: reply_tx,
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
                                label { class: "form-label", r#for: "capture-device", "Camera" }
                                select {
                                    class: "form-control",
                                    id: "capture-device",
                                    value: "{config.capture.device_idx}",
                                    onchange: move |evt| {
                                        let mut notifs = use_context::<AppNotifications>();
                                        match evt.value().parse::<usize>() {
                                            Ok(idx) => {
                                                spawn(async move {
                                                    let (reply_tx, reply_rx) = oneshot::channel();
                                                    let req = capture::CapRequest {
                                                        command: capture::CapCommand::UpdateDevice {
                                                            device_idx: idx,
                                                            resolution: (config.capture.resolution)(),
                                                        },
                                                        reply: reply_tx,
                                                    };
                                                    let _ = (cap_status.cmd_tx)().send(req);
                                                    match reply_rx.await {
                                                        Ok(true) => {
                                                            config.capture.device_idx.set(idx);
                                                        }
                                                        Ok(false) => {}
                                                        Err(_) => {}
                                                    }
                                                });
                                            }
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
                                label { class: "form-label", r#for: "capture-format", "Format" }
                                select {
                                    class: "form-control",
                                    id: "capture-format",
                                    value: "{current_format}",
                                    disabled: supported_formats.read().is_empty(),
                                    onchange: move |evt| {
                                        let fmt = evt.value();
                                        let (reply_tx, _reply_rx) = oneshot::channel();
                                        let req = capture::CapRequest {
                                            command: capture::CapCommand::UpdateFormat(fmt),
                                            reply: reply_tx,
                                        };
                                        // The capture worker publishes the actual format after
                                        // switching or restoring it; the UI never opens the device.
                                        let _ = (cap_status.cmd_tx)().send(req);
                                    },
                                    if supported_formats.read().is_empty() {
                                        option { value: "", "Camera unavailable" }
                                    }
                                    for fmt_str in supported_formats.read().iter() {
                                        option { value: "{fmt_str}", "{fmt_str}" }
                                    }
                                }
                            }
                        },
                        config::CaptureSource::Window => rsx! {
                            div { class: "form-group",
                                label { class: "form-label", r#for: "capture-window", "Target window" }
                                select {
                                    class: "form-control",
                                    id: "capture-window",
                                    value: "{(config.capture.window_id)()}",
                                    onchange: move |evt| {
                                        if let Ok(wid) = evt.value().parse::<usize>() {
                                            let (reply_tx, _reply_rx) = oneshot::channel();
                                            let req = capture::CapRequest {
                                                command: capture::CapCommand::UpdateWindow(wid),
                                                reply: reply_tx,
                                            };
                                            let _ = (cap_status.cmd_tx)().send(req);
                                            config.capture.window_id.set(wid as usize);
                                        }
                                    },
                                    for win in windows.read().iter() {
                                        option { value: "{win.id().unwrap_or_default()}", "{win.title().unwrap_or_default()}" }
                                    }
                                }
                            }
                        },
                    }
                    div { class: "form-group model-control",
                        label { class: "form-label", r#for: "active-model", "Active model" }
                        select {
                            class: "form-control",
                            id: "active-model",
                            value: "{config.view.settings.current_model}",
                            onchange: move |evt| {
                                let mut notifs = use_context::<AppNotifications>();
                                match model::Model::new(
                                    evt.value().into(),
                                    (models_status.tensorrt_cache_path)(),
                                    Some((models_status.onnx_lib_path)()),
                                ) {
                                    Ok(new_model) => {
                                        let (reply_tx, _reply_rx) = oneshot::channel();
                                        let req = capture::CapRequest {
                                            command: capture::CapCommand::UpdateModel(new_model),
                                            reply: reply_tx,
                                        };
                                        let _ = (cap_status.cmd_tx)().send(req);
                                        config.view.settings.current_model.set(evt.value());
                                    }
                                    Err(e) => {
                                        log_error!("Model switch failed: {}", e);
                                        notifs.error(format!("Failed to load model: {}", e));
                                    }
                                }
                            },
                            for path in models_status.model_folder_paths.read().iter() {
                                if let (Some(folder_path), Some(folder_name)) = (path.to_str(), path.file_name()) {
                                    option { value: "{folder_path}/{folder_name.to_string_lossy()}.onnx",
                                        "{folder_name.to_string_lossy()}"
                                    }
                                }
                            }
                        }
                    }
                    div { class: "form-group display-control",
                        label { class: "form-label", id: "dual-display-label", "Dual display" }
                        Switch {
                            aria_labelledby: "dual-display-label",
                            checked: (config.view.home.dual_display)(),
                            on_checked_change: move |value| {
                                config.view.home.dual_display.set(value);
                            },
                            SwitchThumb {}
                        }
                    }
                    button {
                        class: "btn btn-secondary tools-window-button",
                        title: "Open model import and system logs in a separate window",
                        onclick: move |_| on_open_tools.call(()),
                        "Models & Logs"
                        span { aria_hidden: "true", "↗" }
                    }
                }
                div { class: "settings-secondary",
                    span { class: "crop-label", "Crop (X1, Y1 → X2, Y2)" }
                    div { class: "crop-inputs",
                        input {
                            class: "form-control",
                            r#type: "number",
                            placeholder: "X1",
                            aria_label: "Crop left X",
                            title: "Crop left X",
                            value: "{(temp_crop_coords)().0.0}",
                            oninput: move |evt| {
                                if let Ok(val) = evt.value().parse::<i64>() {
                                    temp_crop_coords.write().0.0 = val;
                                }
                            },
                        }
                        input {
                            class: "form-control",
                            r#type: "number",
                            placeholder: "Y1",
                            aria_label: "Crop top Y",
                            title: "Crop top Y",
                            value: "{(temp_crop_coords)().0.1}",
                            oninput: move |evt| {
                                if let Ok(val) = evt.value().parse::<i64>() {
                                    temp_crop_coords.write().0.1 = val;
                                }
                            },
                        }
                        input {
                            class: "form-control",
                            r#type: "number",
                            placeholder: "X2",
                            aria_label: "Crop right X",
                            title: "Crop right X",
                            value: "{(temp_crop_coords)().1.0}",
                            oninput: move |evt| {
                                if let Ok(val) = evt.value().parse::<i64>() {
                                    temp_crop_coords.write().1.0 = val;
                                }
                            },
                        }
                        input {
                            class: "form-control",
                            r#type: "number",
                            placeholder: "Y2",
                            aria_label: "Crop bottom Y",
                            title: "Crop bottom Y",
                            value: "{(temp_crop_coords)().1.1}",
                            oninput: move |evt| {
                                if let Ok(val) = evt.value().parse::<i64>() {
                                    temp_crop_coords.write().1.1 = val;
                                }
                            },
                        }
                    }
                    button {
                        class: "btn btn-primary",
                        onclick: move |_| {
                            let new_coords = (temp_crop_coords)();
                            let (reply_tx, _reply_rx) = oneshot::channel();
                            let req = capture::CapRequest {
                                command: capture::CapCommand::UpdateCrop(new_coords),
                                reply: reply_tx,
                            };
                            let _ = (cap_status.cmd_tx)().send(req);
                            config.capture.crop_coords.set(new_coords);
                        },
                        "Apply Crop"
                    }
                    span { class: "edge-tip", "Tab for controls · Esc to return to video" }
                }
            }
        }
    }
}
