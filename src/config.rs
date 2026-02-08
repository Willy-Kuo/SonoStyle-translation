use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs;

pub fn init_config_state(config_path: String) {
    let config = Config::new(&config_path);
    use_context_provider(|| config);
    let path_for_effect = config_path.clone();
    use_effect(move || {
        let device_idx = config.capture.device_idx.read();
        let dual_display = config.view.home.dual_display.read();
        let data = ConfigData {
            capture: CaptureData {
                device_idx: *device_idx
            },
            view: ViewData { home: HomeData { dual_display: *dual_display }, 
                generally: GenerallyData {  }, information: InformationData {  }, 
                model: ModelData {  } 
            }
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
    pub view: View
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct ConfigData {
    pub capture: CaptureData,
    pub view: ViewData
}

impl Config {
    pub fn new(path: &str) -> Self {
        let data: ConfigData = read_toml(path);
        Self {
            capture: Capture { device_idx: Signal::new(data.capture.device_idx) },
            view: View { home: Home { dual_display: Signal::new(data.view.home.dual_display) }, 
                generally: Generally {  }, 
                information: Information {  }, 
                model: Model {  } 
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
pub struct Information {

}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct InformationData {

}

#[derive(Clone, Copy)]
pub struct Generally {
    
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GenerallyData {
    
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
    pub generally: Generally,
    pub information: Information,
    pub model: Model
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct ViewData {
    home: HomeData,
    generally: GenerallyData,
    information: InformationData,
    model: ModelData
}

#[derive(Clone, Copy)]
pub struct Capture {
    pub device_idx: Signal<usize>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct CaptureData {
    device_idx: usize,
}