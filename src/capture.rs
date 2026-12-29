use base64::{engine::general_purpose, Engine as _};
use dioxus::prelude::*;
use ndarray::{s, Array3, Array4, ArrayView3};
use ort::value::TensorRef;
use std::string::String;
use std::{panic, thread, time};
use tokio::sync::oneshot;
use tracing::{debug, error as log_error, warn};

use crate::{camera, config, error::CaptureError, model::Model, model_config::TimeGap};

pub enum CapMsg {
    Frame(String, String),
    Error(String),
    CameraFormats {
        current_format: String,
        supported_formats: Vec<String>,
    },
    Status {
        fps: i32,
        latency: f64,
        model_latency: f64,
    },
}

pub enum CapCommand {
    UpdateModel(Model),
    UpdateTimeGap(TimeGap),
    UpdateDevice {
        device_idx: usize,
        resolution: (u32, u32),
    },
    UpdateCrop(((i64, i64), (i64, i64))),
    UpdateFormat(String),
    UpdateSource(config::CaptureSource),
    UpdateWindow(usize),
}

pub struct CapRequest {
    pub command: CapCommand,
    pub reply: oneshot::Sender<bool>,
}

pub struct Cap {
    source_type: config::CaptureSource,
    device_idx: usize,
    window_id: usize,
    resolution: (u32, u32),
    crop_coords: ((i64, i64), (i64, i64)),
    pub model: Model,
}

impl Cap {
    fn report_camera_formats(
        camera: &mut camera::PlatformCamera,
        tx: &tokio::sync::mpsc::UnboundedSender<CapMsg>,
    ) {
        let current_format = camera.current_format_string();
        let supported_formats = match camera.enumerate_formats() {
            Ok(formats) => formats
                .into_iter()
                .map(|format| format.to_string())
                .collect(),
            Err(error) => {
                warn!("Failed to query camera formats: {}", error);
                vec![current_format.clone()]
            }
        };
        let _ = tx.send(CapMsg::CameraFormats {
            current_format,
            supported_formats,
        });
    }

    pub fn new(model: Model) -> Result<Self, CaptureError> {
        let config = consume_context::<config::Config>();
        let source_type = (config.capture.source)();
        let device_idx = (config.capture.device_idx)();
        let window_id = (config.capture.window_id)();
        let resolution = (config.capture.resolution)();
        let crop_coords = (config.capture.crop_coords)();

        Ok(Cap {
            source_type,
            device_idx,
            window_id,
            resolution,
            crop_coords,
            model,
        })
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

        fn tensor_ref(array: &Array4<f32>) -> Result<TensorRef<'_, f32>, CaptureError> {
            TensorRef::from_array_view(array).map_err(|e| {
                CaptureError::FrameProcessing(format!("Failed to create TensorRef: {}", e))
            })
        }
        let current = tensor_ref(&input_tensor)?;

        let model_latency_start = time::Instant::now();
        let outputs = match &self.model.temporal {
            None => self.model.session.run(ort::inputs![current]),
            Some(temporal) => {
                // Temporal model: frame t-gap as support, or the current frame itself until
                // enough frames of this size have been captured.
                let support = tensor_ref(
                    temporal
                        .history
                        .support(&input_tensor)
                        .unwrap_or(&input_tensor),
                )?;
                if temporal.support_idx == 0 {
                    self.model.session.run(ort::inputs![support, current])
                } else {
                    self.model.session.run(ort::inputs![current, support])
                }
            }
        }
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
        drop(outputs);
        if let Some(temporal) = &mut self.model.temporal {
            temporal.history.push(input_tensor);
        }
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
                libjpeg_turbo_rs::PixelFormat::Grayscale,
                predicted_w as usize,
                libjpeg_turbo_rs::Subsampling::S444,
            )
        } else {
            (
                libjpeg_turbo_rs::PixelFormat::Rgb,
                3 * (predicted_w as usize),
                libjpeg_turbo_rs::Subsampling::S420,
            )
        };

        let jpeg_data = libjpeg_turbo_rs::compress(
            &flat_data,
            predicted_w,
            predicted_h,
            pixel_format,
            85,
            subsamp,
        )
        .map_err(|e| {
            CaptureError::FrameProcessing(format!("Predicted image JPEG compression failed: {}", e))
        })?;

        let original_jpeg_data = libjpeg_turbo_rs::compress(
            &cropped_array.as_standard_layout().as_slice().unwrap(),
            width,
            height,
            libjpeg_turbo_rs::PixelFormat::Rgb,
            85,
            libjpeg_turbo_rs::Subsampling::S420,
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
        cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapRequest>,
    ) {
        thread::spawn(move || {
            let tx_panic = tx.clone();
            let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
                if let Err(e) = self.run_loop(&tx, cmd_rx) {
                    log_error!("Capture loop terminated unexpectedly: {}", e);
                    let _ = tx.send(CapMsg::Error(format!(
                        "Capture loop terminated unexpectedly: {}",
                        e
                    )));
                }
            }));
            if let Err(panic_info) = result {
                let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_info.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "Unknown panic".to_string()
                };
                log_error!("Capture thread panicked: {}", msg);
                let _ = tx_panic.send(CapMsg::Error(format!("Capture thread crashed: {}", msg)));
            }
        });
    }

    fn run_loop(
        &mut self,
        tx: &tokio::sync::mpsc::UnboundedSender<CapMsg>,
        mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<CapRequest>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut device = match camera::PlatformCamera::open(self.device_idx, self.resolution) {
            Ok(mut cam) => {
                match cam.open_stream() {
                    Ok(_) => debug!("Camera stream opened"),
                    Err(e) => {
                        log_error!("Camera stream open failed: {}", e);
                        let _ = tx.send(CapMsg::Error(format!("Camera stream open failed: {}", e)));
                    }
                }
                Some(cam)
            }
            Err(e) => {
                log_error!(
                    "Initial camera open failed (device {}): {}",
                    self.device_idx,
                    e
                );
                let _ = tx.send(CapMsg::Error(format!(
                    "Initial camera open failed (device {}): {}",
                    self.device_idx, e
                )));
                None
            }
        };

        if let Some(camera) = &mut device {
            Self::report_camera_formats(camera, tx);
        }

        let mut last_instant = time::Instant::now();
        let mut fps_count = 0;
        let mut model_latency: f64 = 0.0;

        loop {
            while let Ok(req) = cmd_rx.try_recv() {
                let CapRequest { command, reply } = req;

                match command {
                    CapCommand::UpdateModel(new_model) => {
                        self.model = new_model;
                    }
                    CapCommand::UpdateTimeGap(selection) => {
                        if let Some(temporal) = &mut self.model.temporal {
                            temporal.set_time_gap(selection);
                        }
                    }
                    CapCommand::UpdateDevice {
                        device_idx,
                        resolution,
                    } => {
                        let result = match device.as_mut() {
                            Some(cam) => cam.set_device_index(device_idx, resolution),
                            // The initial open failed; open the selected device fresh
                            // so the user can recover by picking another camera.
                            None => camera::PlatformCamera::open(device_idx, resolution).and_then(
                                |mut cam| {
                                    cam.open_stream()?;
                                    device = Some(cam);
                                    Ok(())
                                },
                            ),
                        };
                        match result {
                            Ok(()) => {
                                self.device_idx = device_idx;
                                if let Some(cam) = device.as_mut() {
                                    self.resolution = cam.resolution();
                                    Self::report_camera_formats(cam, tx);
                                }
                                let _ = reply.send(true);
                            }
                            Err(e) => {
                                log_error!("Failed to switch capture device: {}", e);
                                let _ = tx.send(CapMsg::Error(format!(
                                    "Failed to switch capture device: {}",
                                    e
                                )));
                                let _ = reply.send(false);
                            }
                        }
                    }
                    CapCommand::UpdateCrop(coords) => {
                        self.crop_coords = coords;
                    }
                    CapCommand::UpdateFormat(fmt_name) => {
                        if let Some(cam) = &mut device {
                            if let Err(e) = cam.set_format(&fmt_name) {
                                log_error!("Failed to change pixel format: {}", e);
                                let _ = tx.send(CapMsg::Error(format!(
                                    "Failed to change pixel format: {}",
                                    e
                                )));
                                let _ = reply.send(false);
                            } else {
                                self.resolution = cam.resolution();
                                let _ = reply.send(true);
                            }
                            Self::report_camera_formats(cam, tx);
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
                    if device.is_none() {
                        thread::sleep(time::Duration::from_secs(1));
                        continue;
                    }
                    if let Some(cam) = &mut device {
                        match cam.frame_rgb() {
                            Ok((rgb_pixels, width, height)) => {
                                self.resolution = (width, height);
                                match ArrayView3::from_shape(
                                    (height as usize, width as usize, 3),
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
