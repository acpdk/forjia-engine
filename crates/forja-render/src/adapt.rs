use std::cell::{OnceCell, RefCell};

use wgpu::util::DeviceExt;

use crate::Frame;
use crate::finish::{create_pipeline, create_step, fill};
use crate::frame::to_bytes;
use crate::picture_device::PictureDevice;

/// One number with 32 bits, because in 16 the small steps of many pictures per second are lost.
const NUMBER: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// Cells of a side of the picture whose brightness is measured; `adapt.wgsl` has the same number.
const CELLS: u32 = 32;

/// Finds the exposure that the brightness of the pictures asks for, and goes to it little by little.
pub(crate) struct Adapt {
    /// Made with the first picture that asks for it.
    pipelines: OnceCell<Pipelines>,
    sampler: wgpu::Sampler,
    /// The exposure of the last picture and its tick.
    last: RefCell<Option<(wgpu::Texture, u64)>>,
}

struct Pipelines {
    measure: wgpu::RenderPipeline,
    adapt: wgpu::RenderPipeline,
    /// Takes the place of the last exposure when there is none.
    nothing: wgpu::TextureView,
}

impl Pipelines {
    fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("adapt.wgsl"));
        let pipeline = |entry| create_pipeline(device, (&shader, entry, &[]), NUMBER, (None, 1));
        Self {
            measure: pipeline("measure"),
            adapt: pipeline("adapt"),
            nothing: create_step(device, NUMBER, (1, 1)),
        }
    }
}

impl Adapt {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("auto exposure"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipelines: OnceCell::new(), sampler, last: RefCell::default() }
    }

    /// The next picture is the first one.
    pub(crate) fn forget(&self) {
        self.last.take();
    }

    /// The exposure for `light` in a texture of one pixel, if `frame` asks for it. It
    /// goes from the one of the last picture as far as the ticks between both allow. The first picture
    /// has at once the one that it asks for.
    pub(crate) fn follow(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        light: &wgpu::TextureView,
    ) -> Option<wgpu::Texture> {
        let last = self.last.take();
        let asked = frame.look.as_ref()?.auto_exposure.as_ref()?;
        let pipelines = self.pipelines.get_or_init(|| Pipelines::new(device));
        // A game that went back in time starts again.
        let last = last.and_then(|(texture, tick)| Some((texture, frame.tick.checked_sub(tick)?)));
        let numbers = match &last {
            Some((_, ticks)) => {
                [asked.brighten_seconds, asked.darken_seconds, *ticks as f32 * frame.tick_seconds]
            }
            None => [0.0; 3],
        };
        let [brighten, darken, seconds] = numbers;
        let numbers = [asked.least, asked.most, brighten, darken, seconds, 0.0, 0.0, 0.0];
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("auto exposure"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let cells = device.take_step(NUMBER, (CELLS, CELLS));
        let source = [
            (0, wgpu::BindingResource::TextureView(light)),
            (1, wgpu::BindingResource::Sampler(&self.sampler)),
        ];
        fill(device, encoder, &pipelines.measure, &source, (&cells, 0.0));
        let before = last.map(|(texture, _)| texture.create_view(&Default::default()));
        let before = before.as_ref().unwrap_or(&pipelines.nothing);
        let source = [
            (0, wgpu::BindingResource::TextureView(&cells)),
            (2, wgpu::BindingResource::TextureView(before)),
            (3, numbers.as_entire_binding()),
        ];
        let exposure = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("auto exposure"),
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: NUMBER,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let target = exposure.create_view(&Default::default());
        fill(device, encoder, &pipelines.adapt, &source, (&target, 0.0));
        self.last.replace(Some((exposure.clone(), frame.tick)));
        Some(exposure)
    }
}
