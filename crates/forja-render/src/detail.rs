use std::ops::Range;

use forja_assets::{Mesh, Patches, Step};
use glam::{Mat4, Vec3};

use crate::clusters::Clusters;
use crate::sight::{Ball, Sight};

/// How far from its place a surface may be drawn, in pixels, to draw fewer triangles, when
/// they are not too many in all.
/// `cull.wgsl` has the same.
pub(crate) const UNSEEN: f32 = 0.5;

/// How many mistakes have their triangles counted.
const COUNTS: usize = 30;
/// What each one is of the one before.
const FINER: f32 = 0.8;

/// Which triangles of a mesh to draw, by how large each of its parts is seen.
#[derive(Debug)]
pub(crate) struct Detail {
    /// Without their indices, which are in the graphics card.
    patches: Patches,
    /// Where the indices of each patch are, and the ball around it.
    drawn: Vec<(Range<u32>, Ball)>,
    /// Some mistakes, from the largest to none, and the triangles that are drawn with each one.
    counts: Vec<(f32, u64)>,
}

/// What of a model is seen, and so has to be right.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shows {
    /// Its shape, its texture and its light.
    All,
    /// Only its shape, as in a shadow.
    Shape,
}

impl Shows {
    fn mistake(self, step: &Step) -> f32 {
        match self {
            Self::All => step.mistake,
            Self::Shape => step.outline,
        }
    }
}

/// A model in the scene.
pub(crate) struct Placed {
    pub(crate) place: u32,
    /// Moves a point of the model to its place.
    pub(crate) matrix: Mat4,
    /// Around all of it.
    pub(crate) ball: Ball,
    /// Whether its bones or shapes move it. Then nobody knows where each part is, only the whole.
    pub(crate) moves: bool,
}

/// Indices to draw, and the places that need the same ones.
type Choice = (Vec<Range<u32>>, Range<u32>);

impl Detail {
    /// Also returns the indices of every patch as bytes, for the graphics card. It puts in `clusters`
    /// those that it can choose from, if any.
    pub(crate) fn new(
        mesh: &Mesh,
        mut patches: Patches,
        mut clusters: Option<&mut Clusters>,
    ) -> (Self, Vec<u8>) {
        let bytes_of_all = patches.patches.iter().map(|it| size_of_val(&it.indices[..]));
        let bytes_of_all = bytes_of_all.fold(0, usize::saturating_add);
        let (mut drawn, mut bytes) = (Vec::new(), Vec::with_capacity(bytes_of_all));
        let mut start = 0_u32;
        for patch in &mut patches.patches {
            if let Some(clusters) = &mut clusters {
                clusters.add(mesh, patch, &patches.steps, start);
            }
            let indices = std::mem::take(&mut patch.indices);
            let end = start.saturating_add(u32::try_from(indices.len()).unwrap_or(u32::MAX));
            drawn.push((start..end, ball_around(mesh, &indices)));
            indices.iter().for_each(|index| bytes.extend_from_slice(&index.to_le_bytes()));
            start = end;
        }
        let counts = count(&patches, &drawn);
        (Self { patches, drawn, counts }, bytes)
    }

    /// The triangles of the whole mesh when it may be `mistake` metres wrong, or a few more.
    pub(crate) fn triangles_with(&self, mistake: f32) -> u64 {
        let found = self.counts.iter().find(|(it, _)| *it <= mistake);
        found.or(self.counts.last()).map_or(0, |(_, triangles)| *triangles)
    }

    /// The simplest patches whose mistakes are at most `mistake` metres of the model.
    pub(crate) fn choose_all(&self, mistake: f32, seen: Shows) -> Vec<Range<u32>> {
        let mut found: Vec<Range<u32>> = Vec::new();
        let chosen = self.patches.choose(|step| seen.mistake(step) <= mistake);
        for ((indices, _), _) in self.drawn.iter().zip(chosen).filter(|(_, is_chosen)| *is_chosen) {
            match found.last_mut() {
                Some(last) if last.end == indices.start => last.end = indices.end,
                _ => found.push(indices.clone()),
            }
        }
        found
    }

    /// For each place, the simplest patches whose mistakes are at most `mistake` pixels, without those out of
    /// `sight`. Places that follow each other with the same patches are together.
    pub(crate) fn choose(
        &self,
        places: &[Placed],
        sight: &Sight,
        (mistake, seen): (f32, Shows),
    ) -> Vec<Choice> {
        let mut found: Vec<Choice> = Vec::new();
        for placed in places {
            let indices = self.choose_one(placed, sight, (mistake, seen));
            let after = placed.place.saturating_add(1);
            match found.last_mut() {
                Some((last, places)) if places.end == placed.place && *last == indices => {
                    places.end = after;
                }
                _ => found.push((indices, placed.place..after)),
            }
        }
        found
    }

    /// How many triangles a lamp or the sun draws of it where its shape may be `mistake` pixels wrong.
    pub(crate) fn triangles_of_shadow(&self, placed: &Placed, sight: &Sight, mistake: f32) -> u64 {
        let found = self.choose_one(placed, sight, (mistake, Shows::Shape));
        found.iter().map(|it| it.len() as u64 / 3).fold(0, u64::saturating_add)
    }

    fn choose_one(
        &self,
        placed: &Placed,
        sight: &Sight,
        (mistake, seen): (f32, Shows),
    ) -> Vec<Range<u32>> {
        let scale = placed.matrix.x_axis.truncate().length();
        let place = |ball: Ball| {
            if placed.moves {
                return placed.ball;
            }
            Ball {
                middle: placed.matrix.transform_point3(ball.middle),
                radius: ball.radius * scale,
            }
        };
        let is_unseen = |step: &Step| {
            let ball = place(Ball { middle: step.middle, radius: step.radius });
            // Without a mistake it does not matter that the camera is inside the ball.
            let wrong = seen.mistake(step);
            wrong <= 0.0 || wrong * scale * sight.pixels_of_metre(ball) <= mistake
        };
        let mut found: Vec<Range<u32>> = Vec::new();
        let chosen = self.patches.choose(is_unseen);
        for ((indices, ball), _) in
            self.drawn.iter().zip(chosen).filter(|(_, is_chosen)| *is_chosen)
        {
            if !sight.sees(place(*ball)) {
                continue;
            }
            match found.last_mut() {
                Some(last) if last.end == indices.start => last.end = indices.end,
                _ => found.push(indices.clone()),
            }
        }
        found
    }
}

/// The triangles with each of some mistakes, and with none.
fn count(patches: &Patches, drawn: &[(Range<u32>, Ball)]) -> Vec<(f32, u64)> {
    let largest = patches.steps.iter().map(|it| it.mistake).fold(0.0, f32::max);
    let mistakes = std::iter::successors(Some(largest), |it| Some(it * FINER)).take(COUNTS);
    let triangles = |is_unseen: &dyn Fn(&Step) -> bool| {
        let chosen = drawn.iter().zip(patches.choose(is_unseen)).filter(|(_, it)| *it);
        chosen.map(|((indices, _), _)| indices.len() as u64 / 3).sum::<u64>()
    };
    let counts = mistakes.map(|most| (most, triangles(&|it| it.mistake <= most)));
    counts.chain([(0.0, triangles(&|_| false))]).collect()
}

fn ball_around(mesh: &Mesh, indices: &[u32]) -> Ball {
    let points = indices.iter().filter_map(|it| mesh.vertices.get(*it as usize));
    let points = points.map(|it| it.position);
    let (low, high) = points
        .clone()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), it| (low.min(it), high.max(it)));
    let middle = low.midpoint(high);
    Ball { middle, radius: points.map(|it| it.distance(middle)).fold(0.0, f32::max) }
}

#[cfg(test)]
mod tests {
    use forja_assets::{Patch, Vertex};
    use forja_schema::{Camera, Projection};

    use super::*;
    use crate::frame::view_projection;

    #[test]
    fn each_place_has_what_is_not_seen_to_be_wrong_and_nothing_out_of_sight() {
        // Two triangles a metre apart, and one that takes the place of both and is 1 cm wrong.
        let corner = |x: f32| {
            let (normal, position) = (Vec3::Z, Vec3::new(x, 0.0, 0.0));
            let (bones, weights) = ([0; 4], [u16::MAX, 0, 0, 0]);
            Vertex { position, normal, uv: [0.0; 2], color: [u16::MAX; 4], bones, weights }
        };
        let vertices = [-0.5, -0.4, -0.45, 0.5, 0.4, 0.45].map(corner).to_vec();
        let mesh = Mesh { vertices, ..Mesh::default() };
        let patch = |indices: [u32; 3], made_by, replaced_by| Patch {
            indices: indices.to_vec(),
            made_by,
            replaced_by,
        };
        let patches = vec![
            patch([0, 1, 2], None, Some(0)),
            patch([3, 4, 5], None, Some(0)),
            patch([0, 3, 2], Some(0), None),
        ];
        let steps = vec![Step { middle: Vec3::ZERO, radius: 0.5, mistake: 0.01, outline: 0.001 }];
        let (detail, bytes) =
            Detail::new(&mesh, Patches { patches, steps, ..Patches::default() }, None);
        assert_eq!(bytes.len(), 9 * 4);

        // 100 pixels for each metre that is one metre away, so 1 cm is half a pixel 2 metres away.
        let projection = Projection::Perspective { fov_degrees: 90.0 };
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        let sight = Sight::new(view_projection(&camera, 1.0), 200);
        let at = |place, x: f32, z: f32| {
            let middle = Vec3::new(x, 0.0, z);
            let ball = Ball { middle, radius: 0.5 };
            Placed { place, matrix: Mat4::from_translation(middle), ball, moves: false }
        };
        let places = [
            at(0, 0.0, -9.0),
            at(1, 0.0, -8.0),
            at(2, 0.0, -1.5),
            // The second triangle is beyond the right edge.
            at(3, 1.6, -1.5),
            at(5, 0.0, -9.0),
        ];
        let one = |indices: Range<u32>| Vec::from([indices]);
        let found = detail.choose(&places, &sight, (UNSEEN, Shows::All));
        let expected = [(6..9, 0..2), (0..6, 2..3), (0..3, 3..4), (6..9, 5..6)]
            .map(|(it, places)| (one(it), places));
        assert_eq!(found, expected);
        // Its shape alone is only 1 mm wrong, so its shadow has the simple one from nearer.
        let shadow = detail.choose(&places[2..3], &sight, (UNSEEN, Shows::Shape));
        assert_eq!(shadow, [(one(6..9), 2..3)]);
        // With bones the whole model decides, and none of it is left out.
        let moves = Placed { moves: true, ..at(0, 1.6, -1.5) };
        assert_eq!(detail.choose(&[moves], &sight, (UNSEEN, Shows::All)), [(one(0..6), 0..1)]);
    }
}
