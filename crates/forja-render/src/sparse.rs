//! EXPERIMENT, not for `main`: the light with a quarter of the pixels, and the surfaces with all of them.
use std::sync::OnceLock;

use crate::finish::{create_pipeline, create_step, fill};
use crate::mirrors::Surfaces;
use crate::painter::LIGHT;

/// A number of the environment that turns on an experiment.
pub(crate) fn asks(name: &'static str) -> Option<String> {
    std::env::var(name).ok().filter(|it| !it.is_empty() && it != "0")
}

pub(crate) fn is_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asks("FORJA_SPARSE").is_some())
}

pub(crate) struct Sparse {
    apart: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
}

impl Sparse {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("sparse.wgsl"));
        let pipeline = |name| create_pipeline(device, (&shader, name, &[]), LIGHT, None);
        Self { apart: pipeline("apart"), join: pipeline("join") }
    }

    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (light, half_depth, half): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
        (depth, surfaces): (&wgpu::TextureView, &Surfaces),
        target: &wgpu::TextureView,
    ) {
        let alone = create_step(device, LIGHT, half);
        let view = wgpu::BindingResource::TextureView;
        let entries = [
            (0, view(light)),
            (1, view(half_depth)),
            (2, view(depth)),
            (4, view(&surfaces.shares)),
        ];
        fill(device, encoder, &self.apart, &entries, (&alone, 0.0));
        let entries = [
            (0, view(&alone)),
            (2, view(depth)),
            (3, view(&surfaces.normals)),
            (4, view(&surfaces.shares)),
        ];
        fill(device, encoder, &self.join, &entries, (target, 0.0));
    }
}

/// Degrees that the camera turned, metres that it moved, and whether the picture is moved to it.
pub(crate) fn warp() -> Option<([f32; 4], bool)> {
    let numbers = asks("FORJA_WARP")?;
    let numbers: Vec<f32> = numbers.split(',').filter_map(|it| it.parse().ok()).collect();
    let [turn, x, y, z, on] = numbers[..] else { return None };
    Some(([turn, x, y, z], on > 0.0))
}

pub(crate) fn draw_warp(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    (light, depth, size): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
    (old, new): (glam::Mat4, glam::Mat4),
) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    static PIPELINE: OnceLock<wgpu::RenderPipeline> = OnceLock::new();
    let pipeline = PIPELINE.get_or_init(|| {
        let shader = device.create_shader_module(wgpu::include_wgsl!("warp.wgsl"));
        create_pipeline(device, (&shader, "fragment", &[]), LIGHT, None)
    });
    let numbers = [old.as_dmat4().inverse().as_mat4(), new].map(|it| it.to_cols_array());
    let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &crate::frame::to_bytes(numbers.as_flattened()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let target = create_step(device, LIGHT, size);
    let entries = [
        (0, wgpu::BindingResource::TextureView(light)),
        (1, wgpu::BindingResource::TextureView(depth)),
        (2, numbers.as_entire_binding()),
        (3, wgpu::BindingResource::Sampler(&sampler)),
    ];
    fill(device, encoder, pipeline, &entries, (&target, 0.0));
    target
}
