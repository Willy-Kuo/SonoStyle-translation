use tokio::sync::mpsc;

use capture::Cap;
mod capture;

use dioxus::prelude::*;
use dioxus::desktop::{Config, WindowBuilder, LogicalSize};

use views::{Home, Navbar, Settings, Information, Model};

mod components;
mod views;
mod globals;
mod config;
mod model;

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Navbar)]
        #[route("/settings")]
        Settings {},
        
        #[route("/information")]
        Information {},

        #[route("/model")]
        Model {},
    #[end_layout]

    #[route("/")]
    Home {}
}


const MAIN_CSS: Asset = asset!("/assets/styling/main.css");
const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
const THEME_CSS: Asset = asset!("/assets/dx-components-theme.css");

fn main() {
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

    use_future(move || async move {
        let config = use_context::<config::Config>();
        let mut cap_status = use_context::<globals::Cap>();

        let model_path = "G_AB.onnx".to_string();
        
        let cap = match Cap::new(model::Model::new(model_path).expect("")) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("無法初始化攝影機或模型: {:?}", e);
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
                capture::CapMsg::Error(err) => println!("Capture error: {}", err),
                capture::CapMsg::Status { fps, latency, model_latency } => {
                    status.fps.set(fps);
                    status.latency.set(latency);
                    status.model_latency.set(model_latency);
                }
            }
        }
    });

    rsx! {
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        document::Link { rel: "stylesheet", href: TAILWIND_CSS }
        document::Link { rel: "stylesheet", href: THEME_CSS }

        Router::<Route> {}
    }
}
