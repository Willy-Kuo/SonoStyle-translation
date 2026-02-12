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

use views::{Home, Navbar, Settings, Information, Model};

mod components;
mod views;
mod globals;
mod config;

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

#[derive(Debug)]
pub struct ResidualBlock {
    conv1: nn::Conv2D,
    conv2: nn::Conv2D,
}

impl ResidualBlock {
    pub fn new(p: &Path, dim: i64) -> Self {
        let p_block = p / "block";
        let cfg = ConvConfig { padding: 0, ..Default::default() };
        ResidualBlock {
            conv1: nn::conv2d(&p_block / "1", dim, dim, 3, cfg),
            conv2: nn::conv2d(&p_block / "5", dim, dim, 3, cfg),
        }
    }
}

pub fn reflection_pad(xs: &Tensor, padding: i64) -> Tensor {
    xs.reflection_pad2d(&[padding, padding, padding, padding])
}

impl ModuleT for ResidualBlock {
    fn forward_t(&self, xs: &Tensor, _train: bool) -> Tensor {
        let out = reflection_pad(xs, 1)
            .apply(&self.conv1)
            .instance_norm(None::<&Tensor>, None, None, None, true, 0.1, 1e-5, false)
            .relu();
        let out = reflection_pad(&out, 1)
            .apply(&self.conv2)
            .instance_norm(None::<&Tensor>, None, None, None, true, 0.1, 1e-5, false);
        xs + out
    }
}

fn build_resnet(p: &Path, input_shape: (i64, i64, i64), num_residual_blocks: i64) -> Vec<Box<dyn ModuleT>> {
    let channels = input_shape.0;
    let mut layers: Vec<Box<dyn ModuleT>> = Vec::new();
    let p_model = p / "model"; 
    let mut idx = 0;
    let out_features = 64;
    let pad_c = channels;
    layers.push(Box::new(nn::func_t(move |xs, _| reflection_pad(xs, pad_c))));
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
        let res = ResidualBlock::new(&current_path, in_features);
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
    layers.push(Box::new(nn::func_t(move |xs, _| reflection_pad(xs, pad_c))));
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
        let mut cap_status = use_context::<globals::Cap>();
        let device = Device::cuda_if_available();
        let vs = tch::nn::VarStore::new(device);
        let model = build_resnet(&vs.root(), (3, 256, 256), 9);
        let preprocess = Box::new(move |input: Tensor| -> Tensor {
            let input = tch::vision::image::resize(&input, 256, 256)
                .unwrap()
                .to_kind(Kind::Float)
                .to_device(device);
            let input = (input / 255.0 - 0.5) / 0.5;
            input.unsqueeze(0)
        });

        let postprocess = Box::new(move |output: Tensor| -> anyhow::Result<Vec<u8>> {
            let output = (output.squeeze() * 0.5 + 0.5) * 255.0;
            let output = output.clamp(0.0, 255.0).to_kind(Kind::Uint8).to_device(Device::Cpu);
            
            let output_hwc = output.permute(&[1, 2, 0]);
            let flat_tensor = output_hwc.flatten(0, -1);
            
            let flat_data: Vec<u8> = flat_tensor.try_into()?;
            Ok(flat_data)
        });

        let output_size = (256, 256);
        
        let cap = match Cap::new(capture::Model {layers: model, vs, device: device, preprocess, postprocess, output_size}, "G_AB.safetensors".to_string()) {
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
