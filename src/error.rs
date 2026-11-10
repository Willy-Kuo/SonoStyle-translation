//! Centralized error types for the SonoStyle-Translation application.
//!
//! This module defines domain-specific error enums using `thiserror` so every
//! error carries human-readable context and can be pattern-matched or displayed
//! in the UI notification system.

use std::path;

use thiserror::Error;

// ---------------------------------------------------------------------------
// Top-level application error
// ---------------------------------------------------------------------------

/// The top-level error type that unifies all domain errors.
/// UI code can match on the variant to decide severity / icon.
#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Capture(#[from] CaptureError),

    #[error(transparent)]
    Model(#[from] ModelError),

    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error(transparent)]
    System(#[from] SystemError),
}

// ---------------------------------------------------------------------------
// Capture errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("Failed to open capture device (index {device_idx}): {reason}")]
    DeviceOpen { device_idx: usize, reason: String },

    #[error("Failed to initialize video stream: {0}")]
    StreamInit(String),

    #[error("Frame decoding failed: {0}")]
    FrameDecode(String),

    #[error("Window capture failed: {0}")]
    WindowCapture(String),

    #[error("Unsupported image format: {format:?}")]
    UnsupportedFormat { format: [u8; 4] },

    #[error("Frame processing failed: {0}")]
    FrameProcessing(String),
}

// ---------------------------------------------------------------------------
// Model / Inference errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("Model file not found: {path}")]
    FileNotFound { path: path::PathBuf },

    #[error("Failed to create ONNX Runtime Session: {0}")]
    SessionInit(String),

    #[error("Inference execution failed: {0}")]
    Inference(String),

    #[error("Postprocessing failed: {0}")]
    Postprocess(String),
}

// ---------------------------------------------------------------------------
// Configuration errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Failed to read config file '{path}': {reason}")]
    ReadFailed { path: String, reason: String },

    #[error("Config file parse error '{path}': {reason}")]
    ParseFailed { path: String, reason: String },

    #[error("Failed to write config file '{path}': {reason}")]
    WriteFailed { path: String, reason: String },

    #[error("Failed to serialize config: {0}")]
    SerializeFailed(String),
}

// ---------------------------------------------------------------------------
// System / hardware errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum SystemError {
    #[error("NVML initialization failed: {0}")]
    NvmlInit(String),

    #[error("GPU info query failed: {0}")]
    GpuQuery(String),
}

// ---------------------------------------------------------------------------
// Camera abstraction errors
// ---------------------------------------------------------------------------

/// Errors originating from the cross-platform camera abstraction layer.
#[derive(Debug, Error)]
pub enum CameraError {
    #[error("Failed to open camera device (index {device_idx}): {reason}")]
    DeviceOpen { device_idx: usize, reason: String },

    #[error("Failed to enumerate camera devices: {0}")]
    EnumerationFailed(String),

    #[error("Camera format error: {0}")]
    FormatError(String),

    #[error("Camera device error: {0}")]
    DeviceError(String),

    #[error("Camera stream initialization failed: {0}")]
    StreamInit(String),

    #[error("Frame capture failed: {0}")]
    FrameCapture(String),

    #[error("Platform initialization failed: {0}")]
    PlatformInit(String),

    #[error("Camera capture not supported on this platform")]
    PlatformNotSupported,
}
