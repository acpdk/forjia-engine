use glam::{Vec3, Vec3Swizzles};

/// A solid with flat sides and no hollows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Its sides. Two that meet have exactly the same corners there.
    pub faces: Vec<Face>,
}

/// A flat side of a [`Cell`].
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Direction out of the solid, of length 1.
    pub normal: Vec3,
    /// Three or more, counter-clockwise seen from outside.
    pub corners: Vec<Vec3>,
    /// Whether it is a part of the surface of the whole, and not a cut.
    pub is_outside: bool,
}

/// What is this near is in the same place, as a share of the size of the solid.
const SAME: f32 = 1e-5;

impl Cell {
    /// A box around the origin.
    pub(crate) fn cuboid(size: Vec3, is_outside: bool) -> Self {
        let half = size / 2.0;
        let face = |normal: Vec3| {
            let up = normal.zxy().abs();
            let right = up.cross(normal);
            let corner = |x: f32, y: f32| (normal + right * x + up * y) * half;
            let corners =
                vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            Face { normal, corners, is_outside }
        };
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        Self { faces: axes.into_iter().flat_map(|axis| [face(axis), face(-axis)]).collect() }
    }

    /// Takes away what is further than `reach` from the origin in the direction `normal`.
    pub(crate) fn cut(&mut self, normal: Vec3, reach: f32, is_outside: bool) {
        let Some([low, high]) = self.bounds() else { return };
        let same = low.distance(high) * SAME;
        let out = |point: Vec3| normal.dot(point) - reach;
        if self.corners().all(|it| out(it) <= same) {
            return;
        }
        let mut edge = Vec::new();
        for face in &mut self.faces {
            if face.corners.iter().all(|it| out(*it) <= same) {
                continue;
            }
            let mut kept = Vec::new();
            let next = face.corners.iter().cycle().skip(1);
            for (a, b) in face.corners.iter().zip(next) {
                let (out_a, out_b) = (out(*a), out(*b));
                if out_a <= same {
                    kept.push(*a);
                }
                if (out_a <= same) != (out_b <= same) {
                    // Always from inside, so that both faces of a side get the same bits.
                    let (from, to) = if out_a <= same {
                        ((*a, out_a), (*b, out_b))
                    } else {
                        ((*b, out_b), (*a, out_a))
                    };
                    let inside = (-from.1).max(0.0);
                    let point = from.0 + (to.0 - from.0) * (inside / (inside + to.1));
                    kept.push(point);
                    edge.push(point);
                }
            }
            kept.dedup();
            if kept.len() > 1 && kept.first() == kept.last() {
                kept.pop();
            }
            face.corners = kept;
        }
        self.faces.retain(|face| face.corners.len() > 2);
        let corners = around(edge, normal);
        if corners.len() > 2 {
            self.faces.push(Face { normal, corners, is_outside });
        }
    }

    /// The distance to its farthest corner.
    pub(crate) fn farthest_from(&self, point: Vec3) -> f32 {
        self.corners().map(|it| it.distance_squared(point)).fold(0.0, f32::max).sqrt()
    }

    /// Every corner of every face.
    fn corners(&self) -> impl Iterator<Item = Vec3> {
        self.faces.iter().flat_map(|face| face.corners.iter().copied())
    }

    /// Its corners, each one once and without those that are almost in the same place.
    pub fn points(&self) -> Vec<Vec3> {
        let Some([low, high]) = self.bounds() else { return Vec::new() };
        let whole = low.distance(high);
        // Both sides of a thin sheet stay apart.
        let same = (whole * 1e-3).min((high - low).min_element() * 0.1).max(whole * 1e-6);
        let mut points: Vec<Vec3> = Vec::new();
        for corner in self.corners() {
            if points.iter().all(|it| it.distance(corner) > same) {
                points.push(corner);
            }
        }
        points
    }

    /// Its lowest and highest corner; nothing when it is empty.
    pub fn bounds(&self) -> Option<[Vec3; 2]> {
        let around = |[low, high]: [Vec3; 2], it: Vec3| [low.min(it), high.max(it)];
        let bounds = self.corners().fold([Vec3::INFINITY, Vec3::NEG_INFINITY], around);
        (!self.faces.is_empty()).then_some(bounds)
    }

    /// Cubic metres.
    pub fn volume(&self) -> f32 {
        self.tetrahedra().map(|(_, volume)| volume).sum()
    }

    /// Its centre of mass; nothing when it is empty.
    pub fn middle(&self) -> Option<Vec3> {
        let (sum, volume) = self
            .tetrahedra()
            .fold((Vec3::ZERO, 0.0), |(sum, whole), (at, it)| (sum + at * it, whole + it));
        (volume > 0.0).then(|| sum / volume)
    }

    /// The middle and the volume of the solids with three sides that fill it, all with the same tip.
    fn tetrahedra(&self) -> impl Iterator<Item = (Vec3, f32)> {
        let tip = self.corners().next().unwrap_or_default();
        self.faces.iter().flat_map(|face| face.triangles()).map(move |[a, b, c]| {
            let volume = (a - tip).dot((b - tip).cross(c - tip)) / 6.0;
            ((a + b + c + tip) / 4.0, volume)
        })
    }
}

impl Face {
    /// Triangles that fill it, counter-clockwise seen from outside.
    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> {
        let first = self.corners.first().copied().unwrap_or_default();
        let rest = self.corners.iter().skip(1).copied();
        rest.clone().zip(rest.skip(1)).map(move |(b, c)| [first, b, c])
    }
}

/// The corners of a face that looks along `normal`, each one once and counter-clockwise.
fn around(mut points: Vec<Vec3>, normal: Vec3) -> Vec<Vec3> {
    let middle = points.iter().sum::<Vec3>() / points.len().max(1) as f32;
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    // Grows with the angle, from 0 to 4, without its sines.
    let turn = |point: &Vec3| {
        let (x, y) = ((point - middle).dot(right), (point - middle).dot(up));
        let share = y / (x.abs() + y.abs()).max(f32::MIN_POSITIVE);
        if x < 0.0 {
            2.0 - share
        } else if y < 0.0 {
            4.0 + share
        } else {
            share
        }
    };
    points.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    points.dedup();
    points
}
