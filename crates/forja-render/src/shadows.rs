use forja_schema::{Camera, FAR_METRES, NEAR_METRES, Projection, Sun};
use glam::camera::rh::view;
use glam::{Mat4, Vec3, Vec4};

use crate::Item;

/// Shadow maps of one picture, each for a part of the depth that the camera sees.
pub(crate) const MAPS: usize = 4;
/// Pixels of a side of each map, as in `light.wgsl`.
pub(crate) const SIDE: u32 = 1_024;
/// How much the parts grow with the distance: 0 gives all the same depth, 1 the same size on
/// screen.
const GROWTH: f32 = 0.8;
/// The nearest part does not start closer than this share of the furthest.
const NEAREST_PART: f32 = 0.001;

/// A picture of the depth that the sun sees.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowMap {
    pub(crate) matrix: Mat4,
    /// Metres that one of its pixels measures.
    pub(crate) pixel: f32,
    /// Whole pixels that it has moved to the right and down from the centre of the scene.
    pub(crate) origin: (i32, i32),
    /// Metres from its nearest to its furthest place, when its shadows are as soft as real ones, or 0.
    pub(crate) soft: f32,
}

/// Room around what matters, so that its shadow is as fine where it meets the floor.
const AROUND: f32 = 1.25;

/// The ball around `items`: its middle and its radius.
pub(crate) fn ball_of(items: &[Item]) -> Option<(Vec3, f32)> {
    let middles = || items.iter().map(|it| Vec3::from(it.position));
    let middle = middles().reduce(Vec3::min)?.midpoint(middles().reduce(Vec3::max)?);
    let reach =
        |it: &Item| middle.distance(it.position.into()) + Vec3::from(it.size).length() / 2.0;
    let radius = items.iter().map(reach).fold(0.0, f32::max) * AROUND;
    let is_known = middle.is_finite() && radius.is_finite() && radius > 0.0;
    // It grows in steps, so that the shadows do not shake while what matters moves apart.
    is_known.then(|| (middle, radius_step(radius)))
}

/// The nearest of eight steps between each power of 2 and the next that is not less than `radius`.
fn radius_step(radius: f32) -> f32 {
    let power = steady(radius, false);
    let step = power / 8.0;
    if power < radius { (radius / step).ceil() * step } else { radius }
}

/// Metres of a pixel of its map that are always enough for what matters. Very near it the usual maps are
/// finer, but so fine that the edge of the real sun does not fit in what the shader reads.
const FINE_ENOUGH: f32 = 0.004;

/// The maps that cover what the camera sees of `items`, the finest first. When `matters` fits in a map
/// finer than the second one, or fine enough, the first is of it, and the second begins where the first did.
pub(crate) fn maps_of(
    sun: &Sun,
    camera: &Camera,
    aspect: f32,
    items: &[Item],
    matters: Option<(Vec3, f32)>,
) -> Option<[ShadowMap; MAPS]> {
    let ends = sun.shadow_ends;
    let sun = Vec3::from(sun.direction).normalize_or_zero();
    let eye = Eye::new(camera, aspect);
    let (near, far) = reach_of(items, eye.place, eye.forward)?;
    let (lowest, highest) = range_of(items, Vec3::ZERO, sun)?;
    if sun == Vec3::ZERO || near >= far || lowest >= highest {
        return None;
    }
    // A picture that ends sooner than what was rehearsed has finer maps without it.
    let ends = ends.filter(|[first, _, third]| {
        near < *first && *third < far && matches!(camera.projection, Projection::Perspective { .. })
    });
    let mut start = near;
    let mut maps: [ShadowMap; MAPS] = std::array::from_fn(|index| {
        let rehearsed = ends.and_then(|ends| ends.get(index).copied());
        let last = if ends.is_some() { far } else { end_of(index, near, far) };
        let end = rehearsed.unwrap_or(last);
        let (middle, radius) = eye.ball_around(start, end);
        start = end;
        look_from(sun, middle, radius, (lowest, highest))
    });
    if let ([first, second, ..], Some((middle, radius))) = (&mut maps, matters) {
        let subject = look_from(sun, middle, radius, (lowest, highest));
        if subject.pixel < second.pixel.max(FINE_ENOUGH) {
            *first = ShadowMap { soft: highest - lowest, ..subject };
            let end = ends.map_or(end_of(1, near, far), |[_, end, _]| end);
            let (middle, radius) = eye.ball_around(near, end);
            *second = look_from(sun, middle, radius, (lowest, highest));
        }
    }
    Some(maps)
}

/// The map that covers a room, with the shadows that `items` out of it cast in it.
pub(crate) fn map_of_room(sun: &Sun, room: &Item, items: &[Item]) -> Option<ShadowMap> {
    let sun = Vec3::from(sun.direction).normalize_or_zero();
    let (lowest, highest) = range_of(items, Vec3::ZERO, sun)?;
    let is_seen = sun != Vec3::ZERO && lowest < highest;
    let radius = Vec3::from(room.size).length() / 2.0;
    is_seen.then(|| look_from(sun, room.position.into(), radius, (lowest, highest)))
}

/// Nearest and furthest that things are from `from` along `direction`.
pub(crate) fn range_of(items: &[Item], from: Vec3, direction: Vec3) -> Option<(f32, f32)> {
    let mut range = (f32::INFINITY, f32::NEG_INFINITY);
    for item in items {
        let middle = (Vec3::from(item.position) - from).dot(direction);
        let radius = Vec3::from(item.size).length() / 2.0;
        range = (range.0.min(middle - radius), range.1.max(middle + radius));
    }
    (range.0.is_finite() && range.1.is_finite()).then_some(range)
}

/// The power of 2 below or above `metres`. Things that move would otherwise change the size of the
/// maps in every picture, and the edges of the shadows would shake.
fn steady(metres: f32, is_above: bool) -> f32 {
    let mut power = NEAR_METRES;
    while power < metres && power < FAR_METRES {
        power *= 2.0;
    }
    if is_above || power <= NEAR_METRES { power } else { power / 2.0 }
}

/// Where the part `index` of the depth ends.
pub(crate) fn end_of(index: usize, near: f32, far: f32) -> f32 {
    let step = index.saturating_add(1);
    let share = step as f32 / MAPS as f32;
    let first = near.max(far * NEAREST_PART);
    let ratio = far / first;
    // The fourth root, twice a square root, needs no function that differs between systems.
    let root = ratio.sqrt().sqrt();
    let by_ratio = (0..step).fold(first, |end, _| end * root);
    by_ratio * GROWTH + (near + (far - near) * share) * (1.0 - GROWTH)
}

/// What the camera sees at a distance.
struct Eye {
    place: Vec3,
    forward: Vec3,
    /// Half the diagonal of the view: a fixed part, and one for each metre of distance.
    half_diagonal: (f32, f32),
}

impl Eye {
    #[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
    fn new(camera: &Camera, aspect: f32) -> Self {
        let (place, target) = (Vec3::from(camera.position), Vec3::from(camera.target));
        let forward = -view::look_at_mat4(place, target, Vec3::Y).row(2).truncate();
        let diagonal = Vec3::new(aspect, 1.0, 0.0).length();
        let half_diagonal = match camera.projection {
            Projection::Perspective { fov_degrees } => {
                (0.0, diagonal * (fov_degrees.to_radians() / 2.0).tan())
            }
            Projection::Orthographic { height } => (diagonal * height / 2.0, 0.0),
        };
        Self { place, forward, half_diagonal }
    }

    /// The smallest ball around what is seen between two distances. It does not change when the
    /// camera turns, so the shadows do not shake.
    fn ball_around(&self, near: f32, far: f32) -> (Vec3, f32) {
        let (fixed, growing) = self.half_diagonal;
        let (small, large) = (fixed + growing * near, fixed + growing * far);
        let depth = far - near;
        // As far from the corners of the near side as from those of the far one.
        let distance = (depth * depth + large * large - small * small) / (2.0 * depth);
        let distance = distance.clamp(0.0, depth);
        let to_far = depth - distance;
        let radius = (to_far * to_far + large * large).max(distance * distance + small * small);
        (self.place + self.forward * (near + distance), radius.sqrt())
    }
}

/// The radius of the smallest ball around what a camera sees between two distances, with half the diagonal
/// of its view at one metre.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn radius_of(near: f32, far: f32, half_diagonal: f32) -> f32 {
    let eye = Eye { place: Vec3::ZERO, forward: Vec3::Z, half_diagonal: (0.0, half_diagonal) };
    eye.ball_around(near, far).1
}

/// The nearest and furthest that the maps of a picture reach.
pub(crate) fn reach_of(items: &[Item], place: Vec3, forward: Vec3) -> Option<(f32, f32)> {
    let (near, far) = range_of(items, place, forward)?;
    Some((steady(near.max(NEAR_METRES), false), steady(far, true).min(FAR_METRES)))
}

/// Looks from the sun, or from where the rain comes, at a ball. Everything between `lowest` and `highest` towards the sun may cast
/// a shadow on it.
pub(crate) fn look_from(
    sun: Vec3,
    middle: Vec3,
    radius: f32,
    (lowest, highest): (f32, f32),
) -> ShadowMap {
    let across = sun.any_orthonormal_vector();
    let up = sun.cross(across);
    let pixel = 2.0 * radius / SIDE as f32;
    // Moves by whole pixels, so that the edges of the shadows do not shake.
    let start = |axis: Vec3| (middle.dot(axis) / pixel).floor();
    let row = |axis: Vec3| (axis / radius).extend(-start(axis) * pixel / radius);
    let depth = highest - lowest;
    let away = (-sun / depth).extend(highest / depth);
    let matrix = Mat4::from_cols(row(across), row(up), away, Vec4::W).transpose();
    ShadowMap { matrix, pixel, origin: (start(across) as i32, -start(up) as i32), soft: 0.0 }
}

#[cfg(test)]
mod tests {
    use forja_schema::Shape;

    use super::*;

    fn maps(position: Vec3, forward: Vec3, items: &[Item]) -> [ShadowMap; MAPS] {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let target = (position + forward).into();
        let camera = Camera { position: position.into(), target, projection };
        maps_of(&Sun::default(), &camera, 1.5, items, None).unwrap()
    }

    fn cube(position: [f32; 3], side: f32) -> Item {
        let rotation = [0.0, 0.0, 0.0, 1.0];
        Item { id: 0, shape: Shape::Box, position, rotation, size: [side; 3], color: [1.0; 3] }
    }

    #[test]
    fn the_shadows_do_not_shake_when_the_camera_moves_or_turns() {
        let items = [cube([0.0; 3], 90.0), cube([3.0, 0.0, 1.0], 1.0)];
        let first = maps(Vec3::ZERO, Vec3::NEG_Z, &items);
        for step in 1..50_u8 {
            let by = f32::from(step) * 0.0137;
            let forward = Vec3::new(by, by * 0.3, -1.0);
            let moved = maps(Vec3::new(by, 0.0, -by), forward, &items);
            for (before, after) in first.iter().zip(moved) {
                assert_eq!(before.pixel, after.pixel);
                // Every place moves by whole pixels of the map.
                let place = Vec3::new(1.0, 2.0, 3.0);
                let to = |map: &ShadowMap| map.matrix.transform_point3(place) * SIDE as f32 / 2.0;
                let by = to(&after) - to(before);
                assert!((by.x - by.x.round()).abs() < 0.02, "{by}");
                assert!((by.y - by.y.round()).abs() < 0.02, "{by}");
            }
        }
    }

    #[test]
    fn one_map_covers_a_whole_room_and_what_shades_it() {
        let room = Item { size: [8.0, 3.0, 5.0], ..cube([4.0, 1.5, -20.0], 1.0) };
        let tree = cube([14.0, 11.5, -20.0], 2.0);
        let sun = Sun { direction: [1.0, 1.0, 0.0], ..Sun::default() };
        let map = map_of_room(&sun, &room, &[room, tree]).unwrap();
        let seen = |place: Vec3| map.matrix.transform_point3(place);
        for corner in 0..8_u8 {
            let side = |bit: u8, half: f32| if corner & bit == 0 { -half } else { half };
            let corner = Vec3::new(side(1, 4.0), side(2, 1.5), side(4, 2.5));
            let at = seen(Vec3::from(room.position) + corner);
            assert!(at.abs().max_element() <= 1.0 && at.z >= 0.0, "{at}");
        }
        let (tree, room) = (seen(tree.position.into()), seen(room.position.into()));
        assert!((0.0..room.z).contains(&tree.z), "{tree} is between the sun and {room}");
        assert!(map_of_room(&sun, &cube([0.0; 3], 1.0), &[]).is_none());
    }

    #[test]
    fn the_maps_cover_what_is_seen_from_fine_to_coarse() {
        let maps = maps(Vec3::ZERO, Vec3::NEG_Z, &[cube([0.0, 0.0, -50.0], 60.0)]);
        assert!(maps.is_sorted_by(|a, b| a.pixel < b.pixel));
        for distance in [1.0, 5.0, 20.0, 80.0] {
            let place = Vec3::new(0.0, 0.0, -distance);
            let is_inside = |map: &ShadowMap| {
                let seen = map.matrix.transform_point3(place);
                seen.x.abs() < 1.0 && seen.y.abs() < 1.0
            };
            assert!(maps.iter().any(is_inside), "{distance}");
        }
    }

    #[test]
    fn rehearsed_ends_make_near_shadows_finer_until_they_do_not_fit() {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 1.0, 0.0], target: [0.0, 1.0, -1.0], projection };
        let maps = |shadow_ends, far: f32| {
            let sun = Sun { shadow_ends, ..Sun::default() };
            let things = [cube([0.0, 0.0, -2.0], 1.0), cube([0.0, 0.0, -far], 1.0)];
            let maps = maps_of(&sun, &camera, 1.5, &things, None).unwrap();
            maps.map(|it| it.pixel)
        };
        let ends = Some([3.0, 9.0, 50.0]);
        let (usual, rehearsed) = (maps(None, 300.0), maps(ends, 300.0));
        assert!(rehearsed[0] * 3.0 < usual[0], "{usual:?} {rehearsed:?}");
        assert!(rehearsed.is_sorted());
        // The last map still reaches the furthest thing.
        assert!(rehearsed[3] >= usual[3]);
        assert_eq!(maps(ends, 20.0), maps(None, 20.0));
    }

    #[test]
    fn what_matters_has_the_finest_map_and_the_second_one_begins_nearer() {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 1.0, 0.0], target: [0.0, 1.0, -1.0], projection };
        let things = [cube([0.0, 0.0, -0.5], 0.1), cube([0.0, 0.0, -200.0], 1.0)];
        let maps = |matters: &[Item]| {
            maps_of(&Sun::default(), &camera, 1.5, &things, ball_of(matters)).unwrap()
        };
        let actor = cube([0.0, 0.0, -4.0], 1.0);
        let [usual, focused] = [maps(&[]), maps(&[actor])];
        assert!(focused[0].pixel < usual[1].pixel && focused[0].soft > 0.0);
        let middle = focused[0].matrix.project_point3(Vec3::from(actor.position));
        assert!(middle.truncate().length() < 0.01, "{middle}");
        assert!(focused[1].pixel >= usual[1].pixel);
        assert_eq!(focused.map(|it| it.soft)[1..], [0.0; 3]);
        assert_eq!([focused[2].pixel, focused[3].pixel], [usual[2].pixel, usual[3].pixel]);
        // A map of something so large would be coarser than those it has.
        let large = maps(&[cube([0.0, 0.0, -100.0], 150.0)]);
        assert_eq!(large.map(|it| it.pixel), usual.map(|it| it.pixel));
        assert!(ball_of(&[cube([0.0, f32::NAN, 0.0], 1.0)]).is_none());
        // Very near it the usual maps are finer, and its shadow stays as soft as it was.
        let small = cube([0.0, 1.0, -0.3], 0.6);
        let projection = Projection::Perspective { fov_degrees: 5.0 };
        let camera = Camera { projection, ..camera };
        let matters = ball_of(std::slice::from_ref(&small));
        let near = maps_of(&Sun::default(), &camera, 1.5, &[small], matters).unwrap();
        assert!(near[1].pixel < near[0].pixel && near[0].soft > 0.0);
    }

    #[test]
    fn the_ball_around_what_matters_has_all_and_grows_in_steps() {
        let pair = |away| [cube([0.0; 3], 1.0), cube([away, 0.0, 0.0], 1.0)];
        let radius = |away| ball_of(&pair(away)).unwrap().1;
        assert_eq!(radius(2.0), radius(2.01));
        for away in [0.0, 0.3, 1.0, 5.0, 40.0] {
            let least = (away / 2.0 + 3.0_f32.sqrt() / 2.0) * AROUND;
            assert!((least..least * 1.13).contains(&radius(away)), "{away} {}", radius(away));
        }
    }

    #[test]
    fn nothing_to_draw_or_no_direction_has_no_shadows() {
        let projection = Projection::Orthographic { height: 1.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        assert!(maps_of(&Sun::default(), &camera, 1.0, &[], None).is_none());
        let sun = Sun { direction: [0.0; 3], ..Sun::default() };
        let thing = cube([0.0; 3], 1.0);
        assert!(maps_of(&sun, &camera, 1.0, &[thing], None).is_none());
        let broken = cube([f32::NAN, f32::INFINITY, 0.0], 1.0);
        assert!(maps_of(&Sun::default(), &camera, 1.0, &[broken], None).is_none());
        let behind = cube([0.0, 0.0, 50.0], 1.0);
        assert!(maps_of(&Sun::default(), &camera, 1.0, &[behind], None).is_none());
    }
}
