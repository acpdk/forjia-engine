use std::fmt;

use crate::budget::MAX_PICTURE_TRIANGLES;
use crate::letters::{MAX_DIFFERENT, MAX_PICTURE_LETTERS};
use crate::models::{MAX_PICTURE_BONES, MAX_PICTURE_PARTS};
use crate::particles::MAX_PICTURE_PARTICLES;

/// Largest width or height of a picture without a window, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 4096;

/// Why there is no picture.
#[derive(Debug)]
pub enum RenderError {
    /// This computer has no graphics driver, not even a software one.
    NoAdapter(String),
    /// The size is 0 or above [`MAX_IMAGE_SIDE`].
    BadSize(u32, u32),
    /// The models of the picture have more triangles, parts or bones than can be drawn in time.
    TooMuch,
    /// The effects of the picture have more particles than can be drawn in time.
    TooManyParticles,
    /// The texts of the picture have more letters than can be drawn.
    TooManyLetters,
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
            Self::TooMuch => write!(
                f,
                "the models of one picture have more than {MAX_PICTURE_TRIANGLES} \
                 triangles, {MAX_PICTURE_PARTS} materials or {MAX_PICTURE_BONES} bones together, counting each entity"
            ),
            Self::TooManyParticles => write!(
                f,
                "the effects of one picture have more than {MAX_PICTURE_PARTICLES} particles \
                 together, counting each entity"
            ),
            Self::TooManyLetters => write!(
                f,
                "the texts of one picture have more than {MAX_PICTURE_LETTERS} letters, or more \
                 than {MAX_DIFFERENT} different ones"
            ),
            Self::Gpu(reason) => write!(f, "the graphics driver failed: {reason}"),
        }
    }
}

impl std::error::Error for RenderError {}

pub(crate) fn gpu(error: impl fmt::Display) -> RenderError {
    RenderError::Gpu(error.to_string())
}
