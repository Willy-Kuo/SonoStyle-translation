use super::tools_window::{LibraryEvent, ModelLibrary};
use crate::{
    components::TimeGapSelect,
    globals::ActiveModel,
    model_config::{import_model, model_path, valid_model_name, ModelConfig, CONFIG_NAME},
    notification::AppNotifications,
};
use dioxus::prelude::*;
use std::path::{Path, PathBuf};
use tracing::{error as log_error, info};

#[component]
pub fn Models() -> Element {
    let library = use_context::<ModelLibrary>();
    let mut folders = use_signal(|| library.initial_models.clone());
    let mut active = use_signal(|| library.active.borrow().clone());
    let mut selected = use_signal(|| {
        active
            .peek()
            .as_ref()
            .map(|m| m.folder.clone())
            .filter(|path| folders.peek().contains(path))
            .or_else(|| folders.peek().first().cloned())
    });
    let mut importing = use_signal(|| selected.peek().is_none());
    use_hook(move || {
        let mut updates = library.active;
        spawn(async move {
            while updates.changed().await.is_ok() {
                active.set(updates.borrow_and_update().clone());
            }
        })
    });

    rsx! {
        div { class: "model-layout",
            aside { class: "card model-sidebar",
                div { class: "model-heading",
                    h2 { "Models" }
                    span { class: "model-count", "{folders.read().len()}" }
                }
                ul { class: "model-list",
                    if folders.read().is_empty() {
                        li { class: "empty-state", "Import an ONNX file to get started." }
                    }
                    for folder in folders.read().iter() {
                        li { key: "{folder.display()}",
                            button {
                                class: "model-list-item",
                                aria_pressed: !importing() && selected.read().as_ref() == Some(folder),
                                aria_controls: "model-details",
                                onclick: {
                                    let folder = folder.clone();
                                    move |_| {
                                        selected.set(Some(folder.clone()));
                                        importing.set(false);
                                    }
                                },
                                span { "{folder.file_name().unwrap_or_default().to_string_lossy()}" }
                                if active.read().as_ref().is_some_and(|m| m.folder == *folder) {
                                    span { class: "active-label", "Active" }
                                }
                            }
                        }
                    }
                }
                button {
                    class: "btn btn-secondary import-toggle",
                    aria_pressed: importing(),
                    aria_controls: "model-import",
                    onclick: move |_| importing.set(true),
                    "+ Import model"
                }
            }
            div { class: "model-panel",
                section { id: "model-details", hidden: importing(),
                    if let Some(folder) = selected() {
                        ModelDetails { key: "{folder.display()}", folder: folder.clone(), active }
                    }
                }
                section { id: "model-import", hidden: !importing(),
                    ImportModel {
                        on_import: move |folder: PathBuf| {
                            folders.write().push(folder.clone());
                            selected.set(Some(folder.clone()));
                            importing.set(false);
                            let _ = library.events.send(LibraryEvent::Imported(folder));
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ModelDetails(folder: PathBuf, active: Signal<Option<ActiveModel>>) -> Element {
    let library = use_context::<ModelLibrary>();
    let path = folder.clone();
    let mut details = use_resource(move || {
        // A change in the capture window can also update this model's saved choice.
        let _ = active.read();
        let folder = path.clone();
        let runtime = library.runtime.clone();
        async move {
            tokio::task::spawn_blocking(move || ModelConfig::open(&folder, &runtime))
                .await
                .map_err(|e| e.to_string())
                .and_then(|result| result.map_err(|e| format!("{e:#}")))
        }
    });
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let config_path = folder.join(CONFIG_NAME);
    let model_file = model_path(&folder);
    let current = active().filter(|m| m.folder == folder);
    let reload = {
        let folder = folder.clone();
        let events = library.events.clone();
        move |_| {
            // A user can also edit the selection in model.toml while the model is running.
            if let Ok(config) = ModelConfig::read(&folder) {
                if let Some(gap) = config.gap_settings() {
                    let _ =
                        events.send(LibraryEvent::TimeGapChanged(folder.clone(), gap.selection));
                }
            }
            details.restart();
        }
    };
    let result = details.read();
    rsx! {
        article { class: "card model-details",
            div { class: "model-heading",
                h2 { "{name}" }
                button {
                    class: "btn btn-secondary reload-model",
                    title: "Read the saved settings again",
                    onclick: reload,
                    "Reload settings"
                }
            }
            match &*result {
                None => rsx! { p { class: "empty-state", role: "status", "Reading model details…" } },
                Some(Err(error)) => rsx! {
                    p { class: "form-error", role: "alert", "Could not read model settings. {error}" }
                },
                Some(Ok(config)) => {
                    let gap = match &current {
                        Some(model) => model.gap,
                        None => config.gap_settings(),
                    };
                    let kind = match config.inputs.len() {
                        1 => "Single frame",
                        2 => "Temporal",
                        _ => "Unsupported input count",
                    };
                    let target = folder.clone();
                    rsx! {
                        div { class: "model-summary",
                            span { class: "model-kind", "{kind}" }
                            if let Some(producer) = &config.producer {
                                span { "Exported by {producer}" }
                            }
                        }
                        if let Some(settings) = gap {
                            div { class: "model-gap",
                                TimeGapSelect {
                                    settings,
                                    on_change: move |gap| {
                                        if super::save_time_gap(&target, gap) {
                                            let _ = library.events.send(LibraryEvent::TimeGapChanged(target.clone(), gap));
                                            details.restart();
                                        }
                                    },
                                }
                                div { class: "model-gap-info",
                                    strong { "Support frame  t−{settings.effective()}" }
                                    if let Some(training) = settings.training {
                                        span { "Training gap  {training}" }
                                    } else {
                                        span { "No training gap supplied. Auto uses {settings.automatic()}." }
                                    }
                                    if current.is_some() {
                                        span { "Changes apply immediately." }
                                    } else {
                                        span { "Applies when this model is active." }
                                    }
                                }
                            }
                        }
                        for (label, tensors) in [("Inputs", &config.inputs), ("Outputs", &config.outputs)] {
                            section { class: "model-section",
                                h3 { "{label}" }
                                dl { class: "model-fields",
                                    for tensor in tensors {
                                        dt { "{tensor.name}" }
                                        dd { code { "{tensor.kind}" } }
                                    }
                                }
                            }
                        }
                        section { class: "model-section",
                            h3 { "Files" }
                            dl { class: "model-fields",
                                dt { "Model" }
                                dd { "{model_file.file_name().unwrap_or_default().to_string_lossy()}" }
                                for weights in &config.weights {
                                    dt { "Weights" }
                                    dd { "{weights}" }
                                }
                                dt { "Settings" }
                                dd { "{config_path.display()}" }
                            }
                        }
                        if !config.metadata.is_empty() {
                            details { class: "model-section model-metadata",
                                summary { "ONNX metadata ({config.metadata.len()})" }
                                dl { class: "model-fields",
                                    for (key, value) in config.metadata.iter() {
                                        dt { "{key}" }
                                        dd { "{value}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ImportModel(on_import: EventHandler<PathBuf>) -> Element {
    let library = use_context::<ModelLibrary>();
    let mut notifs = use_context::<AppNotifications>();
    let mut onnx_path = use_signal(|| None::<PathBuf>);
    let mut data_path = use_signal(|| None::<PathBuf>);
    let mut custom_name = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let pick_onnx = move |_| {
        spawn(async move {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Select ONNX model")
                .add_filter("ONNX Model", &["onnx"])
                .pick_file()
                .await
            {
                onnx_path.set(Some(file.path().to_path_buf()));
                data_path.set(None);
            }
        });
    };
    let pick_data = move |_| {
        spawn(async move {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Select external weights")
                .add_filter("ONNX External Data", &["onnx.data", "data", "weight"])
                .pick_file()
                .await
            {
                data_path.set(Some(file.path().to_path_buf()));
            }
        });
    };
    let name = custom_name.read().trim().to_owned();
    let name = if name.is_empty() {
        onnx_path
            .read()
            .as_deref()
            .and_then(Path::file_stem)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        name
    };
    let invalid = !name.is_empty() && !valid_model_name(&name);
    let duplicate = !invalid && !name.is_empty() && library.directory.join(&name).exists();
    let can_import =
        onnx_path.read().is_some() && !name.is_empty() && !invalid && !duplicate && !busy();
    let do_import = move |_| {
        if !can_import || *busy.peek() {
            return;
        }
        let Some(onnx) = onnx_path() else { return };
        let data = data_path();
        let name = name.clone();
        let directory = library.directory.clone();
        let runtime = library.runtime.clone();
        busy.set(true);
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                import_model(&directory, &name, &onnx, data.as_deref(), &runtime)
            })
            .await;
            busy.set(false);
            match result {
                Ok(Ok(folder)) => {
                    info!("Imported model into {}", folder.display());
                    notifs.info("Model imported successfully");
                    onnx_path.set(None);
                    data_path.set(None);
                    custom_name.set(String::new());
                    on_import.call(folder);
                }
                Ok(Err(e)) => {
                    log_error!("Model import failed: {e:#}");
                    notifs.error(format!("Model import failed: {e:#}"));
                }
                Err(e) => notifs.error(format!("Model import failed: {e}")),
            }
        });
    };
    rsx! {
        div { class: "card import-form",
            h2 { "Import model" }
            div { class: "form-group",
                span { class: "form-label", "ONNX model" }
                div { class: "file-picker",
                    button {
                        class: "btn btn-secondary", aria_label: "Browse ONNX model",
                        disabled: busy(), onclick: pick_onnx, "Browse…"
                    }
                    if let Some(path) = onnx_path.read().as_ref() {
                        span { "{path.file_name().unwrap_or_default().to_string_lossy()}" }
                    } else {
                        span { "Choose an .onnx file" }
                    }
                }
            }
            div { class: "form-group",
                span { class: "form-label", "External weights (optional)" }
                div { class: "file-picker",
                    button {
                        class: "btn btn-secondary", aria_label: "Browse model weights",
                        disabled: busy(), onclick: pick_data, "Browse…"
                    }
                    if let Some(path) = data_path.read().as_ref() {
                        span { "{path.file_name().unwrap_or_default().to_string_lossy()}" }
                        button {
                            class: "btn btn-secondary", disabled: busy(),
                            onclick: move |_| data_path.set(None), "Clear"
                        }
                    } else {
                        span { "For models with a separate data file" }
                    }
                }
            }
            div { class: "form-group",
                label { class: "form-label", r#for: "model-name", "Model name (optional)" }
                input {
                    id: "model-name", class: "form-control", r#type: "text",
                    aria_invalid: invalid || duplicate, disabled: busy(),
                    placeholder: "Use the original filename",
                    value: "{custom_name}",
                    oninput: move |evt| custom_name.set(evt.value()),
                }
                if duplicate {
                    p { class: "form-error", "A model with this name already exists." }
                } else if invalid {
                    p { class: "form-error", "Enter a folder name without path separators." }
                }
            }
            button {
                class: "btn btn-primary",
                disabled: !can_import,
                onclick: do_import,
                if busy() { "Importing…" } else { "Import model" }
            }
        }
    }
}
