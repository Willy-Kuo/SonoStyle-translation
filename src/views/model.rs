use dioxus::prelude::*;
use crate::Route;
use crate::globals; 
use std::path::PathBuf;
use std::fs;

#[component]
pub fn Model() -> Element {
    let nav = use_navigator();
    let mut global_models = use_context::<globals::Models>();
    
    let mut onnx_path = use_signal(|| None::<PathBuf>);
    let mut data_path = use_signal(|| None::<PathBuf>);
    let mut custom_name = use_signal(|| String::new());

    let handle_keydown = move |evt: KeyboardEvent| {
        if evt.key() == Key::Escape {
            nav.push(Route::Home {  });
        }
    };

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

    let existing_names: Vec<String> = global_models.model_folder_paths.read().iter()
        .map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string())
        .collect();

    let proposed_name = if let Some(onnx) = onnx_path.read().as_ref() {
        let input_name = custom_name.read().trim().to_string();
        if input_name.is_empty() {
            onnx.file_stem().unwrap_or_default().to_string_lossy().to_string()
        } else {
            input_name
        }
    } else {
        String::new()
    };

    let is_duplicate = !proposed_name.is_empty() && existing_names.contains(&proposed_name);

    let can_import = onnx_path.read().is_some() && !is_duplicate;

    let do_import = move |_| {
        if !can_import { return; }
        
        let final_name = proposed_name.clone();

        let mut target_dir = global_models.models_folder_path.read().clone();
        target_dir.push(&final_name);
        
        if let Err(e) = fs::create_dir_all(&target_dir) {
            eprintln!("Failed to create model directory: {}", e);
            return; 
        }

        if let Some(onnx) = onnx_path.read().as_ref() {
            let mut target_onnx = target_dir.clone();
            target_onnx.push(final_name.clone()+".onnx");
            if let Err(e) = fs::copy(onnx, target_onnx) {
                eprintln!("Failed to copy .onnx: {}", e);
            }
        }

        if let Some(data) = data_path.read().as_ref() {
            let mut target_data = target_dir.clone();
            target_data.push(data.file_name().unwrap());
            if let Err(e) = fs::copy(data, target_data) {
                eprintln!("Failed to copy .onnx.data: {}", e);
            }
        }

        global_models.model_folder_paths.write().push(target_dir);

        onnx_path.set(None);
        data_path.set(None);
        custom_name.set(String::new());
    };

    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "width: 100vw; height: 100vh; display: flex; background-color: #1e1e1e; color: white;",
            
            div {
                style: "width: 30%; border-right: 1px solid #444; padding: 20px; overflow-y: auto;",
                h2 { style: "border-bottom: 1px solid #666; padding-bottom: 10px;", "Imported Models" }
                ul {
                    style: "list-style: none; padding: 0; display: flex; flex-direction: column; gap: 10px; margin-top: 15px;",
                    for (idx, path) in global_models.model_folder_paths.read().iter().enumerate() {
                        li {
                            style: "padding: 15px; background-color: #333; border-radius: 8px;",
                            "{idx + 1}. {path.file_name().unwrap_or_default().to_string_lossy()}"
                        }
                    }
                }
            }

            div {
                style: "width: 70%; padding: 40px; display: flex; flex-direction: column; gap: 20px;",
                h1 { "Import New Model" }
                
                div {
                    style: "padding: 20px; background-color: #2a2a2a; border-radius: 8px; border: 1px solid #555;",
                    div {
                        style: "display: flex; justify-content: space-between; align-items: center;",
                        p { style: "margin: 0; font-size: 1.1rem;", "1. Select Architecture File (.onnx)" }
                        button {
                            style: "padding: 8px 16px; cursor: pointer; background-color: #444; color: white; border: 1px solid #666; border-radius: 4px;",
                            onclick: pick_onnx,
                            "Browse..."
                        }
                    }
                    if let Some(path) = onnx_path.read().as_ref() {
                        p { style: "color: #4CAF50; font-size: 0.9rem; margin-top: 10px;", "Selected: {path.display()}" }
                    }
                }

                div {
                    style: "padding: 20px; background-color: #2a2a2a; border-radius: 8px; border: 1px solid #555;",
                    div {
                        style: "display: flex; justify-content: space-between; align-items: center;",
                        div {
                            p { style: "margin: 0; font-size: 1.1rem;", "2. Select Weights File (.data) - Optional" }
                            p { style: "margin: 5px 0 0 0; font-size: 0.85rem; color: #888;", "Only required if your model is split into two files." }
                        }
                        
                        button {
                            style: "padding: 8px 16px; cursor: pointer; background-color: #444; color: white; border: 1px solid #666; border-radius: 4px;",
                            onclick: pick_data,
                            "Browse..."
                        }
                    }
                    if let Some(path) = data_path.read().as_ref() {
                        p { style: "color: #4CAF50; font-size: 0.9rem; margin-top: 10px;", "Selected: {path.display()}" }
                    }
                }

                div {
                    style: format!("padding: 20px; background-color: #2a2a2a; border-radius: 8px; border: 1px solid {}; transition: border-color 0.2s;", 
                        if is_duplicate { "#ff5555" } else { "#555" } 
                    ),
                    p { style: "margin: 0 0 10px 0; font-size: 1.1rem;", "3. Custom Model Name (Optional)" }
                    input {
                        "type": "text",
                        placeholder: "Leave blank to use original filename...",
                        value: "{custom_name}",
                        oninput: move |evt| custom_name.set(evt.value().clone()),
                        style: "width: 100%; padding: 10px; border-radius: 4px; border: 1px solid #666; background-color: #1e1e1e; color: white; font-size: 1rem; box-sizing: border-box;"
                    }
                    
                    if is_duplicate {
                        p { style: "color: #ff7777; font-size: 0.9rem; margin: 10px 0 0 0;", "❌ A model with this name already exists. Please choose a different name." }
                    }
                }

                button {
                    style: format!("
                        margin-top: 10px; padding: 15px; font-size: 1.2rem; border-radius: 8px; border: none; font-weight: bold;
                        background-color: {}; color: {}; cursor: {}; transition: all 0.2s;
                    ", 
                        if can_import { "#4CAF50" } else { "#555" }, 
                        if can_import { "white" } else { "#888" },
                        if can_import { "pointer" } else { "not-allowed" }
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