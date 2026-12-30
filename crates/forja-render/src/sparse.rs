//! EXPERIMENT, not for `main`: the light with a quarter of the pixels, and the surfaces with all of them.
use std::cell::RefCell;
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

/// Side of the light for each one of the picture: "FORJA_SPARSE=whole" has all of it.
pub(crate) fn share() -> f32 {
    if asks("FORJA_SPARSE").as_deref() == Some("whole") { 1.0 } else { 0.5 }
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
        (target, picked): (&wgpu::TextureView, Option<(&Picked, glam::Mat4)>),
    ) {
        let view = wgpu::BindingResource::TextureView;
        let alone = if let Some(picked) = picked {
            merge(device, encoder, (light, half_depth, half), (depth, surfaces), picked)
        } else {
        let alone = create_step(device, LIGHT, half);
        let entries = [
            (0, view(light)),
            (1, view(half_depth)),
            (2, view(depth)),
            (4, view(&surfaces.shares)),
        ];
        fill(device, encoder, &self.apart, &entries, (&alone, 0.0));
        alone
        };
        if asks("FORJA_SHOW").is_some() {
            let entries = [(0, view(&alone))];
            return fill(device, encoder, &step(device, "raw", false), &entries, (target, 0.0));
        }
        let entries = [
            (0, view(&alone)),
            (2, view(depth)),
            (3, view(&surfaces.normals)),
            (4, view(&surfaces.shares)),
        ];
        fill(device, encoder, &self.join, &entries, (target, 0.0));
    }
}

/// What the next picture uses again.
struct Last {
    light: wgpu::TextureView,
    changed: wgpu::TextureView,
    matrix: glam::Mat4,
    size: (u32, u32),
    count: u32,
}

thread_local! {
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
    /// The depth of the next picture, 0 where nothing has to be drawn.
    pub(crate) static PRIMED: RefCell<Option<wgpu::TextureView>> = const { RefCell::new(None) };
    static STEPS: RefCell<Vec<(&'static str, wgpu::RenderPipeline)>> = const { RefCell::new(Vec::new()) };
}

/// Pictures until each place is drawn again, and the change of light that draws a block again.
pub(crate) fn budget() -> Option<(f32, f32)> {
    let numbers = asks("FORJA_BUDGET")?;
    let numbers: Vec<f32> = numbers.split(',').filter_map(|it| it.parse().ok()).collect();
    Some((*numbers.first()?, *numbers.get(1).unwrap_or(&0.08)))
}

pub(crate) fn forget() {
    LAST.with(|it| it.take());
}

fn step(device: &wgpu::Device, name: &'static str, depth: bool) -> wgpu::RenderPipeline {
    STEPS.with(|steps| {
        let mut steps = steps.borrow_mut();
        if let Some((_, found)) = steps.iter().find(|it| it.0 == name) {
            return found.clone();
        }
        let shader = device.create_shader_module(wgpu::include_wgsl!("budget.wgsl"));
        let made = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: depth.then(|| wgpu::DepthStencilState {
                format: crate::painter::DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                targets: &[Some(LIGHT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        steps.push((name, made.clone()));
        made
    })
}

/// Light that is used again, and the depth that hides it from what is drawn.
pub(crate) struct Picked {
    light: wgpu::TextureView,
    numbers: wgpu::Buffer,
}

pub(crate) fn pick(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    (full_depth, matrix, size): (&wgpu::TextureView, glam::Mat4, (u32, u32)),
    primed: &wgpu::TextureView,
    (period, limit): (f32, f32),
) -> Picked {
    use wgpu::util::DeviceExt;
    LAST.with(|last| {
        let last = last.borrow();
        let last = last.as_ref().filter(|it| it.size == size);
        let from = last.map_or(matrix, |it| it.matrix);
        let to_last = from.as_dmat4().mul_mat4(&matrix.as_dmat4().inverse()).as_mat4();
        let mut numbers = to_last.to_cols_array().to_vec();
        let count = last.map_or(0, |it| it.count);
        numbers.extend([count as f32, period, f32::from(u8::from(last.is_some())), limit]);
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &crate::frame::to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let nothing = create_step(device, LIGHT, (1, 1));
        let light = create_step(device, LIGHT, size);
        let pipeline = step(device, "pick", true);
        let view = wgpu::BindingResource::TextureView;
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let empty = last.is_none().then(|| create_step(device, LIGHT, size));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, view(full_depth)),
                entry(1, view(last.map_or_else(|| empty.as_ref().unwrap_or(&nothing), |it| &it.light))),
                entry(2, view(last.map_or(&nothing, |it| &it.changed))),
                entry(3, numbers.as_entire_binding()),
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pick"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &light,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: primed,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        Picked { light, numbers }
    })
}

/// Joins the light of this picture with what was used again, and remembers it.
pub(crate) fn merge(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    (light, half_depth, size): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
    (depth, surfaces): (&wgpu::TextureView, &Surfaces),
    (picked, matrix): (&Picked, glam::Mat4),
) -> wgpu::TextureView {
    let _ = &picked.numbers;
    let view = wgpu::BindingResource::TextureView;
    let merged = create_step(device, LIGHT, size);
    let entries = [
        (0, view(depth)),
        (4, view(light)),
        (5, view(half_depth)),
        (6, view(&surfaces.shares)),
        (7, view(&picked.light)),
    ];
    fill(device, encoder, &step(device, "merge", false), &entries, (&merged, 0.0));
    let blocks = (size.0.div_ceil(8), size.1.div_ceil(8));
    let changed = create_step(device, LIGHT, blocks);
    let entries = [(4, view(&merged)), (5, view(half_depth)), (7, view(&picked.light))];
    fill(device, encoder, &step(device, "compare", false), &entries, (&changed, 0.0));
    LAST.with(|last| {
        let count = last.borrow().as_ref().map_or(0, |it| it.count).wrapping_add(1);
        last.replace(Some(Last { light: merged.clone(), changed, matrix, size, count }));
    });
    if asks("FORJA_SHOW").is_some() {
        let shown = create_step(device, LIGHT, size);
        fill(device, encoder, &step(device, "show", false), &[(5, view(half_depth))], (&shown, 0.0));
        return shown;
    }
    merged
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
