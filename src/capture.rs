use anyhow::Context;
use base64::{engine::general_purpose, Engine as _};
use image::ImageFormat;
use std::{io::Cursor, thread, time};
use std::string::String;
use tch::{
    nn::{self, ConvConfig, ModuleT, Path},
    Device, Kind, Tensor,
};
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::Capture;


pub struct Model {
    pub layers: Vec<Box<dyn ModuleT>>,
    pub vs: nn::VarStore,
    pub device: Device,
    pub preprocess: Box<dyn Fn(Tensor) -> Tensor + Send + Sync>,
    pub postprocess: Box<dyn Fn(Tensor) -> anyhow::Result<Vec<u8>> + Send + Sync>,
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
    Frame(String),
    Error(String),
    Status {fps: i32, latency: f64, model_latency: f64}
}

pub struct Cap {
    device: v4l::Device,
    pub model: Model,
    safetensors: String
}

impl Cap {
    pub fn new(device_idx: usize, size: (u32, u32), model: Model, safetensors: String) -> anyhow::Result<Self> {
        let dev = v4l::Device::new(device_idx)
            .context(format!("無法開啟裝置 index {}", device_idx))?;

        let mut fmt = dev.format()?;
        fmt.width = size.0;
        fmt.height = size.1;
        fmt.fourcc = v4l::FourCC::new(b"MJPG");
        dev.set_format(&fmt)?;

        Ok(Cap { device: dev, model, safetensors })
    }

    pub fn run(self, tx: tokio::sync::mpsc::UnboundedSender<CapMsg>) {
        thread::spawn(move || {
            let _ = self.run_loop(tx);
        });
    }
    fn run_loop(&self, tx: tokio::sync::mpsc::UnboundedSender<CapMsg>) -> anyhow::Result<()> {
        let mut stream = MmapStream::with_buffers(&self.device, v4l::buffer::Type::VideoCapture, 4)?;
        if let Ok(safetensors) = Tensor::read_safetensors(&self.safetensors) {
            for (name, mut tensor) in self.model.vs.variables() {
                if let Some((_, loaded)) = safetensors.iter().find(|(k, _)| k == &name) {
                    tch::no_grad(|| tensor.copy_(loaded));
                }
            }
        } else {
            let _ = tx.send(CapMsg::Error(format!("警告：找不到 {}，使用隨機權重。", &self.safetensors)));
        }

        let mut last_instant = time::Instant::now();
        let mut fps_count = 0;
        let mut model_latency: f64 = 0.0;

        loop {
            let mut frame_latency_start = time::Instant::now();
            let (frame_data, _) = stream.next()?;
            
            if let Ok(decoded_img) = image::load_from_memory_with_format(frame_data, ImageFormat::Jpeg) {
                let rgb_img = decoded_img.to_rgb8();
                let (width, height) = (rgb_img.width() as i64, rgb_img.height() as i64);
                
                let input_tensor = Tensor::from_slice(&rgb_img.into_raw())
                    .reshape(&[height, width, 3])
                    .permute(&[2, 0, 1]);

                let input = (self.model.preprocess)(input_tensor);

                let mut model_latency_start = time::Instant::now();
                let output = tch::no_grad(|| self.model.forward_t(&input, false));
                model_latency = model_latency_start.elapsed().as_millis() as f64;

                let flat_data = (self.model.postprocess)(output)?;

                let out_buffer = image::ImageBuffer::<image::Rgb<u8>, _>::from_raw(self.model.output_size.0, self.model.output_size.1, flat_data)
                    .context("建立影像緩衝失敗")?;
                
                let mut cursor = Cursor::new(Vec::new());
                image::DynamicImage::ImageRgb8(out_buffer).write_to(&mut cursor, ImageFormat::Jpeg)?;

                let b64 = general_purpose::STANDARD.encode(cursor.get_ref());
                
                if tx.send(CapMsg::Frame(format!("data:image/jpeg;base64,{}", b64))).is_err() {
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
        Ok(())
    }
}