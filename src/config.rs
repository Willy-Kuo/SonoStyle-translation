use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    str
};

pub fn init_config_state(config_path: String) {
    let config = Config::new(&config_path);
    use_context_provider(|| config);
    let path_for_effect = config_path.clone();
    use_effect(move || {
        let source = config.capture.source.read();
        let window_id = config.capture.window_id.read();
        let device_idx = config.capture.device_idx.read();
        let resolution = config.capture.resolution.read();
        let crop_coords = config.capture.crop_coords.read();
        let dual_display = config.view.home.dual_display.read();
        let current_model = config.view.settings.current_model.read();
        let data = ConfigData {
            capture: CaptureData {
                source: *source,
                window_id: *window_id,
                device_idx: *device_idx,
                resolution: *resolution,
                crop_coords: *crop_coords
            },
            view: ViewData { home: HomeData { dual_display: *dual_display }, 
                settings: SettingsData { current_model: current_model.clone() }, dashboard: DashboardData {  }, 
                models: ModelsData {  } 
            },
            model: ModelData {  }
        };

        let _ = write_toml(&path_for_effect, &data);
    });
}

pub fn read_toml<T: for<'a> Deserialize<'a>>(path: &str) -> T{
    let content = fs::read_to_string(path).expect("");
    let data: T = toml::from_str(&content).expect("");
    data
}

pub fn write_toml<T: Serialize>(path: &str, content: &T) {
    let toml_string = toml::to_string_pretty(content).expect("");
    let _ = fs::write(path, toml_string);
}

#[derive(Clone, Copy)]
pub struct Config {
    pub capture: Capture,
    pub view: View,
    pub model: Model
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct ConfigData {
    pub capture: CaptureData,
    pub view: ViewData,
    pub model: ModelData
}

impl Config {
    pub fn new(path: &str) -> Self {
        let data: ConfigData = read_toml(path);
        Self {
            capture: Capture { 
                source: Signal::new(data.capture.source),
                window_id: Signal::new(data.capture.window_id),
                device_idx: Signal::new(data.capture.device_idx), 
                resolution: Signal::new(data.capture.resolution), 
                crop_coords: Signal::new(data.capture.crop_coords) 
            },
            view: View { home: Home { dual_display: Signal::new(data.view.home.dual_display) }, 
                settings: Settings { current_model: Signal::new(data.view.settings.current_model) }, 
                dashboard: Dashboard {  }, 
                models: Models {  } 
            },
            model: Model {
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Model {

}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct ModelData {

}

#[derive(Clone, Copy)]
pub struct Models {

}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct ModelsData {

}

#[derive(Clone, Copy)]
pub struct Dashboard {

}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct DashboardData {

}

#[derive(Clone, Copy)]
pub struct Settings {
    pub current_model: Signal<String>
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct SettingsData {
    pub current_model: String
}

#[derive(Clone, Copy)]
pub struct Home {
    pub dual_display: Signal<bool>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct HomeData {
    dual_display: bool,
}

#[derive(Clone, Copy)]
pub struct View {
    pub home: Home,
    pub settings: Settings,
    pub dashboard: Dashboard,
    pub models: Models
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct ViewData {
    home: HomeData,
    settings: SettingsData,
    dashboard: DashboardData,
    models: ModelsData
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum CaptureSource {
    Camera,
    Window,
}

#[derive(Clone, Copy)]
pub struct Capture {
    pub source: Signal<CaptureSource>,
    pub window_id: Signal<usize>,
    pub device_idx: Signal<usize>,
    pub resolution: Signal<(u32, u32)>,
    pub crop_coords: Signal<((i64, i64), (i64, i64))>
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct CaptureData {
    source: CaptureSource,
    window_id: usize,
    device_idx: usize,
    resolution: (u32, u32),
    crop_coords: ((i64, i64), (i64, i64))
}