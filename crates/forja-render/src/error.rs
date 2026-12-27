use std::fmt;

use crate::MAX_IMAGE_SIDE;

/// Why there is no picture.
#[derive(Debug)]
pub enum RenderError {
    /// This computer has no graphics driver, not even a software one.
    NoAdapter(String),
    /// The size is 0 or above [`MAX_IMAGE_SIDE`].
    BadSize(u32, u32),
    /// The graphics driver refused the work.
    Gpu(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(reason) => write!(f, "no graphics driver found: {reason}"),
            Self::BadSize(width, height) => {
                write!(f, "{width}x{height} is not between 1x1 and {MAX_IMAGE_SIDE} pixels a side")
            }
            Self::Gpu(reason) => write!(f, "the graphics driver failed: {reason}"),
        }
    }
}

impl std::error::Error for RenderError {}

pub(crate) fn gpu(error: impl fmt::Display) -> RenderError {
    RenderError::Gpu(error.to_string())
}
