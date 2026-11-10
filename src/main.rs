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
use views::{Dashboard, Home, Models, Navbar, Settings};

mod bootstrap;
mod camera;
mod components;
mod config;
mod error;
mod globals;
mod log_buffer;
mod model;
mod notification;
mod views;

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Navbar)]
        #[route("/settings")]
        Settings {},

        #[route("/Dashboard")]
        Dashboard {},

        #[route("/models")]
        Models {},
    #[end_layout]

    #[route("/")]
    Home {}
}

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

    // Provide the global log buffer as a Dioxus context for the dashboard.
    let log_buf = LOG_BUFFER.get().cloned().unwrap_or_else(LogBuffer::new);
    use_context_provider(|| log_buf);

    use_future(move || async move {
        let config = use_context::<config::Config>();
        let models_status = use_context::<globals::Models>();
        let mut cap_status = use_context::<globals::Cap>();
        let mut notifs = use_context::<AppNotifications>();

        let mut model_path: path::PathBuf = path::PathBuf::new();
        let mut current_model = config.view.settings.current_model;
        if !path::Path::new(&(current_model)()).exists() {
            if let Some(model_folder_path) = (models_status.model_folder_paths)().first() {
                if let Some(model_file_name) = model_folder_path.file_name() {
                    model_path = model_folder_path
                        .join(model_file_name)
                        .with_extension("onnx");
                    current_model.set(model_path.to_string_lossy().to_string());
                }
            }
        } else {
            model_path.push(&(current_model)());
        }

        let model = match model::Model::new(
            model_path,
            (models_status.tensorrt_cache_path)(),
            Some((models_status.onnx_lib_path)()),
        ) {
            Ok(m) => m,
            Err(e) => {
                log_error!("Model initialization failed: {}", e);
                notifs.error(format!("Model initialization failed: {}", e));
                return;
            }
        };

        let cap = match Cap::new(model) {
            Ok(c) => c,
            Err(e) => {
                log_error!("Camera initialization failed: {}", e);
                notifs.error(format!("Camera initialization failed: {}", e));
                return;
            }
        };
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<capture::CapRequest>();
        let (tx, mut rx) = mpsc::unbounded_channel::<capture::CapMsg>();
        cap_status.cmd_tx.set(cmd_tx);

        cap.run(tx, cmd_rx);

        let mut status = use_context::<globals::Cap>();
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

    rsx! {
        document::Link { rel: "stylesheet", href: APP_CSS }
        document::Link { rel: "stylesheet", href: THEME_CSS }

        Router::<Route> {}
        ToastContainer {}
    }
}
