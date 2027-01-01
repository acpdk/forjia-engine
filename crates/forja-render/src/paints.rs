//! What draws images mixed with what is behind them.

use std::cell::LazyCell;

use forja_schema::{Blend, Paint};

use crate::view::{LatePipeline, Stage};

/// The numbers that the shaders read for each image: how much is seen, and its mix.
pub(crate) fn paint_numbers(paint: &Paint) -> [f32; 2] {
    // As `MIX_` in `sprite_place.wgsl`.
    let mix = match paint.blend {
        Blend::Over => 0.0,
        Blend::Add => 1.0,
        Blend::Multiply => 2.0,
        Blend::Screen => 3.0,
    };
    [paint.opacity, mix]
}

/// Whether what has this paint casts shadows, like a pixel that is as opaque.
pub(crate) fn casts_shadow(paint: &Paint) -> bool {
    paint.blend == Blend::Over && paint.opacity >= 0.5
}

/// What the graphics card does with what a shader gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mix {
    /// Hides or adds, as the shader says for each pixel.
    Over,
    Multiply,
    Screen,
}

impl Mix {
    pub(crate) fn of(blend: Blend) -> Self {
        match blend {
            Blend::Over | Blend::Add => Self::Over,
            Blend::Multiply => Self::Multiply,
            Blend::Screen => Self::Screen,
        }
    }

    fn state(self) -> wgpu::BlendState {
        let color = |src_factor, dst_factor| wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            },
            // The opacity of the picture stays.
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        match self {
            Self::Over => wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            Self::Multiply => color(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Zero),
            Self::Screen => color(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrc),
        }
    }
}

/// What draws the images of one shader with each mix, each made when it is first used.
pub(crate) struct Painters {
    picture: [LatePipeline; 3],
    around: [LatePipeline; 3],
    flat: [LatePipeline; 3],
    bounces: Option<[LatePipeline; 2]>,
}

impl Painters {
    /// `create` makes the pipeline of a stage with a mix.
    pub(crate) fn new<F>(create: F) -> Self
    where
        F: Fn(Stage, wgpu::BlendState) -> LatePipeline,
    {
        let all =
            |stage| [Mix::Over, Mix::Multiply, Mix::Screen].map(|mix| create(stage, mix.state()));
        Self {
            picture: all(Stage::Picture),
            around: all(Stage::Around),
            flat: all(Stage::Flat),
            bounces: None,
        }
    }

    /// The same with what draws a flat level for the light that bounces.
    pub(crate) fn with_bounces(
        self,
        create: impl Fn(Stage, wgpu::BlendState) -> LatePipeline,
    ) -> Self {
        let bounces = [Stage::Blockers, Stage::Backs].map(|stage| create(stage, Mix::Over.state()));
        Self { bounces: Some(bounces), ..self }
    }

    pub(crate) fn get(&self, stage: Stage, mix: Mix) -> &LatePipeline {
        match (&self.bounces, stage) {
            (Some([blockers, _]), Stage::Blockers) => return blockers,
            (Some([_, backs]), Stage::Backs) => return backs,
            _ => {}
        }
        let [over, multiply, screen] = match stage {
            Stage::Around => &self.around,
            Stage::Flat => &self.flat,
            _ => &self.picture,
        };
        match mix {
            Mix::Over => over,
            Mix::Multiply => multiply,
            Mix::Screen => screen,
        }
    }

    /// Makes one now, and not in the middle of a game.
    pub(crate) fn get_ready(&self, mix: Mix) {
        LazyCell::force(self.get(Stage::Picture, mix));
    }
}
