mod types;
use crate::error::CameraError;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraIndex, FrameFormat as NokhwaFrameFormat, RequestedFormat,
    RequestedFormatType, Resolution,
};
use nokhwa::Camera;
pub use types::*;

/// A camera device opened through nokhwa's cross-platform API.
pub struct PlatformCamera {
    camera: Camera,
}

impl PlatformCamera {
    pub fn open(index: usize, resolution: (u32, u32)) -> Result<Self, CameraError> {
        let cam_index = CameraIndex::Index(index as u32);
        let requested =
            RequestedFormat::new::<RgbFormat>(RequestedFormatType::HighestResolution(Resolution {
                width_x: resolution.0,
                height_y: resolution.1,
            }));

        let camera = Camera::new(cam_index, requested).map_err(|e| CameraError::DeviceOpen {
            device_idx: index,
            reason: e.to_string(),
        })?;

        Ok(Self { camera })
    }

    pub fn open_stream(&mut self) -> Result<(), CameraError> {
        self.camera
            .open_stream()
            .map_err(|e| CameraError::StreamInit(e.to_string()))
    }

    /// Returns the decoded RGB pixel data along with (width, height).
    pub fn frame_rgb(&mut self) -> Result<(Vec<u8>, u32, u32), CameraError> {
        let frame = self
            .camera
            .frame()
            .map_err(|e| CameraError::FrameCapture(e.to_string()))?;

        let resolution = frame.resolution();
        let decoded = frame
            .decode_image::<RgbFormat>()
            .map_err(|e| CameraError::FrameCapture(format!("Frame decode failed: {}", e)))?;

        Ok((decoded.into_raw(), resolution.width(), resolution.height()))
    }

    pub fn resolution(&self) -> (u32, u32) {
        let res = self.camera.resolution();
        (res.width(), res.height())
    }

    fn parse_frame_format(name: &str) -> Result<NokhwaFrameFormat, CameraError> {
        match name {
            "MJPEG" => Ok(NokhwaFrameFormat::MJPEG),
            "YUYV" => Ok(NokhwaFrameFormat::YUYV),
            "NV12" => Ok(NokhwaFrameFormat::NV12),
            "GRAY" => Ok(NokhwaFrameFormat::GRAY),
            "RAWRGB" => Ok(NokhwaFrameFormat::RAWRGB),
            "RAWBGR" => Ok(NokhwaFrameFormat::RAWBGR),
            _ => Err(CameraError::FormatError(format!(
                "Unknown frame format: {}",
                name
            ))),
        }
    }

    pub fn enumerate_formats(&mut self) -> Result<Vec<super::camera::FrameFormat>, CameraError> {
        let formats = self
            .camera
            .compatible_camera_formats()
            .map_err(|e| CameraError::FormatError(e.to_string()))?;

        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        for fmt in formats {
            let desc = format!("{}", fmt.format());
            if seen.insert(desc.clone()) {
                result.push(super::camera::FrameFormat { description: desc });
            }
        }
        Ok(result)
    }

    pub fn current_format_string(&self) -> String {
        format!("{}", self.camera.frame_format())
    }

    pub fn set_format(&mut self, name: &str) -> Result<(), CameraError> {
        let fmt = Self::parse_frame_format(name)?;

        self.camera.set_frame_format(fmt).map_err(|e| {
            CameraError::FormatError(format!(
                "Failed to reopen camera with format {}: {}",
                name, e
            ))
        })
    }

    pub fn set_device_index(&mut self, idx: usize) -> Result<(), CameraError> {
        let cam_index = CameraIndex::Index(idx as u32);
        self.camera.set_index(&cam_index).map_err(|e| {
            CameraError::DeviceError(format!(
                "Failed to reopen camera with device {}: {}",
                idx, e
            ))
        })
    }
}

pub fn enumerate_devices() -> Vec<CameraInfo> {
    match nokhwa::query(ApiBackend::Auto) {
        Ok(devices) => devices
            .into_iter()
            .enumerate()
            .map(|(i, info)| CameraInfo {
                index: i,
                name: info.human_name().to_string(),
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}
