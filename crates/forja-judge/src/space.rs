use std::collections::BTreeMap;

use forja_assets::Model;
use forja_render::Frame;
use glam::Vec3;

use crate::geometry::Geometry;
use crate::tree::{Tree, Triangle};

/// The triangles of each thing of a frame, in their place, by the id of its item.
pub fn triangles_of(
    frame: &Frame,
    models: &BTreeMap<String, Model>,
) -> BTreeMap<u64, Vec<[Vec3; 3]>> {
    let geometry = Geometry::new(frame, models);
    let mut found: BTreeMap<u64, Vec<[Vec3; 3]>> = BTreeMap::new();
    for (corners, owner) in geometry.corners.iter().zip(&geometry.owners) {
        let id = geometry.things[*owner as usize].id;
        found.entry(id).or_default().push(corners.map(|it| it.place));
    }
    found
}

/// Triangles of several things, to ask what is in a direction.
pub struct Space {
    tree: Tree,
    owners: Vec<u32>,
    normals: Vec<Vec3>,
}

/// What a ray meets.
#[derive(Clone, Copy, Debug)]
pub struct Meeting {
    /// The place of the thing in the list given to [`Space::new`].
    pub thing: usize,
    /// Metres.
    pub distance: f32,
    /// Whether the ray comes out of the thing there, so it began inside.
    pub leaves: bool,
}

impl Space {
    /// `things` are the triangles of each one.
    pub fn new<'a>(things: impl IntoIterator<Item = &'a [[Vec3; 3]]>) -> Self {
        let (mut triangles, mut owners, mut normals) = (Vec::new(), Vec::new(), Vec::new());
        for (index, thing) in things.into_iter().enumerate() {
            for [a, b, c] in thing {
                triangles.push(Triangle { corner: *a, sides: [*b - *a, *c - *a] });
                owners.push(index as u32);
                normals.push((*b - *a).cross(*c - *a));
            }
        }
        Self { tree: Tree::new(&triangles), owners, normals }
    }

    /// The first thing that `accepts` takes on the way, nearer than `far`.
    pub fn first(
        &self,
        start: Vec3,
        toward: Vec3,
        far: f32,
        accepts: impl Fn(usize) -> bool,
    ) -> Option<Meeting> {
        let owner = |triangle: u32| self.owners[triangle as usize] as usize;
        let touch =
            self.tree.touch::<false>(start, toward, far, |it| accepts(owner(it.triangle)))?;
        Some(Meeting {
            thing: owner(touch.triangle),
            distance: touch.distance,
            leaves: self.normals[touch.triangle as usize].dot(toward) > 0.0,
        })
    }
}
