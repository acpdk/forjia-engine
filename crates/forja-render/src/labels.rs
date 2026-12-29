use std::hash::{DefaultHasher, Hash};
use std::ops::Range;

use forja_schema::{Camera, LabelPlace};
use glam::camera::rh::view;
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::frame::{PlacedLabel, to_bytes};
use crate::grid::Grid;
use crate::letters::{Letters, OUTLINE, Square};
use crate::sight::{Ball, Sight, mark_of};
use crate::smoke::may_hide;
use crate::view::{LatePipeline, Stage, Views};

const NUMBERS: usize = 19;
const LAYOUT: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32x4, 5 => Float32x3
];

/// Draws the letters that entities have on them or above them.
pub(crate) struct Labels {
    picture: LatePipeline,
    around: LatePipeline,
    room: LatePipeline,
    pictures: wgpu::BindGroupLayout,
}

/// The labels of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    count: u32,
    /// How many of them, the first, are drawn before the smoke that fills rooms.
    behind: u32,
    /// The pictures of the letters. Nothing when there are none to draw.
    pictures: Option<wgpu::BindGroup>,
    /// The ball around each one that is painted on a thing, and a number that changes with it.
    painted: Vec<(Ball, u64)>,
}

/// Where the letters of a label go.
struct Sheet {
    /// The place of the text, and which of its shares is there.
    place: Vec3,
    shares: [f32; 2],
    /// Directions of the lines and from one to the next.
    right: Vec3,
    down: Vec3,
}

impl Labels {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let source = concat!(include_str!("letters.wgsl"), include_str!("label.wgsl"));
        let shader = Stage::compile(device, "labels", source);
        let pictures = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("labels"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("labels"),
            bind_group_layouts: &[Some(&views.layout), Some(&pictures)],
            immediate_size: 0,
        });
        let late = |stage| {
            let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
            LatePipeline::new(Box::new(move || create_pipeline(&device, &layout, &shader, stage)))
        };
        Self {
            picture: late(Stage::Picture),
            around: late(Stage::Around),
            room: late(Stage::Room),
            pictures,
        }
    }

    /// For a game with letters, so that the first label does not stop it for a moment.
    pub(crate) fn get_ready(&self) {
        LatePipeline::force(&self.picture);
    }

    /// From far to near, because each one is mixed with what is behind. With `keeps_pixels` no
    /// pixel is half covered.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        letters: &Letters,
        frame: &Frame,
        (camera, grid, keeps_pixels): (&Camera, Option<&Grid>, bool),
    ) -> Prepared {
        let (eye, target) = (Vec3::from(camera.position), Vec3::from(camera.target));
        let turn = view::look_at_mat4(eye, target, Vec3::Y);
        let axes = [turn.row(0).truncate(), -turn.row(1).truncate()];
        let labels = frame.labels.iter();
        let mut labels: Vec<(bool, &PlacedLabel)> =
            labels.map(|it| (!may_hide(frame, it.item.position.into()), it)).collect();
        labels.sort_by(|(a, one), (b, other)| {
            let away = |it: &PlacedLabel| frame.distance(it.item.position);
            a.cmp(b).then(away(other).total_cmp(&away(one)))
        });
        let mut numbers = Vec::new();
        let mut behind = 0;
        let mut painted = Vec::new();
        for (is_clear, placed) in labels {
            let sheet = Sheet::new(placed, axes);
            let squares = letters.lay(&placed.label.font, &placed.label.text, sheet.shares);
            let added = sheet.lay(placed, &squares, (grid, keeps_pixels));
            if placed.label.place == LabelPlace::Front {
                let bytes = to_bytes(&added);
                painted.extend(ball_around(&added).map(|ball| (ball, mark_of(bytes))));
            }
            numbers.extend(added);
            if !is_clear {
                behind = numbers.len();
            }
        }
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("labels"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let [count, behind] =
            [numbers.len(), behind].map(|it| u32::try_from(it / NUMBERS).unwrap_or(u32::MAX));
        let view = letters.view().filter(|_| count > 0);
        let pictures = view.map(|view| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("labels"),
                layout: &self.pictures,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            })
        });
        Prepared { places, count, behind, pictures, painted }
    }

    /// Draws some of them, or [`Prepared::all`]. The first group of bindings is already there.
    /// Letters cast no shadow.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        (Prepared { places, pictures, .. }, some): (&Prepared, Range<u32>),
    ) {
        let Some(pictures) = pictures.as_ref().filter(|_| !some.is_empty()) else { return };
        pass.set_pipeline(match stage {
            Stage::Room => &self.room,
            Stage::Around => &self.around,
            _ => &self.picture,
        });
        pass.set_bind_group(1, pictures, &[]);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..4, some);
    }
}

impl Prepared {
    pub(crate) fn all(&self) -> Range<u32> {
        0..self.count
    }

    /// Those that some smoke may hide, and those before all of it.
    pub(crate) fn around_smoke(&self) -> [Range<u32>; 2] {
        [0..self.behind, self.behind..self.count]
    }

    /// Adds to `hasher` what a room sees of them.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        for (_, mark) in self.painted.iter().filter(|(ball, _)| sight.sees(*ball)) {
            mark.hash(hasher);
        }
    }
}

impl Sheet {
    /// `right` and `down` are those of the camera.
    fn new(PlacedLabel { label, item, .. }: &PlacedLabel, [right, down]: [Vec3; 2]) -> Self {
        let position = Vec3::from(item.position);
        let [_, height, depth] = item.size;
        match label.place {
            LabelPlace::Front => {
                let turn = Quat::from_array(item.rotation);
                Self {
                    place: position + turn * Vec3::Z * (depth / 2.0),
                    shares: [0.5; 2],
                    right: turn * Vec3::X,
                    down: turn * Vec3::NEG_Y,
                }
            }
            LabelPlace::Above => {
                let place = position + Vec3::Y * (height / 2.0);
                Self { place, shares: [0.5, 1.0], right, down }
            }
        }
    }

    /// The shader's `Letter` of each one, first of what goes around them.
    fn lay(
        &self,
        PlacedLabel { label, .. }: &PlacedLabel,
        squares: &[Square],
        (grid, keeps_pixels): (Option<&Grid>, bool),
    ) -> Vec<f32> {
        let is_lit = f32::from(u8::from(label.place == LabelPlace::Front));
        let is_hard = f32::from(u8::from(keeps_pixels));
        let fields = |square: &Square, color: [f32; 3], grown: f32| {
            let ([right, below], [aside, under]) = (square.start, square.corner);
            let at = |x: f32, y: f32| self.place + (self.right * x + self.down * y) * label.size;
            let start = grid.map_or(Vec3::ZERO, |grid| grid.offset_of_point(at(right, below)));
            let sides =
                [self.right, self.down].map(|it| (it * square.side * label.size).to_array());
            let [across, down] = sides;
            let corner = at(right + aside, below + under).to_array();
            let place = [square.place, square.side, grown, is_lit];
            let numbers = corner.into_iter().chain(across).chain(down).chain(color).chain(place);
            numbers.chain([start.x, start.y, is_hard])
        };
        let outline = label.outline.iter();
        let around =
            outline.flat_map(|color| squares.iter().flat_map(|it| fields(it, *color, OUTLINE)));
        around.chain(squares.iter().flat_map(|it| fields(it, label.color, 0.0))).collect()
    }
}

/// The ball around the squares of a label, or nothing without them.
fn ball_around(numbers: &[f32]) -> Option<Ball> {
    let (letters, _) = numbers.as_chunks::<NUMBERS>();
    let corners: Vec<Vec3> = letters
        .iter()
        .flat_map(|&[x, y, z, right_x, right_y, right_z, down_x, down_y, down_z, ..]| {
            let corner = Vec3::new(x, y, z);
            let across = Vec3::new(right_x, right_y, right_z);
            let below = corner + Vec3::new(down_x, down_y, down_z);
            [corner, corner + across, below, below + across]
        })
        .collect();
    let first = *corners.first()?;
    let (low, high) = corners.iter().fold((first, first), |(a, b), it| (a.min(*it), b.max(*it)));
    Some(Ball { middle: (low + high) / 2.0, radius: low.distance(high) / 2.0 })
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    // Towards the camera, so that the side where they are painted does not hide them.
    let bias = wgpu::DepthBiasState { constant: -8, slope_scale: -2.0, clamp: 0.0 };
    let depth = stage.depth(false).map(|it| wgpu::DepthStencilState { bias, ..it });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("labels"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: stage.options(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<[f32; NUMBERS]>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &LAYOUT,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: depth,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &stage.targets(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
        }),
        multiview_mask: None,
        cache: None,
    })
}
