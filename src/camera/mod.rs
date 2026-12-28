mod decode;
#[cfg(test)]
mod tests;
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

        decode::decode_rgb_frame(&frame)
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
        let previous_format = self.camera.camera_format();
        let was_streaming = self.camera.is_stream_open();

        // nokhwa's V4L backend can leave its cached format unchanged when the
        // format is changed during streaming. Stop first so pixels and metadata
        // are updated together before the next frame is read.
        if was_streaming {
            self.camera
                .stop_stream()
                .map_err(|e| CameraError::StreamInit(e.to_string()))?;
        }

        let result = self.camera.set_frame_format(fmt).and_then(|()| {
            if was_streaming {
                self.camera.open_stream()
            } else {
                Ok(())
            }
        });

        if let Err(error) = result {
            let restore = self
                .camera
                .stop_stream()
                .and_then(|()| {
                    self.camera
                        .set_camera_requset(RequestedFormat::new::<RgbFormat>(
                            RequestedFormatType::Exact(previous_format),
                        ))
                        .map(|_| ())
                })
                .and_then(|()| {
                    if was_streaming {
                        self.camera.open_stream()
                    } else {
                        Ok(())
                    }
                });
            let reason = match restore {
                Ok(()) => format!("Failed to switch to {name}: {error}; previous format restored"),
                Err(restore_error) => format!(
                    "Failed to switch to {name}: {error}; could not restore previous format: {restore_error}"
                ),
            };
            return Err(CameraError::FormatError(reason));
        }

        Ok(())
    }

    /// Switch to another device, negotiating a format from that device's own
    /// format list. On failure the previous device keeps streaming.
    ///
    /// Do not use nokhwa's `Camera::set_index`: it reopens the new device with
    /// `Exact(<current format>)`, and the Media Foundation backend reports the
    /// current frame rate as the MF_MT_FRAME_RATE denominator (always 1 FPS),
    /// so no device can satisfy the request and every switch fails.
    pub fn set_device_index(
        &mut self,
        idx: usize,
        resolution: (u32, u32),
    ) -> Result<(), CameraError> {
        let was_streaming = self.camera.is_stream_open();
        if was_streaming {
            self.camera
                .stop_stream()
                .map_err(|e| CameraError::StreamInit(e.to_string()))?;
        }

        let next = Self::open(idx, resolution).and_then(|mut next| {
            if was_streaming {
                next.open_stream()?;
            }
            Ok(next)
        });

        match next {
            Ok(next) => {
                // Dropping the previous camera releases its device handle.
                *self = next;
                Ok(())
            }
            Err(error) => {
                if was_streaming {
                    if let Err(restore_error) = self.open_stream() {
                        return Err(CameraError::DeviceError(format!(
                            "{error}; could not restore previous camera: {restore_error}"
                        )));
                    }
                }
                Err(error)
            }
        }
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
