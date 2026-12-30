use std::cell::{OnceCell, RefCell};

use forja_schema::{Camera, FAR_METRES, NEAR_METRES, Projection};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::finish::{create_step, fill};
use crate::frame::to_bytes;
use crate::painter::{DEPTH, LIGHT, MOVES};
use crate::past::Past;

/// Pictures that one alone joins. They are of the same moment, each moved to another place.
pub(crate) const PICTURES: u32 = 16;

/// Joins pictures that follow each other, so that edges are smooth and do not shake.
pub(crate) struct Steady {
    /// Made with the first picture that is joined.
    pipeline: OnceCell<wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    /// Takes the place of the moves when nothing moved.
    still: wgpu::TextureView,
    last: RefCell<Last>,
}

#[derive(Default)]
struct Last {
    /// Pictures so far, which say how much the next one is moved.
    count: u32,
    kept: Option<Kept>,
    past: Option<Past>,
}

/// What the next picture needs of the last one.
struct Kept {
    /// All the pictures joined.
    light: wgpu::TextureView,
    size: (u32, u32),
    depth: wgpu::TextureView,
    moves: wgpu::TextureView,
}

/// A picture to join to the ones before.
pub(crate) struct Fresh<'a> {
    pub(crate) light: &'a wgpu::TextureView,
    pub(crate) depth: wgpu::TextureView,
    pub(crate) camera: &'a Camera,
    /// Where what moved was.
    pub(crate) moves: Option<wgpu::TextureView>,
    /// From the scene to it, before it was moved.
    pub(crate) matrix: Mat4,
    /// Whether everything is where it was in the last one, and as lit.
    pub(crate) is_same: bool,
    /// From the scene to the last one.
    pub(crate) last: Mat4,
    /// EXPERIMENT: which pixels were skipped.
    pub(crate) rates: Option<wgpu::TextureView>,
}

impl Steady {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("steady"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline: OnceCell::new(),
            sampler,
            still: create_step(device, MOVES, (1, 1)),
            last: RefCell::default(),
        }
    }

    /// The next picture is the first one.
    pub(crate) fn forget(&self) {
        self.last.take();
    }

    /// Where things were in the last picture. After it nobody knows, until [`Self::remember`].
    pub(crate) fn take_past(&self) -> Option<Past> {
        self.last.borrow_mut().past.take()
    }

    pub(crate) fn remember(&self, past: Past) {
        self.last.borrow_mut().past = Some(past);
    }

    /// EXPERIMENT: what the choice of pixels needs of the last picture.
    pub(crate) fn before(&self, matrix: Mat4, to: Mat4) -> Option<crate::focus::Before> {
        let last = self.last.borrow();
        let kept = last.kept.as_ref()?;
        let to_last = to.as_dmat4().mul_mat4(&matrix.as_dmat4().inverse()).as_mat4();
        let (light, depth) = (kept.light.clone(), kept.depth.clone());
        Some(crate::focus::Before { light, depth, to_last, count: last.count })
    }

    /// How many pictures are joined before the next one.
    pub(crate) fn count(&self) -> u32 {
        self.last.borrow().count
    }

    /// How much of a pixel the next picture is moved to the right and down, up to half to each side.
    pub(crate) fn shift(&self) -> [f32; 2] {
        let place = (self.last.borrow().count % PICTURES).saturating_add(1);
        [spread(place, 2) - 0.5, spread(place, 3) - 0.5]
    }

    /// Joins a picture that was moved by [`Self::shift`] to those before, in one of `size`.
    pub(crate) fn join(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        fresh: Fresh<'_>,
        size: (u32, u32),
    ) -> wgpu::TextureView {
        let shift = self.shift();
        let mut last = self.last.borrow_mut();
        let kept = last.kept.take().filter(|kept| kept.size == size);
        let has_last = kept.is_some();
        let kept = kept.unwrap_or_else(|| Kept {
            light: create_step(device, LIGHT, size),
            size,
            depth: create_step(device, DEPTH, (1, 1)),
            moves: self.still.clone(),
        });
        // In 64 bits, because far things are only told apart by the last digits.
        let to_last = fresh.last.as_dmat4().mul_mat4(&fresh.matrix.as_dmat4().inverse());
        let is_deep = matches!(fresh.camera.projection, Projection::Perspective { .. });
        let is = |it| if it { 1.0 } else { 0.0 };
        let mut numbers = to_last.as_mat4().to_cols_array().to_vec();
        numbers.extend(shift);
        numbers.extend([is(has_last), is(is_deep), NEAR_METRES, FAR_METRES]);
        numbers.extend([is(fresh.is_same), 0.0]);
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("steady"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let light = create_step(device, LIGHT, size);
        let moves = fresh.moves.unwrap_or_else(|| self.still.clone());
        let rates = fresh.rates.unwrap_or_else(|| self.still.clone());
        let entries = [
            (8, wgpu::BindingResource::TextureView(&rates)),
            (0, wgpu::BindingResource::TextureView(fresh.light)),
            (1, wgpu::BindingResource::TextureView(&fresh.depth)),
            (2, wgpu::BindingResource::TextureView(&kept.light)),
            (3, wgpu::BindingResource::TextureView(&kept.depth)),
            (4, wgpu::BindingResource::Sampler(&self.sampler)),
            (5, numbers.as_entire_binding()),
            (6, wgpu::BindingResource::TextureView(&moves)),
            (7, wgpu::BindingResource::TextureView(&kept.moves)),
        ];
        let pipeline = self.pipeline.get_or_init(|| create_pipeline(device));
        fill(device, encoder, pipeline, &entries, (&light, 0.0));
        last.count = last.count.wrapping_add(1);
        last.kept = Some(Kept { light: light.clone(), size, depth: fresh.depth, moves });
        light
    }
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("steady"),
        source: wgpu::ShaderSource::Wgsl(crate::focus::source(include_str!("steady.wgsl")).into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("steady"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            targets: &[Some(LIGHT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// `matrix` for a picture of `size` that is moved by `shift` pixels to the right and down.
pub(crate) fn moved(matrix: Mat4, shift: [f32; 2], (width, height): (u32, u32)) -> Mat4 {
    let [right, down] = shift;
    let step = Vec3::new(2.0 * right / width as f32, -2.0 * down / height as f32, 0.0);
    Mat4::from_translation(step).mul_mat4(&matrix)
}

/// The Halton sequence: numbers between 0 and 1 that are never near those before.
fn spread(mut place: u32, base: u8) -> f32 {
    let (mut found, mut share) = (0.0, 1.0);
    let base = u32::from(base).max(1);
    while let (Some(next), Some(digit)) = (place.checked_div(base), place.checked_rem(base))
        && place > 0
    {
        share /= base as f32;
        found += share * digit as f32;
        place = next;
    }
    found
}
