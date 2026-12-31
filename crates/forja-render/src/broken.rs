use std::cell::RefCell;
use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Vertex};
use forja_pieces::{Cell, Cut};
use glam::{Mat4, Quat, Vec3};

use crate::frame::PlacedPiece;
use crate::sight::{Ball, mark_of};
use crate::{Frame, Item};

/// Something that broke, as one model that has a bone for each piece. It is drawn in one go however
/// many pieces it has.
pub(crate) struct Broken<T> {
    /// Changes with the cut and with nothing else, and is not the same for two of a picture.
    pub(crate) id: u64,
    pub(crate) color: [f32; 3],
    /// Where each piece is, by its number. What is not there takes no space.
    pub(crate) pose: Vec<Mat4>,
    /// Around all of them.
    pub(crate) ball: Ball,
    pub(crate) shard: Shard<T>,
}

/// The triangles of what the last picture showed broken, by [`Broken::id`].
pub(crate) struct Shards<T>(RefCell<BTreeMap<u64, Shard<T>>>);

/// The triangles of something that broke.
pub(crate) struct Shard<T> {
    /// The centre of each piece, measured from the one of the whole.
    middles: Vec<Vec3>,
    /// What draws them.
    pub(crate) loaded: T,
}

/// The pieces of one thing in a picture.
struct Group<'a> {
    cut: Cut,
    color: [f32; 3],
    pieces: BTreeMap<u32, &'a PlacedPiece>,
}

impl<T> Default for Shards<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T> Shards<T> {
    /// What broke in `frame`. `load` takes the triangles of what was not in the last picture to the
    /// graphics card. Give them back with [`keep`](Self::keep).
    pub(crate) fn take(&self, frame: &Frame, load: impl Fn(&Mesh) -> T) -> Vec<Broken<T>> {
        let mut shards = self.0.take();
        let broken = groups(&frame.pieces).into_iter().map(|(key, group)| {
            let id = mark_of(key);
            let shard = shards.remove(&id).unwrap_or_else(|| {
                let (mesh, middles) = mesh_of(&group.cut);
                Shard { middles, loaded: load(&mesh) }
            });
            let pose = group.pose(&shard.middles);
            Broken { id, color: group.color, pose, ball: group.ball(), shard }
        });
        broken.collect()
    }

    /// Keeps the triangles for the next picture.
    pub(crate) fn keep(&self, broken: Vec<Broken<T>>) {
        self.0.replace(broken.into_iter().map(|it| (it.id, it.shard)).collect());
    }
}

/// The pieces of each cut and colour, with a number for each cut and one that tells apart those of
/// the same cut.
fn groups(pieces: &[PlacedPiece]) -> BTreeMap<(u64, u32), Group<'_>> {
    let mut groups: BTreeMap<(u64, u32), Group<'_>> = BTreeMap::new();
    for placed in pieces {
        let (key, number) = (key_of(&placed.piece.cut), placed.piece.number);
        for copy in 0.. {
            let group = groups.entry((key, copy)).or_insert_with(|| Group {
                cut: placed.piece.cut,
                color: placed.item.color,
                pieces: BTreeMap::new(),
            });
            if group.color == placed.item.color && !group.pieces.contains_key(&number) {
                group.pieces.insert(number, placed);
                break;
            }
        }
    }
    groups
}

impl Group<'_> {
    fn pose(&self, middles: &[Vec3]) -> Vec<Mat4> {
        let place = |(number, middle): (u32, &Vec3)| {
            self.pieces.get(&number).map_or(Mat4::ZERO, |it| place_of(it, *middle))
        };
        (0..).zip(middles).map(place).collect()
    }

    fn ball(&self) -> Ball {
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for item in self.pieces.values().map(|it| &it.item) {
            // A piece may reach a corner of its box from anywhere in it.
            let (middle, reach) = (Vec3::from(item.position), Vec3::from(item.size).length());
            (low, high) = (low.min(middle - reach), high.max(middle + reach));
        }
        Ball { middle: low.midpoint(high), radius: low.distance(high) / 2.0 }
    }
}

/// What takes a piece from where it was, with its middle there, to where it is.
fn place_of(PlacedPiece { piece, item }: &PlacedPiece, middle: Vec3) -> Mat4 {
    let (scale, turn) = (piece.scale(item.size[2]), Quat::from_array(item.rotation));
    let place = Mat4::from_scale_rotation_translation(scale, turn, item.position.into());
    place.mul_mat4(&Mat4::from_translation(-middle))
}

/// The triangles of a piece where it is: the place of each corner and where its surface looks.
pub fn triangles_of_piece(placed: &PlacedPiece) -> Vec<[(Vec3, Vec3); 3]> {
    let cut = placed.piece.cut;
    let cells = cut.shared_cells();
    let number = usize::try_from(placed.piece.number).unwrap_or(usize::MAX);
    let Some(cell) = cells.get(number).and_then(Option::as_ref) else { return Vec::new() };
    let place = place_of(placed, cell.middle().unwrap_or_default());
    let of_face = |face: &forja_pieces::Face| {
        let corner = |it: Vec3| {
            let normal = place.transform_vector3(cut.normal_at(it, face));
            (place.transform_point3(it), normal.normalize_or_zero())
        };
        face.triangles().map(|it| it.map(corner)).collect::<Vec<_>>()
    };
    cell.faces.iter().flat_map(of_face).collect()
}

fn key_of(cut: &Cut) -> u64 {
    let bits = |it: Vec3| it.to_array().map(f32::to_bits);
    let Cut { shape, size, is_flat, pieces, seed, hit } = cut;
    mark_of((*shape as u8, bits(*size), is_flat, pieces, seed, hit.map(bits)))
}

/// Every piece where it was before breaking, each with its own bone, and the middle of each one.
fn mesh_of(cut: &Cut) -> (Mesh, Vec<Vec3>) {
    let mut mesh = Mesh { material: Material::default(), ..Mesh::default() };
    let mut middles = Vec::new();
    for (bone, cell) in (0..).zip(cut.shared_cells().iter()) {
        middles.push(cell.as_ref().and_then(Cell::middle).unwrap_or_default());
        for face in cell.iter().flat_map(|cell| &cell.faces) {
            for position in face.triangles().flatten() {
                mesh.indices.push(u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX));
                mesh.vertices.push(Vertex {
                    position,
                    normal: cut.normal_at(position, face),
                    uv: [0.0; 2],
                    color: [u16::MAX; 4],
                    bones: [bone, 0, 0, 0],
                    weights: [u16::MAX, 0, 0, 0],
                });
            }
        }
    }
    (mesh, middles)
}

impl Frame {
    /// The box around each piece.
    pub(crate) fn boxes_of_pieces(&self) -> impl Iterator<Item = Item> {
        self.pieces.iter().map(|it| it.item)
    }
}
