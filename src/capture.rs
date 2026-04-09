use anyhow::Context;
use base64::{engine::general_purpose, Engine as _};
use std::{thread, time};
use std::string::String;
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::{Capture};
use dioxus::prelude::*;
use yuvutils_rs::{YuvPackedImage, YuvRange, YuvStandardMatrix, yuyv422_to_rgb};
use ndarray::{
    Array3, ArrayView3, s
};
use ort::{
    value::TensorRef
};

use crate::{
    config,
    model::Model
};

pub enum CapMsg {
    Frame(String, String),
    Error(String),
    Status {fps: i32, latency: f64, model_latency: f64}
}

pub enum CapCommand {
    UpdateModel(Model),
    UpdateDevice {device_idx: usize, resolution: (u32, u32)},
    UpdateCrop(((i64, i64), (i64, i64))),
    UpdateCapFmt {image_format: [u8; 4], resolution: (u32, u32)},
    UpdateSource(config::CaptureSource),
    UpdateWindow(usize)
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
                let _result = yuyv422_to_rgb(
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
    source_type: config::CaptureSource,
    device: Option<v4l::Device>,
    window_id: usize,
    resolution: (u32, u32),
    crop_coords: ((i64, i64), (i64, i64)),
    decompressor: Decompressor,
    pub model: Model
}

impl Cap {
    pub fn new(model: Model) -> anyhow::Result<Self> {
        let config = use_context::<config::Config>();
        let source_type = (config.capture.source)();
        let device_idx = (config.capture.device_idx)();
        let window_id = (config.capture.window_id)();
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

        Ok(Cap { source_type, device: Some(dev), window_id, resolution, crop_coords, decompressor, model })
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

    fn crop(&self, img: &ArrayView3<u8>, coord_1: (i64, i64), coord_2: (i64, i64)) -> Array3<u8> {
        let (x1, y1) = (coord_1.0 as usize, coord_1.1 as usize);
        let (x2, y2) = (coord_2.0 as usize, coord_2.1 as usize);
        img.slice(s![y1..y2, x1..x2, ..]).to_owned()
    }

    fn process_and_send_frame(
        &mut self,
        img_view: &ArrayView3<u8>,
        tx: &tokio::sync::mpsc::UnboundedSender<CapMsg>,
        model_latency: &mut f64
    ) -> anyhow::Result<()> {
        let cropped_array = self.crop(&img_view, self.crop_coords.0, self.crop_coords.1);
                    
        let height = cropped_array.shape()[0];
        let width = cropped_array.shape()[1];
        
        let input_tensor = self.model.preprocess(&cropped_array.view());

        let model_latency_start = time::Instant::now();
        let outputs = self.model.session.run(ort::inputs![TensorRef::from_array_view(&input_tensor)?])?;
        *model_latency = model_latency_start.elapsed().as_millis() as f64;

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let shape_usize: Vec<usize> = shape.iter().map(|&x| x as usize).collect();
        let output_view = ndarray::ArrayView::from_shape(ndarray::IxDyn(&shape_usize), data)?;

        let output_u8 = Model::postprocess(output_view)?;
        let flat_data = output_u8.as_standard_layout().into_owned().into_raw_vec_and_offset().0;

        let shape = output_u8.shape();
        let predicted_h = shape[0];
        let predicted_w = shape[1];
        let predicted_c = shape[2];

        let (pixel_format, pitch, subsamp) = if predicted_c == 1 {
            (turbojpeg::PixelFormat::GRAY, predicted_w as usize, turbojpeg::Subsamp::Gray)
        } else {
            (turbojpeg::PixelFormat::RGB, 3 * (predicted_w as usize), turbojpeg::Subsamp::Sub2x2)
        };

        let jpeg_data = turbojpeg::compress(turbojpeg::Image {
            pixels: &flat_data,
            width: predicted_w as usize,
            pitch: pitch,
            height: predicted_h as usize,
            format: pixel_format,
        }, 85, subsamp)?;

        let original_jpeg_data = turbojpeg::compress(turbojpeg::Image {
            pixels: &cropped_array.as_standard_layout().as_slice().unwrap(),
            width: width as usize,
            pitch: 3 * (width as usize),
            height: height as usize,
            format: turbojpeg::PixelFormat::RGB,
        }, 85, turbojpeg::Subsamp::Sub2x2)?;

        let b64 = general_purpose::STANDARD.encode(&jpeg_data);
        let b64_original = general_purpose::STANDARD.encode(&original_jpeg_data);
        
        let _ = tx.send(CapMsg::Frame(
            format!("data:image/jpeg;base64,{}", b64), 
            format!("data:image/jpeg;base64,{}", b64_original)
        ));
        Ok(())
    }

    pub fn run(
        mut self,
        tx: tokio::sync::mpsc::UnboundedSender<CapMsg>,
        cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapCommand>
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

        let _ = Model::init();

        let mut last_instant = time::Instant::now();
        let mut fps_count = 0;
        let mut model_latency: f64 = 0.0;

        loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    CapCommand::UpdateModel(new_model) => {
                        self.model = new_model;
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
                    },
                    CapCommand::UpdateSource(src) => { self.source_type = src; },
                    CapCommand::UpdateWindow(wid) => { self.window_id = wid; }
                }
            }


            let frame_latency_start = time::Instant::now();
            match self.source_type {
                config::CaptureSource::Camera => {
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
                        let (frame_data, _) = stream.next()?;
                        
                        if let Ok(rgb_pixels) = self.decompressor.decompress(frame_data) {
                            let img_view = ArrayView3::from_shape((self.resolution.1 as usize, self.resolution.0 as usize, 3), &rgb_pixels)?;
                            self.process_and_send_frame(&img_view, &tx, &mut model_latency)?;
                        }
                    }
                },
                config::CaptureSource::Window => {
                    if let Ok(windows) = xcap::Window::all() {
                        if let Some(target_window) = windows.into_iter().find(|w| w.id().unwrap_or_default() == self.window_id as u32) {
                            if let Ok(rgba_image) = target_window.capture_image() {
                                let w = rgba_image.width() as usize;
                                let h = rgba_image.height() as usize;
                                
                                // 丟棄 Alpha 通道，轉換為 RGB
                                let mut rgb_pixels = Vec::with_capacity(w * h * 3);
                                for pixel in rgba_image.pixels() {
                                    rgb_pixels.extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
                                }

                                if let Ok(img_view) = ArrayView3::from_shape((h, w, 3), &rgb_pixels) {
                                    self.process_and_send_frame(&img_view, &tx, &mut model_latency)?;
                                }
                            }
                        }
                    }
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