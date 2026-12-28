use super::tools_window::ModelLibrary;
use crate::notification::AppNotifications;
use dioxus::prelude::*;
use std::fs;
use std::path::PathBuf;
use tracing::{error as log_error, info};

#[component]
pub fn Models() -> Element {
    let library = use_context::<ModelLibrary>();
    let mut model_folders = use_signal(|| library.initial_models.clone());
    let mut onnx_path = use_signal(|| None::<PathBuf>);
    let mut data_path = use_signal(|| None::<PathBuf>);
    let mut custom_name = use_signal(|| String::new());
    let pick_onnx = move |_| {
        spawn(async move {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Please select .onnx model architecture file")
                .add_filter("ONNX Model", &["onnx"])
                .pick_file()
                .await
            {
                onnx_path.set(Some(file.path().to_path_buf()));
            }
        });
    };
    let pick_data = move |_| {
        spawn(async move {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Please select .onnx.data weights file")
                .add_filter("ONNX External Data", &["onnx.data", "data", "weight"])
                .pick_file()
                .await
            {
                data_path.set(Some(file.path().to_path_buf()));
            }
        });
    };
    let existing_names: Vec<String> = model_folders
        .read()
        .iter()
        .map(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    let proposed_name = if let Some(onnx) = onnx_path.read().as_ref() {
        let input_name = custom_name.read().trim().to_string();
        if input_name.is_empty() {
            onnx.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        } else {
            input_name
        }
    } else {
        String::new()
    };
    let is_duplicate = !proposed_name.is_empty() && existing_names.contains(&proposed_name);
    let can_import = onnx_path.read().is_some() && !is_duplicate;
    let do_import = move |_| {
        if !can_import {
            return;
        }
        let mut notifs = use_context::<AppNotifications>();
        let final_name = proposed_name.clone();
        let mut target_dir = library.directory.clone();
        target_dir.push(&final_name);
        if let Err(e) = fs::create_dir_all(&target_dir) {
            log_error!("Failed to create model directory: {}", e);
            notifs.error(format!("Failed to create model directory: {}", e));
            return;
        }
        if let Some(onnx) = onnx_path.read().as_ref() {
            let mut target_onnx = target_dir.clone();
            target_onnx.push(final_name.clone() + ".onnx");
            if let Err(e) = fs::copy(onnx, &target_onnx) {
                log_error!("Failed to copy .onnx file: {}", e);
                notifs.error(format!("Failed to copy .onnx file: {}", e));
                return;
            }
            info!("Model architecture imported: {:?}", target_onnx);
        }
        if let Some(data) = data_path.read().as_ref() {
            if let Some(file_name) = data.file_name() {
                let mut target_data = target_dir.clone();
                target_data.push(file_name);
                if let Err(e) = fs::copy(data, &target_data) {
                    log_error!("Failed to copy .onnx.data file: {}", e);
                    notifs.error(format!("Failed to copy weights file: {}", e));
                    return;
                }
                info!("Model weights imported: {:?}", target_data);
            } else {
                notifs.warning("Invalid weights filename, skipped".to_string());
            }
        }
        notifs.info(format!("Model '{}' imported successfully", final_name));
        model_folders.write().push(target_dir.clone());
        let _ = library.imported.send(target_dir);
        onnx_path.set(None);
        data_path.set(None);
        custom_name.set(String::new());
    };
    rsx! {
        div { class: "model-management",
            div { class: "model-layout",
                div { class: "card",
                    h2 { style: "margin-top: 0; font-size: 18px; color: var(--text-muted); border-bottom: 1px solid var(--border-color); padding-bottom: 15px;",
                        "Imported Models"
                    }
                    ul { class: "model-list",
                        if model_folders.read().is_empty() {
                            li { class: "empty-state",
                                "No models imported yet. Add an ONNX model to get started."
                            }
                        }
                        for (idx, path) in model_folders.read().iter().enumerate() {
                            li { class: "model-list-item",
                                "{idx + 1}. {path.file_name().unwrap_or_default().to_string_lossy()}"
                            }
                        }
                    }
                }
                div {
                    class: "card",
                    style: "display: flex; flex-direction: column; gap: 20px;",
                    h2 { style: "margin-top: 0; font-size: 18px; color: var(--text-muted); border-bottom: 1px solid var(--border-color); padding-bottom: 15px;",
                        "Import New Model"
                    }
                    div { class: "form-group",
                        label { class: "form-label", "1. Select Architecture File (.onnx)" }
                        div { style: "display: flex; gap: 15px; align-items: center;",
                            button {
                                class: "btn btn-primary",
                                aria_label: "Browse ONNX model",
                                onclick: pick_onnx,
                                "Browse..."
                            }
                            if let Some(path) = onnx_path.read().as_ref() {
                                span { style: "color: var(--success); font-size: 14px;",
                                    "✓ {path.file_name().unwrap_or_default().to_string_lossy()}"
                                }
                            }
                        }
                    }
                    div { class: "form-group",
                        label { class: "form-label", "2. Select Weights File (.data) - Optional" }
                        p { style: "margin: 0 0 10px 0; font-size: 12px; color: var(--text-muted);",
                            "Only required if your model is split into two files."
                        }
                        div { style: "display: flex; gap: 15px; align-items: center;",
                            button {
                                class: "btn btn-primary",
                                aria_label: "Browse model weights",
                                onclick: pick_data,
                                "Browse..."
                            }
                            if let Some(path) = data_path.read().as_ref() {
                                span { style: "color: var(--success); font-size: 14px;",
                                    "✓ {path.file_name().unwrap_or_default().to_string_lossy()}"
                                }
                            }
                        }
                    }
                    div { class: "form-group",
                        label { class: "form-label", r#for: "model-name", "3. Custom Model Name (Optional)" }
                        input {
                            id: "model-name",
                            class: "form-control",
                            style: if is_duplicate { "border-color: var(--danger); box-shadow: 0 0 0 2px rgba(239,68,68,0.2);" } else { "" },
                            r#type: "text",
                            placeholder: "Leave blank to use original filename...",
                            value: "{custom_name}",
                            oninput: move |evt| custom_name.set(evt.value()),
                        }
                        if is_duplicate {
                            p { style: "color: var(--danger); font-size: 13px; margin-top: 8px;",
                                "❌ A model with this name already exists."
                            }
                        }
                    }
                    button {
                        class: "btn",
                        style: format!(
                            "
                                                margin-top: auto; padding: 15px; font-size: 16px; letter-spacing: 0.5px;
                                                background-color: {}; color: {}; cursor: {};
                                            ",
                            if can_import { "var(--success)" } else { "var(--bg-surface-hover)" },
                            if can_import { "white" } else { "var(--text-muted)" },
                            if can_import { "pointer" } else { "not-allowed" },
                        ),
                        disabled: !can_import,
                        onclick: do_import,
                        if is_duplicate {
                            "Name Conflict"
                        } else if can_import {
                            "📥 Import Model"
                        } else {
                            "Please complete Step 1 first"
                        }
                    }
                }
            }
        }
    }
}
