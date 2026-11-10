#[derive(Debug, Clone)]
pub struct CameraInfo {
    /// Device index used to open the camera.
    pub index: usize,
    /// Human-readable device name reported by the OS / driver.
    pub name: String,
}

/// Describes a single pixel format supported by a camera.
#[derive(Debug, Clone)]
pub struct FrameFormat {
    /// Human-readable description of the format.
    pub description: String,
}

impl std::fmt::Display for FrameFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.description)
    }
}
