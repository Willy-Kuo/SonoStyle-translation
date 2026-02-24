use anyhow::Context;
use base64::{engine::general_purpose, Engine as _};
use image::ImageFormat;
use tokio::stream;
use std::{io::Cursor, thread, time};
use std::string::String;
use tch::{
    nn::{self, ConvConfig, ModuleT, Path},
    Device, Kind, Tensor,
};
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::Capture;
use dioxus::prelude::*;

use crate::config;


pub struct Model {
    pub layers: Vec<Box<dyn ModuleT>>,
    pub vs: nn::VarStore,
    pub device: Device,
    pub preprocess: Box<dyn Fn(Tensor) -> Tensor + Send + Sync>,
    pub postprocess: Box<dyn Fn(Tensor) -> anyhow::Result<Tensor> + Send + Sync>,
    pub output_size: (u32, u32)
}

impl Model {
    fn forward_t(&self, xs: &Tensor, train: bool) -> Tensor {
        let mut x = xs.shallow_clone();
        for layer in &self.layers {
            x = layer.forward_t(&x, train);
        }
        x
    }
}

pub enum CapMsg {
    Frame(String, String),
    Error(String),
    Status {fps: i32, latency: f64, model_latency: f64}
}

pub enum CapCommand {
    UpdateModel(Model),
    UpdateDevice {device_idx: usize, size: (u32, u32)},
    UpdateCrop(((i64, i64), (i64, i64)))
}

pub struct Cap {
    device: Option<v4l::Device>,
    resolution: (u32, u32),
    crop_coords: ((i64, i64), (i64, i64)),
    pub model: Model,
    safetensors: String
}

impl Cap {
    pub fn new(model: Model, safetensors: String) -> anyhow::Result<Self> {
        let config = use_context::<config::Config>();
        let device_idx = (config.capture.device_idx)();
        let resolution = (config.capture.resolution)();
        let crop_coords = (config.capture.crop_coords)();
        let dev = v4l::Device::new(device_idx)
            .context(format!("無法開啟裝置 index {}", device_idx))?;

        if let Ok(mut fmt) = dev.format() {
            fmt.width = resolution.0;
            fmt.height = resolution.1;
            fmt.fourcc = v4l::FourCC::new(b"MJPG");
            let _ = dev.set_format(&fmt)?;
        }

        Ok(Cap { device: Some(dev), resolution, crop_coords, model, safetensors })
    }

    fn update_device(&self, device_idx: usize, size: (u32, u32)) -> anyhow::Result<v4l::Device> {
        let dev = v4l::Device::new(device_idx)
            .context(format!("無法開啟裝置 index {}", device_idx))?;

        let mut fmt = dev.format()?;
        fmt.width = size.0;
        fmt.height = size.1;
        fmt.fourcc = v4l::FourCC::new(b"MJPG");
        dev.set_format(&fmt)?;
        Ok(dev)
    }

    fn load_model(&self, tx: &tokio::sync::mpsc::UnboundedSender<CapMsg>) {
        if let Ok(safetensors) = Tensor::read_safetensors(&self.safetensors) {
            for (name, mut tensor) in self.model.vs.variables() {
                if let Some((_, loaded)) = safetensors.iter().find(|(k, _)| k == &name) {
                    tch::no_grad(|| tensor.copy_(loaded));
                }
            }
        } else {
            let _ = tx.send(CapMsg::Error(format!("警告：找不到 {}，使用隨機權重。", &self.safetensors)));
        }
    }

    fn crop_tensor(&self, img: Tensor, coord_1: (i64, i64), coord_2: (i64, i64)) -> Tensor {
        let (x1, y1) = coord_1;
        let (x2, y2) = coord_2;
        img.slice(1, y1, y2, 1)
            .slice(2, x1, x2, 1)
    }

    pub fn run(
        mut self,
        tx: tokio::sync::mpsc::UnboundedSender<CapMsg>,
        mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapCommand>
    ) {
        thread::spawn(move || {
            let _ = self.run_loop(tx, cmd_rx);
        });
    }

    fn run_loop(
        &mut self,
        tx: tokio::sync::mpsc::UnboundedSender<CapMsg>,
        mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapCommand>
    ) -> anyhow::Result<()> {
        let mut stream_opt: Option<MmapStream> = None;

        self.load_model(&tx);

        let mut last_instant = time::Instant::now();
        let mut fps_count = 0;
        let mut model_latency: f64 = 0.0;

        loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    CapCommand::UpdateModel(new_model) => {
                        self.model = new_model;
                        self.load_model(&tx);
                    },
                    CapCommand::UpdateDevice {device_idx, size} => {
                        stream_opt = None;

                        match self.update_device(device_idx, size) {
                            Ok(dev) => {
                                self.device = Some(dev);
                            },
                            Err(e) => {
                                self.device = None;
                                continue;
                            }
                        }
                    },
                    CapCommand::UpdateCrop(coords) => {
                        self.crop_coords = coords;
                    }
                }
            }

            if stream_opt.is_none() {
                if let Some(device) = &self.device {
                    match MmapStream::with_buffers(device, v4l::buffer::Type::VideoCapture, 4) {
                        Ok(s) => {
                            stream_opt = Some(s);
                        },
                        Err(e) => {
                            thread::sleep(time::Duration::from_secs(1));
                        }
                    }
                } else {
                    thread::sleep(time::Duration::from_secs(1));
                    continue;
                }
            }
            
            if let Some(stream) = &mut stream_opt {
                let mut frame_latency_start = time::Instant::now();

                let (frame_data, _) = stream.next()?;
                
                if let Ok(rgb_img) = turbojpeg::decompress(frame_data, turbojpeg::PixelFormat::RGB) {
                    let (width, height) = (rgb_img.width as i64, rgb_img.height as i64);
                    
                    let mut input_tensor = Tensor::from_slice(&rgb_img.pixels)
                        .reshape(&[height, width, 3])
                        .permute(&[2, 0, 1]);
                    input_tensor = self.crop_tensor(input_tensor, self.crop_coords.0, self.crop_coords.1);

                    let input = (self.model.preprocess)(input_tensor);

                    let mut model_latency_start = time::Instant::now();
                    let output = tch::no_grad(|| self.model.forward_t(&input, false));
                    model_latency = model_latency_start.elapsed().as_millis() as f64;

                    let output = (self.model.postprocess)(output)?;
                    let output = (output.squeeze() * 0.5 + 0.5) * 255.0;
                    let output = output.clamp(0.0, 255.0).to_kind(Kind::Uint8);
                    let (predicted_c, predicted_h, predicted_w) = output.size3().unwrap();
                    
                    let output_hwc = output.permute(&[1, 2, 0]).contiguous();
                    let cpu_tensor = output_hwc.to_device(Device::Cpu);
                    
                    let num_bytes = (predicted_h * predicted_w * 3) as usize;
                    let mut flat_data = vec![0u8; num_bytes];
                    cpu_tensor.copy_data(&mut flat_data, num_bytes);

                    let jpeg_data = turbojpeg::compress(turbojpeg::Image {
                        pixels: &flat_data,
                        width: predicted_w as usize,
                        pitch: 3 * (predicted_w as usize),
                        height: predicted_h as usize,
                        format: turbojpeg::PixelFormat::RGB,
                    }, 85, turbojpeg::Subsamp::Sub2x2)?;
                    let b64 = general_purpose::STANDARD.encode(&jpeg_data);
                    let b64_original = general_purpose::STANDARD.encode(frame_data);
                    
                    if tx.send(CapMsg::Frame(format!("data:image/jpeg;base64,{}", b64), format!("data:image/jpeg;base64,{}", b64_original))).is_err() {
                        break;
                    }
                }
                fps_count += 1;
                
                if last_instant.elapsed().as_millis() > 1000 {
                    let _ = tx.send(CapMsg::Status { fps: fps_count, latency: frame_latency_start.elapsed().as_millis() as f64, model_latency: model_latency });
                    fps_count = 0;
                    last_instant = time::Instant::now();
                }
            }
        }
        Ok(())
    }
}