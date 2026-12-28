use crate::bootstrap::AppEnvironment;
use crate::capture;
use crate::notification::AppNotifications;
use dioxus::prelude::*;
use std::{fs, path::PathBuf};
use tokio::sync::mpsc;

pub fn init_global_state() {
    let env_paths = AppEnvironment::new();
    let app_paths = Signal::new(env_paths.clone());
    use_context_provider(|| app_paths);
    let model = Models::new(env_paths);
    use_context_provider(|| model);
    let cap = Cap::new();
    use_context_provider(|| cap);
    let sys = Sys::new();
    use_context_provider(|| sys);
    let notifs = AppNotifications::new();
    use_context_provider(|| notifs);
}

#[derive(Clone, Copy)]
pub struct Models {
    pub models_folder_path: Signal<PathBuf>,
    pub model_folder_paths: Signal<Vec<PathBuf>>,
    pub onnx_lib_path: Signal<PathBuf>,
    pub tensorrt_cache_path: Signal<PathBuf>,
}

impl Models {
    pub fn new(app_paths: AppEnvironment) -> Self {
        let models_folder_path = app_paths.data_dir.join("models");

        let mut model_folder_paths = Vec::new();

        if let Ok(read_dir) = fs::read_dir(&models_folder_path) {
            for entry in read_dir {
                if let Ok(entry) = entry {
                    model_folder_paths.push(entry.path());
                }
            }
        }

        let onnx_lib_filename = if cfg!(target_os = "windows") {
            "onnxruntime.dll"
        } else {
            "libonnxruntime.so"
        };
        let onnx_lib_path = app_paths
            .libs_dir
            .join("onnxruntime")
            .join(onnx_lib_filename);

        let tensorrt_cache_path = app_paths.cache_dir.join("tensorrt");

        Self {
            models_folder_path: Signal::new(models_folder_path),
            model_folder_paths: Signal::new(model_folder_paths),
            onnx_lib_path: Signal::new(onnx_lib_path),
            tensorrt_cache_path: Signal::new(tensorrt_cache_path),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Cap {
    pub predicted_image_src: Signal<String>,
    pub original_image_src: Signal<String>,
    pub fps: Signal<i32>,
    pub latency: Signal<f64>,
    pub model_latency: Signal<f64>,
    pub current_format: Signal<String>,
    pub supported_formats: Signal<Vec<String>>,
    pub cmd_tx: Signal<mpsc::UnboundedSender<capture::CapRequest>>,
}

impl Cap {
    pub fn new() -> Self {
        Self {
            predicted_image_src: Signal::new("data:image/png;base64,".to_string()),
            original_image_src: Signal::new("data:image/png;base64,".to_string()),
            fps: Signal::new(0),
            latency: Signal::new(0.0),
            model_latency: Signal::new(0.0),
            current_format: Signal::new(String::new()),
            supported_formats: Signal::new(Vec::new()),
            cmd_tx: Signal::new(mpsc::unbounded_channel::<capture::CapRequest>().0),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Sys {
    pub os: Signal<String>,
    pub total_memory: Signal<u64>,
    pub used_memory: Signal<u64>,
    pub total_vram: Signal<u64>,
    pub used_vram: Signal<u64>,
}

impl Sys {
    pub fn new() -> Self {
        Self {
            os: Signal::new("".to_string()),
            total_memory: Signal::new(0),
            used_memory: Signal::new(0),
            total_vram: Signal::new(0),
            used_vram: Signal::new(0),
        }
    }
}
