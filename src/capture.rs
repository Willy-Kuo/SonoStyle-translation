use anyhow::Context;
use base64::{engine::general_purpose, Engine as _};
use tokio::stream;
use std::{io::Cursor, thread, time};
use std::string::String;
use tch::{
    nn::{self, ConvConfig, ModuleT, Path},
    Device, Kind, Tensor,
};
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::{Capture};
use dioxus::prelude::*;
use yuvutils_rs::{YuvPackedImage, YuvRange, YuvStandardMatrix, yuyv422_to_rgb};
use ndarray::{
    Array3, ArrayView, ArrayView3, Ix3, s
};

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
    UpdateDevice {device_idx: usize, resolution: (u32, u32)},
    UpdateCrop(((i64, i64), (i64, i64))),
    UpdateCapFmt {image_format: [u8; 4], resolution: (u32, u32)}
}

struct Decompressor {
    format: [u8; 4],
    resolution: (u32, u32)
}

impl Decompressor {
    pub fn new(format: [u8; 4], resolution: (u32, u32)) -> Self{
        Self {
            format: format,
            resolution: resolution
        }
    }

    pub fn decompress(&self, frame_data: &[u8]) -> anyhow::Result<Vec<u8>> {
        match &self.format {
            b"MJPG" => {
                let img = turbojpeg::decompress(frame_data, turbojpeg::PixelFormat::RGB)?;
                Ok(img.pixels)
            },
            b"YUYV" => {
                let mut rgb_pixels = Vec::new();
                let (width, height) = self.resolution;
                rgb_pixels.resize((width * height * 3) as usize, 0);
                let yuy_stride = width * 2;
                let rgb_stride = width * 3;
                let packed_image = YuvPackedImage {
                    yuy: frame_data,
                    yuy_stride,
                    width,
                    height,
                };
                let result = yuyv422_to_rgb(
                    &packed_image,
                    &mut rgb_pixels,
                    rgb_stride,
                    YuvRange::Full,
                    YuvStandardMatrix::Bt601,
                );
                Ok(rgb_pixels)
            },
            _ => Err(anyhow::anyhow!(""))
        }
    }
}

pub struct Cap {
    device: Option<v4l::Device>,
    resolution: (u32, u32),
    crop_coords: ((i64, i64), (i64, i64)),
    decompressor: Decompressor,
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

        let fourcc = dev.enum_formats()?[0].fourcc;
        if let Ok(mut fmt) = dev.format() {
            fmt.width = resolution.0;
            fmt.height = resolution.1;
            fmt.fourcc = fourcc;
            let _ = dev.set_format(&fmt)?;
        }

        let decompressor = Decompressor::new(fourcc.repr, resolution);

        Ok(Cap { device: Some(dev), resolution, crop_coords, decompressor, model, safetensors })
    }

    fn update_cap_fmt(&mut self, dev: &v4l::Device, image_format: [u8; 4], resolution: (u32, u32)) -> Result<(), Box<dyn std::error::Error>> {
        let mut fmt = dev.format()?;
        fmt.width = resolution.0;
        fmt.height = resolution.1;
        fmt.fourcc = v4l::FourCC::new(&image_format);
        dev.set_format(&fmt)?;
        self.resolution = resolution;
        self.decompressor = Decompressor::new(image_format, resolution);
        Ok(())
    }

    fn update_device(&mut self, device_idx: usize, resolution: (u32, u32)) -> anyhow::Result<v4l::Device> {
        let mut dev = v4l::Device::new(device_idx)
            .context(format!("無法開啟裝置 index {}", device_idx))?;
        let fmt = dev.format()?;

        let mut fourcc = [0u8; 4];
        fourcc.copy_from_slice(&fmt.fourcc.repr);

        let _ = self.update_cap_fmt(&mut dev, fourcc, resolution);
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

    fn crop(&self, img: &ArrayView3<u8>, coord_1: (i64, i64), coord_2: (i64, i64)) -> Array3<u8> {
        let (x1, y1) = (coord_1.0 as usize, coord_1.1 as usize);
        let (x2, y2) = (coord_2.0 as usize, coord_2.1 as usize);
        img.slice(s![y1..y2, x1..x2, ..]).to_owned()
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
                    CapCommand::UpdateDevice {device_idx, resolution} => {
                        stream_opt = None;

                        match self.update_device(device_idx, resolution) {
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
                    },
                    CapCommand::UpdateCapFmt {image_format, resolution} => {
                        stream_opt = None;
                        if let Some(dev) = self.device.take() {
                            let _ = self.update_cap_fmt(&dev, image_format, resolution);
                            
                            self.device = Some(dev);
                        }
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
                
                if let Ok(rgb_pixels) = self.decompressor.decompress(frame_data) {
                    let img = ArrayView3::from_shape((self.resolution.1 as usize, self.resolution.0 as usize, 3), &rgb_pixels)?;
                    
                    let cropped_array = self.crop(&img, self.crop_coords.0, self.crop_coords.1);
                    let cropped_img = cropped_array.as_slice().unwrap();
                    
                    let (width, height) = (self.crop_coords.1.0 - self.crop_coords.0.0, self.crop_coords.1.1 - self.crop_coords.0.1);
                    let mut input_tensor = Tensor::from_slice(&cropped_img)
                        .reshape(&[height, width, 3])
                        .permute(&[2, 0, 1]);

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

                    let original_jpeg_data = turbojpeg::compress(turbojpeg::Image {
                        pixels: &cropped_img,
                        width: width as usize,
                        pitch: 3 * (width as usize),
                        height: height as usize,
                        format: turbojpeg::PixelFormat::RGB,
                    }, 85, turbojpeg::Subsamp::Sub2x2)?;

                    let b64 = general_purpose::STANDARD.encode(&jpeg_data);
                    let b64_original = general_purpose::STANDARD.encode(&original_jpeg_data);
                    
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