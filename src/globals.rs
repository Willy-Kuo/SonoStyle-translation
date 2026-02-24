use dioxus::prelude::*;
use tokio::sync::mpsc;
use crate::capture;

pub fn init_global_state(){
    let cap = Cap::new();
    use_context_provider(|| cap);
    let sys = Sys::new();
    use_context_provider(|| sys);
}

#[derive(Clone, Copy)]
pub struct Cap {
    pub predicted_image_src: Signal<String>,
    pub original_image_src: Signal<String>,
    pub fps: Signal<i32>,
    pub latency: Signal<f64>,
    pub model_latency: Signal<f64>,
    pub cmd_tx: Signal<mpsc::UnboundedSender<capture::CapCommand>>
}

impl Cap {
    pub fn new() -> Self{
        Self {
            predicted_image_src: Signal::new("data:image/png;base64,".to_string()),
            original_image_src: Signal::new("data:image/png;base64,".to_string()),
            fps: Signal::new(0),
            latency: Signal::new(0.0),
            model_latency: Signal::new(0.0),
            cmd_tx: Signal::new(mpsc::unbounded_channel::<capture::CapCommand>().0)
        }
    }
}

#[derive(Clone, Copy)]
pub struct Sys {
    pub os: Signal<String>,
    pub total_memory: Signal<u64>,
    pub used_memory: Signal<u64>,
    pub total_vram: Signal<u64>,
    pub used_vram: Signal<u64>
}

impl Sys {
    pub fn new() -> Self {
        Self {
            os: Signal::new("".to_string()),
            total_memory: Signal::new(0),
            used_memory: Signal::new(0),
            total_vram: Signal::new(0),
            used_vram: Signal::new(0)
        }
    }
}