use crate::error::CameraError;
use libjpeg_turbo_rs::{Decoder, PixelFormat};
use nokhwa::{pixel_format::RgbFormat, utils::FrameFormat, Buffer};

/// Decode according to the negotiated format, rejecting malformed frames without
/// unwinding through the capture loop. Never guess a raw format from JPEG bytes.
pub(super) fn decode_rgb_frame(frame: &Buffer) -> Result<(Vec<u8>, u32, u32), CameraError> {
    let resolution = frame.resolution();
    let (width, height) = (resolution.width(), resolution.height());
    let format = frame.source_frame_format();
    let data = frame.buffer();
    let error = |message: String| {
        CameraError::FrameCapture(format!("{format} {width}x{height}: {message}"))
    };

    let pixels = (width as usize)
        .checked_mul(height as usize)
        .filter(|&size| size > 0)
        .ok_or_else(|| error("Invalid frame dimensions".into()))?;
    let rgb_size = pixels
        .checked_mul(3)
        .ok_or_else(|| error("Frame dimensions overflow RGB buffer size".into()))?;

    let rgb = if format == FrameFormat::MJPEG {
        if !data.starts_with(&[0xff, 0xd8]) {
            return Err(error(format!(
                "Expected JPEG SOI (FF D8), received {:02X?} ({} bytes); check the camera pixel format",
                &data[..data.len().min(4)], data.len()
            )));
        }

        // nokhwa's MJPEG decoder uses mozjpeg, whose fatal-error callback
        // unwinds even though decode_image returns Result. Use the Rust decoder
        // directly so malformed camera frames remain ordinary recoverable errors.
        let mut decoder = Decoder::new(data).map_err(|e| error(e.to_string()))?;
        let header = decoder.header();
        if u32::from(header.width) != width || u32::from(header.height) != height {
            return Err(error(format!(
                "JPEG dimensions {}x{} do not match the negotiated camera format",
                header.width, header.height
            )));
        }
        decoder.set_max_pixels(pixels);
        decoder.set_output_format(PixelFormat::Rgb);
        decoder
            .decode_image()
            .map_err(|e| error(e.to_string()))?
            .data
    } else {
        // Raw decoders assume tightly packed buffers. Validate lengths and
        // chroma dimensions before handing the buffer to nokhwa.
        let expected_size = match format {
            FrameFormat::RAWRGB | FrameFormat::RAWBGR => rgb_size,
            FrameFormat::GRAY => pixels,
            FrameFormat::YUYV if width % 2 == 0 => pixels * 2,
            FrameFormat::NV12 if width % 2 == 0 && height % 2 == 0 => rgb_size / 2,
            _ => {
                return Err(error(
                    "Invalid chroma dimensions for this pixel format".into(),
                ))
            }
        };
        if data.len() != expected_size {
            return Err(error(format!(
                "Expected {expected_size} pixel bytes, received {}",
                data.len()
            )));
        }
        frame
            .decode_image::<RgbFormat>()
            .map_err(|e| error(e.to_string()))?
            .into_raw()
    };

    if rgb.len() != rgb_size {
        return Err(error(format!(
            "Expected {rgb_size} RGB bytes, decoded {}",
            rgb.len()
        )));
    }
    Ok((rgb, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use libjpeg_turbo_rs::{compress, Subsampling};
    use nokhwa::utils::Resolution;

    fn frame(data: &[u8], format: FrameFormat, width: u32, height: u32) -> Buffer {
        Buffer::new(Resolution::new(width, height), data, format)
    }

    #[test]
    fn non_jpeg_mjpeg_returns_an_error_and_next_frame_still_decodes() {
        let error = decode_rgb_frame(&frame(&[0x28, 0x00, 0x28, 0x00], FrameFormat::MJPEG, 2, 1))
            .unwrap_err()
            .to_string();
        assert!(error.contains("[28, 00"), "{error}");
        assert!(error.contains("MJPEG"), "{error}");

        let jpeg = compress(
            &[128; 8 * 8 * 3],
            8,
            8,
            PixelFormat::Rgb,
            95,
            Subsampling::S444,
        )
        .unwrap();
        let (rgb, width, height) =
            decode_rgb_frame(&frame(&jpeg, FrameFormat::MJPEG, 8, 8)).unwrap();
        assert_eq!((width, height), (8, 8));
        assert_eq!(rgb.len(), 8 * 8 * 3);
        assert!(rgb.iter().all(|&sample| sample.abs_diff(128) <= 2));
    }

    #[test]
    fn empty_and_truncated_jpeg_frames_return_errors() {
        for data in [&[][..], &[0xff], &[0xff, 0xd8], &[0xff, 0xd8, 0xff, 0xd9]] {
            assert!(decode_rgb_frame(&frame(data, FrameFormat::MJPEG, 8, 8)).is_err());
        }
        let jpeg = compress(
            &[128; 8 * 8 * 3],
            8,
            8,
            PixelFormat::Rgb,
            95,
            Subsampling::S444,
        )
        .unwrap();
        assert!(
            decode_rgb_frame(&frame(&jpeg[..jpeg.len() / 2], FrameFormat::MJPEG, 8, 8)).is_err()
        );
    }

    #[test]
    fn jpeg_dimensions_must_match_camera_metadata() {
        let jpeg = compress(
            &[128; 8 * 8 * 3],
            8,
            8,
            PixelFormat::Rgb,
            95,
            Subsampling::S444,
        )
        .unwrap();
        let error = decode_rgb_frame(&frame(&jpeg, FrameFormat::MJPEG, 16, 8))
            .unwrap_err()
            .to_string();
        assert!(error.contains("JPEG dimensions 8x8"), "{error}");
    }

    #[test]
    fn grayscale_jpeg_is_expanded_to_rgb() {
        let jpeg = compress(
            &[96; 8 * 8],
            8,
            8,
            PixelFormat::Grayscale,
            95,
            Subsampling::S444,
        )
        .unwrap();
        let (rgb, _, _) = decode_rgb_frame(&frame(&jpeg, FrameFormat::MJPEG, 8, 8)).unwrap();
        assert_eq!(rgb.len(), 8 * 8 * 3);
        assert!(rgb.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    #[test]
    fn raw_frames_use_their_declared_format() {
        for (data, format, expected) in [
            (
                vec![40, 0, 80, 10, 20, 30],
                FrameFormat::RAWRGB,
                vec![40, 0, 80, 10, 20, 30],
            ),
            (
                vec![40, 0, 80, 10, 20, 30],
                FrameFormat::RAWBGR,
                vec![80, 0, 40, 30, 20, 10],
            ),
            (vec![40, 0], FrameFormat::GRAY, vec![40, 40, 40, 0, 0, 0]),
        ] {
            let (rgb, width, height) = decode_rgb_frame(&frame(&data, format, 2, 1)).unwrap();
            assert_eq!((width, height), (2, 1));
            assert_eq!(rgb, expected);
        }
        assert_eq!(
            decode_rgb_frame(&frame(&[16, 128, 16, 128], FrameFormat::YUYV, 2, 1))
                .unwrap()
                .0
                .len(),
            6
        );
        assert_eq!(
            decode_rgb_frame(&frame(&[16, 16, 16, 16, 128, 128], FrameFormat::NV12, 2, 2))
                .unwrap()
                .0
                .len(),
            12
        );
    }

    #[test]
    fn invalid_raw_lengths_and_dimensions_return_errors() {
        for format in [
            FrameFormat::RAWRGB,
            FrameFormat::RAWBGR,
            FrameFormat::GRAY,
            FrameFormat::YUYV,
            FrameFormat::NV12,
        ] {
            assert!(decode_rgb_frame(&frame(&[0], format, 2, 2)).is_err());
            assert!(decode_rgb_frame(&frame(&[], format, 0, 0)).is_err());
        }
        assert!(decode_rgb_frame(&frame(&[0; 6], FrameFormat::YUYV, 3, 1)).is_err());
        assert!(decode_rgb_frame(&frame(&[0; 6], FrameFormat::NV12, 1, 4)).is_err());
    }
}
