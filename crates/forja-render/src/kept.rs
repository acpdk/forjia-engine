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
#[derive(Clone, Copy)]
pub(crate) struct Map {
    /// Its left and top pixel in the texture.
    pub(crate) corner: (u32, u32),
    /// Pixels of a side.
    pub(crate) side: u32,
    /// From the scene to the map.
    pub(crate) matrix: Mat4,
}

impl KeptMaps {
    /// Which of `maps` are not in the texture yet, which the caller must draw, and whether they are
    /// all. Then nothing else stays in the texture. `mark` gives a number that changes with what a
    /// map shows. `side` is that of every map, or 0 when each has its own; when it changes, nothing
    /// stays. Without `is_whole` there are more maps, so they are never all.
    pub(crate) fn changed(
        &self,
        side: u32,
        maps: &[Map],
        is_whole: bool,
        mark: impl Fn(&Map) -> u64,
    ) -> (Vec<bool>, bool) {
        if self.side.replace(side) != side {
            self.forget();
        }
        let mut marks = self.marks.borrow_mut();
        let now: Vec<_> = maps.iter().map(|map| (map.corner, mark(map))).collect();
        let is_new = |(corner, mark): &(_, u64)| marks.get(corner) != Some(mark);
        let are_new: Vec<bool> = now.iter().map(is_new).collect();
        let are_all = is_whole && are_new.iter().all(|is_new| *is_new);
        if are_all && !now.is_empty() {
            marks.clear();
        }
        marks.extend(now);
        (are_new, are_all)
    }

    /// What the map in a corner shows, if it is known.
    pub(crate) fn mark_at(&self, corner: (u32, u32)) -> Option<u64> {
        self.marks.borrow().get(&corner).copied()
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
