use base64::{engine::general_purpose, Engine as _};
use dioxus::prelude::*;
use ndarray::{s, Array3, ArrayView3};
use ort::value::TensorRef;
use std::string::String;
use std::{thread, time};
use tracing::{debug, error as log_error, warn};
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::Capture;
use yuvutils_rs::{yuyv422_to_rgb, YuvPackedImage, YuvRange, YuvStandardMatrix};

use crate::{config, error::CaptureError, model::Model};

pub enum CapMsg {
    Frame(String, String),
    Error(String),
    Status {
        fps: i32,
        latency: f64,
        model_latency: f64,
    },
}

pub enum CapCommand {
    UpdateModel(Model),
    UpdateDevice {
        device_idx: usize,
        resolution: (u32, u32),
    },
    UpdateCrop(((i64, i64), (i64, i64))),
    UpdateCapFmt {
        image_format: [u8; 4],
        resolution: (u32, u32),
    },
    UpdateSource(config::CaptureSource),
    UpdateWindow(usize),
}

struct Decompressor {
    format: [u8; 4],
    resolution: (u32, u32),
}

impl Decompressor {
    pub fn new(format: [u8; 4], resolution: (u32, u32)) -> Self {
        Self {
            format: format,
            resolution: resolution,
        }
    }

    pub fn decompress(&self, frame_data: &[u8]) -> Result<Vec<u8>, CaptureError> {
        match &self.format {
            b"MJPG" => {
                let img = turbojpeg::decompress(frame_data, turbojpeg::PixelFormat::RGB)
                    .map_err(|e| CaptureError::FrameDecode(format!("MJPG decode failed: {}", e)))?;
                Ok(img.pixels)
            }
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
            }
            _ => Err(CaptureError::UnsupportedFormat {
                format: self.format,
            }),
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
    pub model: Model,
}

impl Cap {
    pub fn new(model: Model) -> Result<Self, CaptureError> {
        let config = use_context::<config::Config>();
        let source_type = (config.capture.source)();
        let device_idx = (config.capture.device_idx)();
        let window_id = (config.capture.window_id)();
        let resolution = (config.capture.resolution)();
        let crop_coords = (config.capture.crop_coords)();
        let dev = v4l::Device::new(device_idx).map_err(|e| CaptureError::DeviceOpen {
            device_idx,
            reason: e.to_string(),
        })?;

        let fourcc = dev
            .enum_formats()
            .map_err(|e| CaptureError::DeviceOpen {
                device_idx,
                reason: format!("Failed to enumerate formats: {}", e),
            })?
            .first()
            .ok_or_else(|| CaptureError::DeviceOpen {
                device_idx,
                reason: "Device does not support any image format".to_string(),
            })?
            .fourcc;

        if let Ok(mut fmt) = dev.format() {
            fmt.width = resolution.0;
            fmt.height = resolution.1;
            fmt.fourcc = fourcc;
            if let Err(e) = dev.set_format(&fmt) {
                warn!("Failed to set device format (non-fatal): {}", e);
            }
        }

        let decompressor = Decompressor::new(fourcc.repr, resolution);

        Ok(Cap {
            source_type,
            device: Some(dev),
            window_id,
            resolution,
            crop_coords,
            decompressor,
            model,
        })
    }

    fn update_cap_fmt(
        &mut self,
        dev: &v4l::Device,
        image_format: [u8; 4],
        resolution: (u32, u32),
    ) -> Result<(), CaptureError> {
        let mut fmt = dev.format().map_err(|e| CaptureError::DeviceOpen {
            device_idx: 0,
            reason: format!("Failed to read device format: {}", e),
        })?;
        fmt.width = resolution.0;
        fmt.height = resolution.1;
        fmt.fourcc = v4l::FourCC::new(&image_format);
        dev.set_format(&fmt).map_err(|e| CaptureError::DeviceOpen {
            device_idx: 0,
            reason: format!("Failed to set device format: {}", e),
        })?;
        self.resolution = resolution;
        self.decompressor = Decompressor::new(image_format, resolution);
        Ok(())
    }

    fn update_device(
        &mut self,
        device_idx: usize,
        resolution: (u32, u32),
    ) -> Result<v4l::Device, CaptureError> {
        let mut dev = v4l::Device::new(device_idx).map_err(|e| CaptureError::DeviceOpen {
            device_idx,
            reason: e.to_string(),
        })?;
        let fmt = dev.format().map_err(|e| CaptureError::DeviceOpen {
            device_idx,
            reason: format!("Failed to read device format: {}", e),
        })?;

        let mut fourcc = [0u8; 4];
        fourcc.copy_from_slice(&fmt.fourcc.repr);

        if let Err(e) = self.update_cap_fmt(&mut dev, fourcc, resolution) {
            warn!("Device format update failed (non-fatal): {}", e);
        }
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
        model_latency: &mut f64,
    ) -> Result<(), CaptureError> {
        let cropped_array = self.crop(&img_view, self.crop_coords.0, self.crop_coords.1);

        let height = cropped_array.shape()[0];
        let width = cropped_array.shape()[1];

        let input_tensor = self.model.preprocess(&cropped_array.view());

        let model_latency_start = time::Instant::now();
        let outputs = self
            .model
            .session
            .run(ort::inputs![TensorRef::from_array_view(&input_tensor)
                .map_err(|e| CaptureError::FrameProcessing(format!(
                    "Failed to create TensorRef: {}",
                    e
                )))?])
            .map_err(|e| CaptureError::FrameProcessing(format!("Model inference failed: {}", e)))?;
        *model_latency = model_latency_start.elapsed().as_millis() as f64;

        let (shape, data) = outputs[0].try_extract_tensor::<f32>().map_err(|e| {
            CaptureError::FrameProcessing(format!("Failed to extract output tensor: {}", e))
        })?;
        let shape_usize: Vec<usize> = shape.iter().map(|&x| x as usize).collect();
        let output_view = ndarray::ArrayView::from_shape(ndarray::IxDyn(&shape_usize), data)
            .map_err(|e| {
                CaptureError::FrameProcessing(format!("Output tensor reshape failed: {}", e))
            })?;

        let output_u8 = Model::postprocess(output_view)
            .map_err(|e| CaptureError::FrameProcessing(format!("Postprocessing failed: {}", e)))?;
        let flat_data = output_u8
            .as_standard_layout()
            .into_owned()
            .into_raw_vec_and_offset()
            .0;

        let shape = output_u8.shape();
        let predicted_h = shape[0];
        let predicted_w = shape[1];
        let predicted_c = shape[2];

        let (pixel_format, pitch, subsamp) = if predicted_c == 1 {
            (
                turbojpeg::PixelFormat::GRAY,
                predicted_w as usize,
                turbojpeg::Subsamp::Gray,
            )
        } else {
            (
                turbojpeg::PixelFormat::RGB,
                3 * (predicted_w as usize),
                turbojpeg::Subsamp::Sub2x2,
            )
        };

        let jpeg_data = turbojpeg::compress(
            turbojpeg::Image {
                pixels: &flat_data,
                width: predicted_w as usize,
                pitch: pitch,
                height: predicted_h as usize,
                format: pixel_format,
            },
            85,
            subsamp,
        )
        .map_err(|e| {
            CaptureError::FrameProcessing(format!("Predicted image JPEG compression failed: {}", e))
        })?;

        let original_jpeg_data = turbojpeg::compress(
            turbojpeg::Image {
                pixels: &cropped_array.as_standard_layout().as_slice().unwrap(),
                width: width as usize,
                pitch: 3 * (width as usize),
                height: height as usize,
                format: turbojpeg::PixelFormat::RGB,
            },
            85,
            turbojpeg::Subsamp::Sub2x2,
        )
        .map_err(|e| {
            CaptureError::FrameProcessing(format!("Original image JPEG compression failed: {}", e))
        })?;

        let b64 = general_purpose::STANDARD.encode(&jpeg_data);
        let b64_original = general_purpose::STANDARD.encode(&original_jpeg_data);

        let _ = tx.send(CapMsg::Frame(
            format!("data:image/jpeg;base64,{}", b64),
            format!("data:image/jpeg;base64,{}", b64_original),
        ));
        Ok(())
    }

    pub fn run(
        mut self,
        tx: tokio::sync::mpsc::UnboundedSender<CapMsg>,
        cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapCommand>,
    ) {
        thread::spawn(move || {
            if let Err(e) = self.run_loop(&tx, cmd_rx) {
                log_error!("Capture loop terminated unexpectedly: {}", e);
                let _ = tx.send(CapMsg::Error(format!(
                    "Capture loop terminated unexpectedly: {}",
                    e
                )));
            }
        });
    }

    fn run_loop(
        &mut self,
        tx: &tokio::sync::mpsc::UnboundedSender<CapMsg>,
        mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapCommand>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut stream_opt: Option<MmapStream> = None;

        let mut last_instant = time::Instant::now();
        let mut fps_count = 0;
        let mut model_latency: f64 = 0.0;

        loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    CapCommand::UpdateModel(new_model) => {
                        self.model = new_model;
                    }
                    CapCommand::UpdateDevice {
                        device_idx,
                        resolution,
                    } => {
                        stream_opt = None;

                        match self.update_device(device_idx, resolution) {
                            Ok(dev) => {
                                self.device = Some(dev);
                            }
                            Err(e) => {
                                log_error!("Failed to switch capture device: {}", e);
                                let _ = tx.send(CapMsg::Error(format!(
                                    "Failed to switch capture device: {}",
                                    e
                                )));
                                self.device = None;
                                continue;
                            }
                        }
                    }
                    CapCommand::UpdateCrop(coords) => {
                        self.crop_coords = coords;
                    }
                    CapCommand::UpdateCapFmt {
                        image_format,
                        resolution,
                    } => {
                        stream_opt = None;
                        if let Some(dev) = self.device.take() {
                            if let Err(e) = self.update_cap_fmt(&dev, image_format, resolution) {
                                log_error!("Failed to update image format: {}", e);
                                let _ = tx.send(CapMsg::Error(format!(
                                    "Failed to update image format: {}",
                                    e
                                )));
                            }

                            self.device = Some(dev);
                        }
                    }
                    CapCommand::UpdateSource(src) => {
                        self.source_type = src;
                    }
                    CapCommand::UpdateWindow(wid) => {
                        self.window_id = wid;
                    }
                }
            }

            let frame_latency_start = time::Instant::now();
            match self.source_type {
                config::CaptureSource::Camera => {
                    if stream_opt.is_none() {
                        if let Some(device) = &self.device {
                            match MmapStream::with_buffers(
                                device,
                                v4l::buffer::Type::VideoCapture,
                                4,
                            ) {
                                Ok(s) => {
                                    stream_opt = Some(s);
                                }
                                Err(e) => {
                                    debug!("Stream init pending: {}", e);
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

                        match self.decompressor.decompress(frame_data) {
                            Ok(rgb_pixels) => {
                                match ArrayView3::from_shape(
                                    (self.resolution.1 as usize, self.resolution.0 as usize, 3),
                                    &rgb_pixels,
                                ) {
                                    Ok(img_view) => {
                                        if let Err(e) = self.process_and_send_frame(
                                            &img_view,
                                            tx,
                                            &mut model_latency,
                                        ) {
                                            log_error!("Frame processing failed: {}", e);
                                            let _ = tx.send(CapMsg::Error(format!("{}", e)));
                                        }
                                    }
                                    Err(e) => {
                                        warn!("Invalid frame shape: {}", e);
                                    }
                                }
                            }
                            Err(e) => {
                                warn!("Frame decode failed: {}", e);
                            }
                        }
                    }
                }
                config::CaptureSource::Window => {
                    match xcap::Window::all() {
                        Ok(windows) => {
                            if let Some(target_window) = windows
                                .into_iter()
                                .find(|w| w.id().unwrap_or_default() == self.window_id as u32)
                            {
                                match target_window.capture_image() {
                                    Ok(rgba_image) => {
                                        let w = rgba_image.width() as usize;
                                        let h = rgba_image.height() as usize;

                                        // 丟棄 Alpha 通道，轉換為 RGB
                                        let mut rgb_pixels = Vec::with_capacity(w * h * 3);
                                        for pixel in rgba_image.pixels() {
                                            rgb_pixels
                                                .extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
                                        }

                                        match ArrayView3::from_shape((h, w, 3), &rgb_pixels) {
                                            Ok(img_view) => {
                                                if let Err(e) = self.process_and_send_frame(
                                                    &img_view,
                                                    tx,
                                                    &mut model_latency,
                                                ) {
                                                    log_error!("Window capture frame processing failed: {}", e);
                                                    let _ =
                                                        tx.send(CapMsg::Error(format!("{}", e)));
                                                }
                                            }
                                            Err(e) => {
                                                warn!("Window capture frame shape invalid: {}", e);
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        debug!("Window capture failed: {}", e);
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            warn!("Failed to enumerate windows: {}", e);
                        }
                    }
                }
            }
            fps_count += 1;

            if last_instant.elapsed().as_millis() > 1000 {
                let _ = tx.send(CapMsg::Status {
                    fps: fps_count,
                    latency: frame_latency_start.elapsed().as_millis() as f64,
                    model_latency: model_latency,
                });
                fps_count = 0;
                last_instant = time::Instant::now();
            }
        }
    }
}
