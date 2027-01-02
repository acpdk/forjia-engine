use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use glam::Mat4;

use crate::painter::DEPTH;
use crate::sight::Ball;
use crate::still::Part;
use crate::touched::Touched;

/// The shadow maps of one texture, which stay from one picture to the next while what they see is
/// the same.
#[derive(Default)]
pub(crate) struct KeptMaps {
    /// Pixels of a side of each map now.
    side: Cell<u32>,
    /// By the corner of each map.
    maps: RefCell<BTreeMap<(u32, u32), Kept>>,
}

struct Kept {
    map: Map,
    /// Changes with what it shows.
    mark: u64,
    /// Where that is not what it was when the map was drawn.
    touched: Touched,
}

/// What to draw again of a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    None,
    /// All that it shows is the same but in some parts.
    Parts(Vec<Part>),
    Whole,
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
    /// Whole pixels that what it sees has moved to the right and down, for one that follows the
    /// camera. Nothing when it is not worth to keep what is still in it.
    pub(crate) origin: Option<(i32, i32)>,
}

impl KeptMaps {
    /// What `maps` show that is not in the texture yet, which the caller must draw, and whether it is
    /// all. Then nothing else stays in the texture. `mark` gives a number that changes with what a
    /// map shows. `side` is that of every map, or 0 when each has its own; when it changes, nothing
    /// stays. Without `is_whole` there are more maps, so they are never all.
    pub(crate) fn changed(
        &self,
        side: u32,
        maps: &[Map],
        is_whole: bool,
        mark: impl Fn(&Map) -> u64,
    ) -> (Vec<Change>, bool) {
        if self.side.replace(side) != side {
            self.forget();
        }
        let mut kept = self.maps.borrow_mut();
        let now: Vec<_> = maps.iter().map(|map| (map, mark(map))).collect();
        let change = |(map, mark): &(&Map, u64)| match kept.get(&map.corner) {
            Some(before) if before.mark == *mark => Change::None,
            Some(Kept { map: before, touched: Touched::Parts(parts), .. })
                if before.matrix == map.matrix && before.side == map.side && !parts.is_empty() =>
            {
                Change::Parts(parts.clone())
            }
            _ => Change::Whole,
        };
        let changes: Vec<Change> = now.iter().map(change).collect();
        let are_all = is_whole && changes.iter().all(|it| *it == Change::Whole);
        if are_all && !now.is_empty() {
            kept.clear();
        }
        let now = now
            .into_iter()
            .map(|(map, mark)| (map.corner, Kept { map: *map, mark, touched: Touched::NOTHING }));
        kept.extend(now);
        (changes, are_all)
    }

    /// To call once for each picture, before the maps are drawn, with the places where something changed.
    pub(crate) fn touch(&self, changed: &[Ball]) {
        for Kept { map, touched, .. } in self.maps.borrow_mut().values_mut() {
            touched.add(map, changed);
        }
    }

    /// What the map in a corner shows, if it is known.
    pub(crate) fn mark_at(&self, corner: (u32, u32)) -> Option<u64> {
        self.maps.borrow().get(&corner).map(|it| it.mark)
    }

    pub(crate) fn forget(&self) {
        self.maps.borrow_mut().clear();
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

/// Fills the viewport with a map of another texture of depth.
pub(crate) struct Copier(wgpu::RenderPipeline);

impl Copier {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("still.wgsl"));
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("copy a map"),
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
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// What reads `source`.
    pub(crate) fn bind(
        &self,
        device: &wgpu::Device,
        source: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("copy a map"),
            layout: &self.0.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(source),
            }],
        })
    }

    /// `start` is the pixel of `source` with the corner of the map, which goes on from the other side.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        source: &wgpu::BindGroup,
        (left, top): (u32, u32),
    ) {
        let start = left | top << 16;
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, source, &[]);
        pass.draw(0..3, start..start.saturating_add(1));
    }
}
