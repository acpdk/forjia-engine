use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, LazyLock, OnceLock};

use forja_pieces::{Cell, parts_of};
use glam::Vec3;
use rapier3d::parry::shape::{TriMesh, TriMeshFlags};

/// Corners and triangles, counter-clockwise seen from outside.
pub type Surface = (Vec<Vec3>, Vec<[u32; 3]>);
/// How far places are from the surface, less than 0 inside.
type Depths = Box<dyn Fn(&[Vec3]) -> Vec<f32> + Send + Sync>;

/// What a model collides with instead of a box, a ball or a capsule. What stays or goes its own way
/// collides with its surface, and what falls with solids that fill it.
pub struct Form {
    low: Vec3,
    high: Vec3,
    /// Nothing when its triangles do not make a surface.
    mesh: Option<TriMesh>,
    surface: Surface,
    depths: Depths,
    parts: OnceLock<Vec<Cell>>,
}

impl Form {
    /// The `surface` closes a space, which is where `depths` is less than 0. The lowest and the highest
    /// corner are those of the model that is drawn, to be in the same place.
    pub fn new(
        [low, high]: [Vec3; 2],
        surface: Surface,
        depths: impl Fn(&[Vec3]) -> Vec<f32> + Send + Sync + 'static,
    ) -> Self {
        let (corners, triangles) = &surface;
        let corners = corners.iter().map(|it| (it - low.midpoint(high)).to_array().into());
        let mesh = TriMesh::with_flags(
            corners.collect(),
            triangles.clone(),
            // Nothing trips where two triangles meet, nor is held by one from behind.
            TriMeshFlags::FIX_INTERNAL_EDGES,
        );
        let (depths, parts) = (Box::new(depths), OnceLock::new());
        Self { low, high, mesh: mesh.ok(), surface, depths, parts }
    }

    /// The solids that fill it, measured from its middle. The first time takes a while.
    pub fn parts(&self) -> &[Cell] {
        self.parts.get_or_init(|| {
            let (corners, triangles) = &self.surface;
            let mut parts = parts_of(corners, triangles, &self.depths);
            let middle = self.low.midpoint(self.high);
            for corner in
                parts.iter_mut().flat_map(|it| &mut it.faces).flat_map(|it| &mut it.corners)
            {
                *corner -= middle;
            }
            parts
        })
    }

    pub(crate) fn mesh(&self) -> Option<&TriMesh> {
        self.mesh.as_ref()
    }

    /// How much larger it is in an entity of `size`: as large as fits, as it is drawn.
    pub(crate) fn scale_in(&self, size: Vec3) -> f32 {
        (size / (self.high - self.low)).min_element()
    }
}

impl fmt::Debug for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Form")
            .field("low", &self.low)
            .field("high", &self.high)
            .finish_non_exhaustive()
    }
}

type Make = Box<dyn FnOnce() -> Result<Form, String> + Send>;

/// A form that is made when something needs it, once.
struct Waiting(LazyLock<Result<Form, String>, Make>);

/// The forms that something can collide with, by name. A copy shares them.
#[derive(Clone, Default)]
pub struct Forms(BTreeMap<String, Arc<Waiting>>);

impl Forms {
    /// Adds one that `make` gives, or says why it cannot, when something needs it.
    pub fn insert(
        &mut self,
        name: String,
        make: impl FnOnce() -> Result<Form, String> + Send + 'static,
    ) {
        self.0.insert(name, Arc::new(Waiting(LazyLock::new(Box::new(make)))));
    }

    /// The same forms with other names. `names` has the new name and the one from before.
    pub fn renamed(&self, names: &BTreeMap<String, String>) -> Self {
        let known =
            names.iter().filter_map(|(new, old)| Some((new.clone(), self.0.get(old)?.clone())));
        Self(known.collect())
    }

    /// Makes the form if it is not there yet; nothing when none has this name.
    pub fn get(&self, name: &str) -> Option<Result<&Form, &str>> {
        self.0.get(name).map(|it| it.0.as_ref().map_err(String::as_str))
    }
}

impl fmt::Debug for Forms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}
