use super::*;
use nokhwa::{camera_traits::CaptureBackendTrait, utils::*, Buffer, NokhwaError};
use std::{borrow::Cow, collections::HashMap};

// Model a device that requires a stopped stream for format negotiation, and can
// reject a format or fail to restart. No camera or GPU is needed for these tests.
struct TestCamera {
    info: nokhwa::utils::CameraInfo,
    format: CameraFormat,
    streaming: bool,
    reject_format: bool,
    fail_restart: bool,
}

impl TestCamera {
    fn open(reject_format: bool, fail_restart: bool) -> PlatformCamera {
        let index = CameraIndex::Index(0);
        let backend = Self {
            info: nokhwa::utils::CameraInfo::new("Test camera", "", "", index.clone()),
            format: CameraFormat::new_from(2, 2, NokhwaFrameFormat::RAWRGB, 30),
            streaming: true,
            reject_format,
            fail_restart,
        };
        PlatformCamera {
            camera: Camera::with_custom(index, ApiBackend::Auto, Box::new(backend)),
        }
    }
}

impl CaptureBackendTrait for TestCamera {
    fn backend(&self) -> ApiBackend {
        ApiBackend::Auto
    }
    fn camera_info(&self) -> &nokhwa::utils::CameraInfo {
        &self.info
    }
    fn refresh_camera_format(&mut self) -> Result<(), NokhwaError> {
        Ok(())
    }
    fn camera_format(&self) -> CameraFormat {
        self.format
    }

    fn set_camera_format(&mut self, format: CameraFormat) -> Result<(), NokhwaError> {
        if self.streaming {
            return Err(NokhwaError::GeneralError(
                "Cannot negotiate a running stream".into(),
            ));
        }
        if self.reject_format && format.format() == NokhwaFrameFormat::YUYV {
            return Err(NokhwaError::GeneralError("Device rejected YUYV".into()));
        }
        self.format = format;
        Ok(())
    }
    fn compatible_list_by_resolution(
        &mut self,
        _: NokhwaFrameFormat,
    ) -> Result<HashMap<Resolution, Vec<u32>>, NokhwaError> {
        Ok(HashMap::from([(self.resolution(), vec![30])]))
    }
    fn compatible_fourcc(&mut self) -> Result<Vec<NokhwaFrameFormat>, NokhwaError> {
        Ok(vec![NokhwaFrameFormat::RAWRGB, NokhwaFrameFormat::YUYV])
    }
    fn resolution(&self) -> Resolution {
        self.format.resolution()
    }
    fn set_resolution(&mut self, _: Resolution) -> Result<(), NokhwaError> {
        Err(NokhwaError::UnsupportedOperationError(ApiBackend::Auto))
    }
    fn frame_rate(&self) -> u32 {
        self.format.frame_rate()
    }
    fn set_frame_rate(&mut self, _: u32) -> Result<(), NokhwaError> {
        Err(NokhwaError::UnsupportedOperationError(ApiBackend::Auto))
    }
    fn frame_format(&self) -> NokhwaFrameFormat {
        self.format.format()
    }
    fn set_frame_format(&mut self, format: NokhwaFrameFormat) -> Result<(), NokhwaError> {
        let mut next = self.format;
        next.set_format(format);
        self.set_camera_format(next)
    }
    fn camera_control(&self, _: KnownCameraControl) -> Result<CameraControl, NokhwaError> {
        Err(NokhwaError::UnsupportedOperationError(ApiBackend::Auto))
    }
    fn camera_controls(&self) -> Result<Vec<CameraControl>, NokhwaError> {
        Ok(vec![])
    }
    fn set_camera_control(
        &mut self,
        _: KnownCameraControl,
        _: ControlValueSetter,
    ) -> Result<(), NokhwaError> {
        Err(NokhwaError::UnsupportedOperationError(ApiBackend::Auto))
    }
    fn open_stream(&mut self) -> Result<(), NokhwaError> {
        if self.fail_restart && self.frame_format() == NokhwaFrameFormat::YUYV {
            return Err(NokhwaError::OpenStreamError(
                "Cannot start YUYV stream".into(),
            ));
        }
        self.streaming = true;
        Ok(())
    }
    fn is_stream_open(&self) -> bool {
        self.streaming
    }
    fn frame(&mut self) -> Result<Buffer, NokhwaError> {
        if !self.streaming {
            return Err(NokhwaError::ReadFrameError("Stream is stopped".into()));
        }
        let data = match self.frame_format() {
            NokhwaFrameFormat::YUYV => vec![16, 128, 16, 128, 16, 128, 16, 128],
            _ => vec![0; 12],
        };
        Ok(Buffer::new(self.resolution(), &data, self.frame_format()))
    }
    fn frame_raw(&mut self) -> Result<Cow<'_, [u8]>, NokhwaError> {
        Err(NokhwaError::UnsupportedOperationError(ApiBackend::Auto))
    }
    fn stop_stream(&mut self) -> Result<(), NokhwaError> {
        self.streaming = false;
        Ok(())
    }
}

#[test]
fn switching_format_keeps_capture_running_with_matching_metadata() {
    let mut camera = TestCamera::open(false, false);
    camera.set_format("YUYV").unwrap();
    assert_eq!(camera.current_format_string(), "YUYV");
    let (pixels, width, height) = camera.frame_rgb().unwrap();
    assert_eq!((width, height, pixels.len()), (2, 2, 12));
}

#[test]
fn rejected_format_or_failed_restart_restores_working_capture() {
    for (reject, fail_restart) in [(true, false), (false, true)] {
        let mut camera = TestCamera::open(reject, fail_restart);
        assert!(camera.set_format("YUYV").is_err());
        assert_eq!(camera.current_format_string(), "RAWRGB");
        assert_eq!(camera.frame_rgb().unwrap().0, vec![0; 12]);
    }
}

#[test]
fn querying_formats_does_not_interrupt_the_active_stream() {
    let mut camera = TestCamera::open(false, false);
    let formats: Vec<String> = camera
        .enumerate_formats()
        .unwrap()
        .into_iter()
        .map(|f| f.to_string())
        .collect();
    assert!(formats.contains(&"RAWRGB".into()) && formats.contains(&"YUYV".into()));
    assert_eq!(camera.current_format_string(), "RAWRGB");
    assert_eq!(camera.frame_rgb().unwrap().0.len(), 12);
}

#[test]
fn invalid_format_name_leaves_the_stream_untouched() {
    let mut camera = TestCamera::open(false, false);
    assert!(camera.set_format("invalid").is_err());
    assert_eq!(camera.current_format_string(), "RAWRGB");
    assert_eq!(camera.frame_rgb().unwrap().0.len(), 12);
}

#[test]
#[ignore = "requires two physical cameras"]
fn switching_between_real_devices_delivers_frames() {
    let devices = enumerate_devices();
    assert!(devices.len() >= 2, "need two cameras, found {devices:?}");
    let resolution = (640, 480);
    let mut camera = PlatformCamera::open(devices[0].index, resolution).unwrap();
    camera.open_stream().unwrap();
    // Round trip: every other device, then back to the first one.
    for device in devices[1..].iter().chain(&devices[..1]) {
        camera
            .set_device_index(device.index, resolution)
            .unwrap_or_else(|e| panic!("switch to {device:?}: {e}"));
        let (pixels, width, height) = (0..30)
            .find_map(|_| camera.frame_rgb().ok())
            .unwrap_or_else(|| panic!("no decodable frame from {device:?}"));
        assert_eq!((width, height), resolution, "{device:?}");
        assert_eq!(pixels.len(), 640 * 480 * 3, "{device:?}");
    }
}
