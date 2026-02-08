use image::ImageFormat;
use tch::{
    nn::{self, ConvConfig, ModuleT, Path},
    Device, Kind, Tensor,
};
use tokio::sync::mpsc;

use capture::Cap;
mod capture;

use dioxus::prelude::*;
use dioxus::desktop::{Config, WindowBuilder, LogicalSize};

use views::{Home, Navbar, Generally, Information, Model};

mod components;
mod views;
mod globals;
mod config;

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Navbar)]
        #[route("/generally")]
        Generally {},
        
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

fn build_resnet(p: &Path, input_shape: (i64, i64, i64), num_residual_blocks: i64) -> Vec<Box<dyn ModuleT>> {
    let channels = input_shape.0;
    let mut layers: Vec<Box<dyn ModuleT>> = Vec::new();
    let p_model = p / "model"; 
    let mut idx = 0;
    let out_features = 64;
    let pad_c = channels;
    layers.push(Box::new(nn::func_t(move |xs, _| capture::reflection_pad(xs, pad_c))));
    idx += 1;
    let c1 = nn::conv2d(&p_model / idx.to_string(), channels, out_features, 7, Default::default());
    layers.push(Box::new(c1));
    idx += 1;
    layers.push(Box::new(nn::func_t(|xs, _| xs.instance_norm(None::<&Tensor>, None, None, None, true, 0.1, 1e-5, false))));
    idx += 1;
    layers.push(Box::new(nn::func_t(|xs, _| xs.relu())));
    idx += 1;
    let mut in_features = out_features;
    for _ in 0..2 {
        let out_features_next = in_features * 2;
        let cfg = ConvConfig { stride: 2, padding: 1, ..Default::default() };
        let c = nn::conv2d(&p_model / idx.to_string(), in_features, out_features_next, 3, cfg);
        layers.push(Box::new(c));
        idx += 1;
        layers.push(Box::new(nn::func_t(|xs, _| xs.instance_norm(None::<&Tensor>, None, None, None, true, 0.1, 1e-5, false))));
        idx += 1;
        layers.push(Box::new(nn::func_t(|xs, _| xs.relu())));
        idx += 1;
        in_features = out_features_next;
    }
    for _ in 0..num_residual_blocks {
        let current_path = &p_model / idx.to_string();
        let res = capture::ResidualBlock::new(&current_path, in_features);
        layers.push(Box::new(res));
        idx += 1;
    }
    for _ in 0..2 {
        let out_features_next = in_features / 2;
        layers.push(Box::new(nn::func_t(|xs, _| {
            let size = xs.size();
            let h = size[2];
            let w = size[3];
            xs.upsample_nearest2d(&[h * 2, w * 2], None, None)
        })));
        idx += 1;
        let cfg = ConvConfig { stride: 1, padding: 1, ..Default::default() };
        let c = nn::conv2d(&p_model / idx.to_string(), in_features, out_features_next, 3, cfg);
        layers.push(Box::new(c));
        idx += 1;
        layers.push(Box::new(nn::func_t(|xs, _| xs.instance_norm(None::<&Tensor>, None, None, None, true, 0.1, 1e-5, false))));
        idx += 1;
        layers.push(Box::new(nn::func_t(|xs, _| xs.relu())));
        idx += 1;
        in_features = out_features_next;
    }
    layers.push(Box::new(nn::func_t(move |xs, _| capture::reflection_pad(xs, pad_c))));
    idx += 1;
    let c_final = nn::conv2d(&p_model / idx.to_string(), in_features, channels, 7, Default::default());
    layers.push(Box::new(c_final));
    layers.push(Box::new(nn::func_t(|xs, _| xs.tanh())));
    layers
}

#[component]
fn App() -> Element {
    let _ = globals::init_global_state();
    let _ = config::init_config_state("data/config.toml".to_string());

    use_future(move || async move {
        let config = use_context::<config::Config>();
        let device = Device::cuda_if_available();
        let vs = tch::nn::VarStore::new(device);
        let model = build_resnet(&vs.root(), (3, 256, 256), 9);
        
        let cap = match Cap::new((config.capture.device_idx)(), (1280, 720), capture::Model {layers: model, vs, device: device}, "G_AB.safetensors".to_string()) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("無法初始化攝影機或模型: {:?}", e);
                return;
            }
        };
        let (tx, mut rx) = mpsc::unbounded_channel::<capture::CapMsg>();
        
        cap.run(tx);

        let mut status = use_context::<globals::Cap>();
        while let Some(msg) = rx.recv().await {
            match msg {
                capture::CapMsg::Frame(b64) => status.image_src.set(b64),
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
