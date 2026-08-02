use tokio::sync::mpsc;
use tracing::{info, error as log_error};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use capture::Cap;
mod capture;

use dioxus::prelude::*;
use dioxus::desktop::{Config, WindowBuilder, LogicalSize};

use views::{Home, Navbar, Settings, Dashboard, Models};
use components::ToastContainer;
use notification::AppNotifications;
use log_buffer::{LogBuffer, BufferLayer};

mod components;
mod views;
mod globals;
mod config;
mod model;
mod error;
mod notification;
mod log_buffer;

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
const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
const THEME_CSS: Asset = asset!("/assets/dx-components-theme.css");

/// Global log buffer shared between the tracing layer and the UI.
static LOG_BUFFER: std::sync::OnceLock<LogBuffer> = std::sync::OnceLock::new();

fn main() {
    // Create the shared log buffer and install a layered subscriber.
    let log_buf = LogBuffer::new();
    LOG_BUFFER.set(log_buf.clone()).ok();

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer())
        .with(BufferLayer::new(log_buf))
        .init();

    info!("SonoStyle Translation starting...");

    let window = WindowBuilder::new()
        .with_inner_size(LogicalSize::new(1280.0, 720.0))
        .with_title("SonoStyle Translation");
    let config = Config::new()
        .with_window(window)
        .with_menu(None); 

    LaunchBuilder::new()
        .with_cfg(config)
        .launch(App);
}


#[component]
fn App() -> Element {
    let _ = globals::init_global_state();
    let _ = config::init_config_state("data/config.toml".to_string());

    // Provide the global log buffer as a Dioxus context for the dashboard.
    let log_buf = LOG_BUFFER.get().cloned().unwrap_or_else(LogBuffer::new);
    use_context_provider(|| log_buf);

    use_future(move || async move {
        let _config = use_context::<config::Config>();
        let mut cap_status = use_context::<globals::Cap>();
        let mut notifs = use_context::<AppNotifications>();

        let model_path = "G_AB.onnx".to_string();
        
        let model = match model::Model::new(model_path) {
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
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<capture::CapCommand>();
        let (tx, mut rx) = mpsc::unbounded_channel::<capture::CapMsg>();
        cap_status.cmd_tx.set(cmd_tx);

        cap.run(tx, cmd_rx);

        let mut status = use_context::<globals::Cap>();
        while let Some(msg) = rx.recv().await {
            match msg {
                capture::CapMsg::Frame(b64, b64_original) => {
                    status.predicted_image_src.set(b64);
                    status.original_image_src.set(b64_original);
                },
                capture::CapMsg::Error(err) => {
                    log_error!("Capture error: {}", err);
                    notifs.error(format!("Capture error: {}", err));
                },
                capture::CapMsg::Status { fps, latency, model_latency } => {
                    status.fps.set(fps);
                    status.latency.set(latency);
                    status.model_latency.set(model_latency);
                }
            }
        }
    });

    rsx! {
        document::Link { rel: "stylesheet", href: APP_CSS }
        document::Link { rel: "stylesheet", href: TAILWIND_CSS }
        document::Link { rel: "stylesheet", href: THEME_CSS }

        Router::<Route> {}
        ToastContainer {}
    }
}
