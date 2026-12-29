use std::path;

use tokio::sync::mpsc;
use tracing::{error as log_error, info};

use capture::Cap;
mod capture;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;

use components::ToastContainer;
use log_buffer::LogBuffer;
use notification::AppNotifications;
use views::Home;

mod bootstrap;
mod camera;
mod components;
mod config;
mod error;
mod globals;
mod log_buffer;
mod model;
mod model_config;
mod notification;
mod views;

const APP_CSS: Asset = asset!("/assets/styling/app.css");
const THEME_CSS: Asset = asset!("/assets/dx-components-theme.css");

/// Global log buffer shared between the tracing layer and the UI.
static LOG_BUFFER: std::sync::OnceLock<LogBuffer> = std::sync::OnceLock::new();

fn main() {
    bootstrap::AppEnvironment::new().setup_library_paths();

    // Create the shared log buffer and install a layered subscriber.
    let log_buf = bootstrap::setup_logging();
    LOG_BUFFER.set(log_buf).ok();

    info!("SonoStyle Translation starting...");

    let window = WindowBuilder::new()
        .with_inner_size(LogicalSize::new(1280.0, 720.0))
        .with_title("SonoStyle Translation");
    let config = Config::new().with_window(window).with_menu(None);

    LaunchBuilder::new().with_cfg(config).launch(App);
}

#[component]
fn App() -> Element {
    let _ = globals::init_global_state();
    let app_paths = use_context::<Signal<crate::bootstrap::AppEnvironment>>();
    let _ = config::init_config_state(
        app_paths()
            .data_dir
            .join("config.toml")
            .to_string_lossy()
            .to_string(),
    );

    // Share the log buffer with the separate model and diagnostics window.
    let log_buf = LOG_BUFFER.get().cloned().unwrap_or_else(LogBuffer::new);
    use_context_provider(|| log_buf);

    use_future(move || async move {
        let config = consume_context::<config::Config>();
        let models = consume_context::<globals::Models>();
        let saved = path::PathBuf::from((config.view.settings.current_model)());
        if saved.is_file() {
            activate_model(saved);
        } else if let Some(folder) = models.model_folder_paths.peek().first() {
            activate_model(model_config::model_path(folder));
        }
    });

    rsx! {
        document::Link { rel: "stylesheet", href: THEME_CSS }
        document::Link { rel: "stylesheet", href: APP_CSS }

        Home {}
        ToastContainer {}
    }
}

/// The first successful selection starts capture, including after an empty-library launch.
fn activate_model(path: path::PathBuf) {
    let models = consume_context::<globals::Models>();
    let mut status = consume_context::<globals::Cap>();
    let mut config = consume_context::<config::Config>();
    let mut notifs = consume_context::<AppNotifications>();
    let model = match model::Model::new(
        path.clone(),
        (models.tensorrt_cache_path)(),
        Some((models.onnx_lib_path)()),
    ) {
        Ok(model) => model,
        Err(e) => {
            log_error!("Model initialization failed: {e}");
            notifs.error(format!("Failed to load model: {e}"));
            return;
        }
    };
    let active = globals::ActiveModel {
        folder: model
            .model_path
            .parent()
            .unwrap_or(path::Path::new(""))
            .to_owned(),
        gap: model.temporal.as_ref().map(|t| t.settings),
    };
    if status.cmd_tx.peek().is_closed() {
        let cap = match Cap::new(model) {
            Ok(cap) => cap,
            Err(e) => {
                notifs.error(format!("Camera initialization failed: {e}"));
                return;
            }
        };
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (tx, mut rx) = mpsc::unbounded_channel();
        status.cmd_tx.set(cmd_tx);
        cap.run(tx, cmd_rx);
        spawn(async move {
            while let Some(msg) = rx.recv().await {
                match msg {
                    capture::CapMsg::Frame(b64, b64_original) => {
                        status.predicted_image_src.set(b64);
                        status.original_image_src.set(b64_original);
                    }
                    capture::CapMsg::Error(err) => {
                        log_error!("Capture error: {}", err);
                        notifs.error(format!("Capture error: {}", err));
                    }
                    capture::CapMsg::CameraFormats {
                        current_format,
                        supported_formats,
                    } => {
                        status.current_format.set(current_format);
                        status.supported_formats.set(supported_formats);
                    }
                    capture::CapMsg::Status {
                        fps,
                        latency,
                        model_latency,
                    } => {
                        status.fps.set(fps);
                        status.latency.set(latency);
                        status.model_latency.set(model_latency);
                    }
                }
            }
        });
    } else {
        let (reply, _) = tokio::sync::oneshot::channel();
        let request = capture::CapRequest {
            command: capture::CapCommand::UpdateModel(model),
            reply,
        };
        if status.cmd_tx.peek().send(request).is_err() {
            notifs.error("Could not switch models. Capture stopped.");
            return;
        }
    }
    status.active_model.set(Some(active));
    config
        .view
        .settings
        .current_model
        .set(path.to_string_lossy().into_owned());
}
