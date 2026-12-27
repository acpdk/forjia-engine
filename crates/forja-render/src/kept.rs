use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use glam::Mat4;

use crate::painter::DEPTH;

/// The shadow maps of one texture, which stay from one picture to the next while what they see is
/// the same.
#[derive(Default)]
pub(crate) struct KeptMaps {
    /// Pixels of a side of each map now.
    side: Cell<u32>,
    /// What each map shows, by its corner.
    marks: RefCell<BTreeMap<(u32, u32), u64>>,
}

/// A map to draw.
pub(crate) struct Map<'a> {
    /// Its left and top pixel in the texture.
    pub(crate) corner: (u32, u32),
    /// From the scene to the map.
    pub(crate) matrix: Mat4,
    pub(crate) view: &'a wgpu::BindGroup,
}

impl KeptMaps {
    /// Those that are not in the texture yet, which the caller must draw, and whether they are all.
    /// Then nothing else stays in the texture. `mark` gives a number that changes with what a map
    /// shows.
    pub(crate) fn changed<'a>(
        &self,
        side: u32,
        maps: Vec<Map<'a>>,
        mark: impl Fn(&Map<'_>) -> u64,
    ) -> (Vec<Map<'a>>, bool) {
        if self.side.replace(side) != side {
            self.forget();
        }
        let mut marks = self.marks.borrow_mut();
        let now: Vec<_> = maps.iter().map(|map| (map.corner, mark(map))).collect();
        let is_new = |(corner, mark): &(_, u64)| marks.get(corner) != Some(mark);
        let are_new: Vec<bool> = now.iter().map(is_new).collect();
        let are_all = are_new.iter().all(|is_new| *is_new);
        if are_all && !now.is_empty() {
            marks.clear();
        }
        marks.extend(now);
        let changed = maps.into_iter().zip(are_new).filter(|(_, is_new)| *is_new);
        (changed.map(|(map, _)| map).collect(), are_all)
    }

    pub(crate) fn forget(&self) {
        self.marks.borrow_mut().clear();
    }
}

/// Empties the part of a texture of depth that is the viewport.
pub(crate) struct Emptier(wgpu::RenderPipeline);

impl Emptier {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("depth.wgsl"));
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("empty a map"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        }))
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.0);
        pass.draw(0..3, 0..1);
    }
}
