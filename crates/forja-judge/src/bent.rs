use forja_render::{Frame, Item, bends, eye_of};
use forja_schema::{MaterialCorners, Shape};
use glam::{Vec2, Vec3, Vec4, Vec4Swizzles};

use crate::geometry::{Corner, has_area, round};
use crate::skins::{Bend, Skins, Stand, Worn};

/// A thing whose material moves its corners.
pub(crate) struct Bent<'a> {
    bend: Bend<'a>,
    item: Item,
    stand: Stand,
    /// As in `view.wgsl`: the place of the camera and 1, or the direction to it and 0.
    eye: Vec4,
    seconds: f32,
    /// Metres to the places that say where a bent surface looks.
    step: f32,
}

/// A corner before it moves, in the axes of the thing.
#[derive(Clone, Copy)]
pub(crate) struct Rest {
    pub(crate) own: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) uv: Vec2,
    /// How each part of `uv` changes in a metre along each axis.
    pub(crate) slopes: [Vec3; 2],
    /// Metres to the next corner.
    pub(crate) apart: f32,
}

/// Where a material is asked to move a corner.
pub(crate) struct Place {
    pub(crate) world: Vec3,
    pub(crate) own: Vec3,
    pub(crate) size: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) uv: Vec2,
    pub(crate) to_eye: Vec3,
    pub(crate) seconds: f32,
    pub(crate) apart: f32,
    /// Metres per second, in the axes of the thing.
    pub(crate) wind: Vec3,
}

impl<'a> Bent<'a> {
    /// Nothing if the material keeps the corners in their place.
    pub(crate) fn new(
        (item, worn): (&Item, Option<&'a Worn>),
        frame: &Frame,
        skins: &'a Skins<'_>,
    ) -> Option<Self> {
        let bend = skins.bend(worn?)?;
        Some(Self {
            step: bends::cells_of(Some(bend.corners()), item)[3],
            bend,
            item: *item,
            stand: Stand::of(item),
            eye: eye_of(&frame.camera).into(),
            seconds: (frame.tick as f64 * f64::from(frame.tick_seconds)) as f32,
        })
    }

    /// The place of a corner after it moves and where its surface looks, as `bend` of `at.wgsl`.
    fn moved(&self, rest: &Rest) -> (Vec3, Vec3) {
        let Stand { turn, middle, size } = self.stand;
        let world = middle + turn * rest.own;
        let to_eye = (self.eye.xyz() - world * self.eye.w).normalize();
        let moved = |step: Vec3| {
            self.bend.moved(&Place {
                world: world + turn * step,
                own: rest.own + step,
                size,
                normal: turn * rest.normal,
                uv: rest.uv + Vec2::from(rest.slopes.map(|it| it.dot(step))),
                to_eye,
                seconds: self.seconds,
                apart: rest.apart,
                wind: turn.inverse() * self.bend.wind(),
            })
        };
        let side = if rest.normal.x.abs() > 0.7 { Vec3::Y } else { Vec3::X };
        let right = side.cross(rest.normal).normalize();
        let up = rest.normal.cross(right);
        let place = moved(Vec3::ZERO);
        let [beside, above] = [right, up].map(|it| moved(it * self.step) - place);
        let looks = beside.cross(above).try_normalize().unwrap_or(rest.normal);
        (middle + turn * place, turn * looks)
    }

    /// A corner of a model, which nothing says how its `uv` changes along.
    pub(crate) fn corner(&self, corner: Corner) -> Corner {
        let back = self.stand.turn.inverse();
        let rest = Rest {
            own: back * (corner.place - self.stand.middle),
            normal: (back * corner.normal).normalize_or(Vec3::Y),
            uv: corner.uv,
            slopes: [Vec3::ZERO; 2],
            apart: 0.0,
        };
        let (place, normal) = self.moved(&rest);
        Corner { place, normal, ..corner }
    }

    /// The triangles of a shape, with as many corners as its material asks for.
    pub(crate) fn shape(&self) -> Vec<[Corner; 3]> {
        let color = Vec3::from(self.item.color).extend(1.0);
        let corner = |rest: &Rest| {
            let (place, normal) = self.moved(rest);
            Corner { place, normal, uv: rest.uv, color }
        };
        let corners = self.bend.corners();
        let parts = match self.item.shape {
            Shape::Box => sides_of(&self.item, corners, self.eye),
            _ => vec![round_of(&self.item, corners)],
        };
        let triangles = parts.iter().flat_map(|(columns, rests)| {
            let row = columns + 1;
            let moved: Vec<Corner> = rests.iter().map(corner).collect();
            let squares = (0..rests.len() - row).filter(move |at| at % row != *columns);
            squares.flat_map(move |at| {
                let [a, b, c, d] = [at, at + 1, at + row + 1, at + row].map(|it| moved[it]);
                [[a, b, c], [a, c, d]]
            })
        });
        triangles.filter(has_area).collect()
    }
}

/// How many squares there are in each row, and the corners of all the rows.
type Part = (usize, Vec<Rest>);

/// The six sides of a box, as `fine_point` of `coat.wgsl`.
fn sides_of(item: &Item, corners: &MaterialCorners, eye: Vec4) -> Vec<Part> {
    let cells = bends::cells_of(Some(corners), item);
    let near = bends::near_of(Some(corners), item, eye.to_array());
    let size = Vec3::from(item.size);
    // Where a corner that is evenly apart goes along an axis, and how far the next one is.
    let along = |axis: usize, even: f32| {
        let (gap, spread) = (size[axis] / cells[axis], near[4 + axis]);
        if near[4..7] == [0.0; 3] {
            return (even, gap);
        }
        // Along a side without size there is nothing to bring closer.
        let most = spread.sinh();
        let room = 1.0 + near[axis].abs();
        let place = (near[axis] + (spread * even).sinh() / most * room).clamp(-1.0, 1.0);
        let place = if even.abs() >= 1.0 { even } else { place };
        (place, gap * spread * (spread * even).cosh() / most * room)
    };
    let faces = [(0, 1), (2, 0), (1, 2)].into_iter().flat_map(|it| [(it, 1.0), (it, -1.0)]);
    let face = |((first, second), side): ((usize, usize), f32)| {
        let axis = |of: usize| Vec3::AXES[of];
        let normal = axis(first).cross(axis(second)) * side;
        let [columns, rows] = [first, second].map(|it| cells[it] as usize);
        let even = |at: usize, count: usize| (2.0 * at as f32 - count as f32) / count as f32;
        let corner = |(row, column): (usize, usize)| {
            let (x, far_x) = along(first, even(column, columns) * side);
            let (y, far_y) = along(second, even(row, rows));
            let uv = Vec2::new(x * side, -y) / 2.0 + 0.5;
            let place = axis(first) * x + axis(second) * y + normal;
            let whole = size.max(Vec3::splat(0.001));
            let slopes = [axis(first) * side / whole, -axis(second) / whole];
            Rest { own: place * size / 2.0, normal, uv, slopes, apart: far_x.max(far_y) }
        };
        let places = (0..=rows).flat_map(|row| (0..=columns).map(move |it| (row, it)));
        (columns, places.map(corner).collect())
    };
    faces.map(face).collect()
}

fn round_of(item: &Item, corners: &MaterialCorners) -> Part {
    let (bands, slices) = bends::rounds(corners.cells);
    let apart = bends::near_of(Some(corners), item, [0.0; 4])[3];
    let corner = |(row, slice): (u32, u32)| {
        let (own, normal, uv) = round(item, (row, slice), (bands, slices));
        let radius = Vec2::new(own.x, own.z).length().max(0.001);
        let east = Vec3::new(own.z, 0.0, -own.x) / radius;
        let north = normal.cross(east);
        let half_turn = std::f32::consts::PI;
        let slopes = [
            east / (2.0 * half_turn * radius),
            -north * 2.0 / (half_turn * item.size[1].max(0.001)),
        ];
        Rest { own, normal, uv, slopes, apart }
    };
    let places = (0..=bands).flat_map(|row| (0..=slices).map(move |slice| (row, slice)));
    (slices as usize, places.map(corner).collect())
}
