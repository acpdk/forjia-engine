use std::collections::BTreeMap;
use std::ops::Range;

use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::coats::seconds_of;
use crate::frame::to_bytes;
use crate::{Frame, Item};

/// The rows that take a point to where it was.
const NUMBERS: usize = 12;

/// Where things were in the last picture.
pub(crate) struct Past {
    items: BTreeMap<u64, Item>,
    /// The bones of each model as the shader reads them.
    poses: BTreeMap<u64, Vec<u8>>,
    /// The points of each cloth and hair.
    points: BTreeMap<u64, Vec<Vec3>>,
    /// From the scene to that picture, without its shift.
    pub(crate) matrix: Mat4,
    /// Since the game began.
    pub(crate) seconds: f32,
}

impl Past {
    pub(crate) fn new(
        frame: &Frame,
        poses: Vec<(u64, Vec<u8>)>,
        points: impl IntoIterator<Item = (u64, Vec<Vec3>)>,
        matrix: Mat4,
    ) -> Self {
        let models = frame.models.iter().map(|it| it.item);
        let sprites = frame.sprites.iter().map(|it| it.item);
        let maps = frame.maps.iter().map(|it| it.item);
        let coats = frame.coats.iter().map(|it| it.item);
        let all = frame.items.iter().copied().chain(coats).chain(models).chain(sprites).chain(maps);
        let named = all.filter(|it| it.id != 0).map(|it| (it.id, it));
        let points = points.into_iter().filter(|(id, _)| *id != 0).collect();
        Self {
            items: named.collect(),
            poses: poses.into_iter().collect(),
            points,
            matrix,
            seconds: seconds_of(frame),
        }
    }

    /// Where the points of the cloth or hair `id` were, if it has as many now.
    pub(crate) fn points(&self, id: u64, now: &[Vec3]) -> Option<&[Vec3]> {
        self.points.get(&id).map(Vec::as_slice).filter(|points| points.len() == now.len())
    }

    /// The bones that the model `id` had, if it has as many now.
    pub(crate) fn pose(&self, id: u64, now: &[u8]) -> Option<&[u8]> {
        self.poses.get(&id).map(Vec::as_slice).filter(|pose| pose.len() == now.len())
    }
}

/// How each place of a buffer moved since the last picture.
#[derive(Default)]
pub(crate) struct Steps {
    rows: Vec<f32>,
    moved: Vec<bool>,
}

/// The same in the graphics card, when something moved.
pub(crate) struct Moves {
    pub(crate) buffer: wgpu::Buffer,
    moved: Vec<bool>,
}

impl Steps {
    /// Adds the next place, where `item` is. With `bends` it moved, even if its item did not.
    pub(crate) fn push(&mut self, past: Option<&Past>, item: &Item, bends: bool) {
        let before = past.and_then(|past| past.items.get(&item.id));
        let step = before.filter(|before| !is_same(before, item)).map(|it| step(it, item));
        self.moved.push(bends || step.is_some());
        let step = step.unwrap_or(Mat4::IDENTITY);
        self.rows.extend([0, 1, 2].iter().flat_map(|row| step.row(*row).to_array()));
    }

    /// Adds places that do not move.
    pub(crate) fn push_still(&mut self, count: usize) {
        self.moved.resize(self.moved.len().saturating_add(count), false);
        let row = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        self.rows.extend(std::iter::repeat_n(row, count).flatten());
    }

    pub(crate) fn finish(self, device: &wgpu::Device) -> Option<Moves> {
        self.moved.contains(&true).then(|| Moves {
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("moves"),
                contents: &to_bytes(&self.rows),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
            }),
            moved: self.moved,
        })
    }
}

impl Moves {
    /// The places among `places` that moved.
    pub(crate) fn among(&self, places: Vec<Range<u32>>) -> Vec<Range<u32>> {
        let has_moved = |place: &u32| self.moved.get(*place as usize) == Some(&true);
        let moved = places.into_iter().flatten().filter(has_moved);
        moved.map(|place| place..place.saturating_add(1)).collect()
    }

    /// How the shader reads the buffer.
    pub(crate) const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            11 => Float32x4, 12 => Float32x4, 13 => Float32x4
        ],
    };
}

fn is_same(a: &Item, b: &Item) -> bool {
    (a.position, a.rotation, a.size) == (b.position, b.rotation, b.size)
}

/// Takes a point of `now` to where it was with `before`.
fn step(before: &Item, now: &Item) -> Mat4 {
    let turn = |item: &Item| Quat::from_array(item.rotation);
    let share = |before: f32, now: f32| if now > 0.0 { before / now } else { 1.0 };
    let [width, height, depth] = now.size;
    let [old_width, old_height, old_depth] = before.size;
    let grown =
        Vec3::new(share(old_width, width), share(old_height, height), share(old_depth, depth));
    let place = Mat4::from_scale_rotation_translation(grown, turn(before), before.position.into());
    let back = Mat4::from_quat(turn(now).conjugate());
    place.mul_mat4(&back).mul_mat4(&Mat4::from_translation(-Vec3::from(now.position)))
}
