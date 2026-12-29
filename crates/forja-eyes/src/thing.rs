use glam::{Quat, Vec3};

/// Something of the level at a moment.
#[derive(Clone, Debug)]
pub struct Thing {
    /// Its name in the scene.
    pub id: String,
    /// The name of its model.
    pub model: Option<String>,
    /// Centre, in metres.
    pub place: Vec3,
    /// How it is turned.
    pub turn: Quat,
    /// Its box before it turns.
    pub size: Vec3,
    /// The rest that can be compared with the others of its kind, each with its name.
    pub traits: Vec<(&'static str, String)>,
    /// What is drawn of it, in its place. Nothing for a light.
    pub triangles: Vec<[Vec3; 3]>,
    /// Whether the rules move it.
    pub moves: bool,
}

impl Thing {
    /// The name without its number: things that share it are of one kind.
    pub fn kind(&self) -> &str {
        self.id.trim_end_matches(|it: char| it.is_ascii_digit()).trim_end_matches(['_', '-'])
    }

    /// The box around what is drawn, or around its own box.
    pub(crate) fn bounds(&self) -> [Vec3; 2] {
        let ends = self.triangles.iter().flatten().copied();
        let mut ends = ends.peekable();
        if ends.peek().is_some() {
            return around(ends);
        }
        let corner = |n: usize| {
            let side = |bit: usize| if n & bit == 0 { -0.5 } else { 0.5 };
            self.place + self.turn * (self.size * Vec3::new(side(1), side(2), side(4)))
        };
        around((0..8).map(corner))
    }

    /// Degrees that it is turned around y: 0 looks at +z and 90 at +x.
    pub(crate) fn heading(&self) -> f32 {
        let front = self.turn * Vec3::Z;
        front.x.atan2(front.z).to_degrees()
    }
}

pub(crate) fn around(points: impl Iterator<Item = Vec3>) -> [Vec3; 2] {
    points.fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[a, b], it| [a.min(it), b.max(it)])
}
