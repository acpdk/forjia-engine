use forja_core::Vec3;
use forja_schema::{Hair, HairGuide, even_directions};

/// Locks of a whole ball, of which a head has about half, and places that each one is combed through.
const LOCKS: u32 = 246;
const PLACES: usize = 11;
/// How far from its root hairs grow, so that they cover all between the locks.
const RADIUS: f32 = 0.19;
/// How much the hair in the middle is combed to a side, so that it does not fall on the face.
const SIDEWAYS: f32 = 0.7;
/// How fast it turns down, in each metre.
const TURNS_DOWN: f32 = 60.0;

/// A lock for each root of a head whose face looks at +z: `comb` gives the places that it goes
/// through, the share of it that stays there, and its group.
fn on_a_head(comb: impl Fn(Vec3) -> (Vec<Vec3>, f32, u32)) -> Vec<HairGuide> {
    let lock = |root: [f32; 3]| {
        let (points, pinned_fraction, group) = comb(root.into());
        let points = points.into_iter().map(|place| place.to_array()).collect();
        HairGuide { root, points, length_scale: 1.0, pinned_fraction, radius: RADIUS, group }
    };
    even_directions(LOCKS).into_iter().filter(|root| grows_at(*root)).map(lock).collect()
}

/// Whether hair grows on a head where it looks at `toward`, a direction of length 1.
fn grows_at([_, height, front]: [f32; 3]) -> bool {
    // Heights of the edge of the hair over the ears, over the face and at the neck.
    const EARS: f32 = -0.1;
    const FACE: f32 = 0.6;
    const NECK: f32 = -0.65;
    let edge = if front > 0.0 { FACE } else { NECK };
    height > EARS + (edge - EARS) * front.abs()
}

/// Away from the face and down, to both sides of a line in the middle.
pub fn parted(hair: &Hair, size: Vec3) -> Vec<HairGuide> {
    let radii = size / 2.0;
    let step = hair.length / PLACES as f32;
    on_a_head(|root| {
        let out = (root / radii).normalize_or(Vec3::Y);
        let side = SIDEWAYS.copysign(root.x);
        let back = Vec3::new(root.x + side, -0.5, -0.6 - root.z.max(0.0) * 1.5);
        let back = back.normalize_or(Vec3::NEG_Y);
        let mut way = (out * 0.5 + back).normalize_or(out);
        let mut place = root * radii;
        let down = TURNS_DOWN * (1.0 - hair.stiffness) * step;
        let places = (0..PLACES).map(|_| {
            place = outside(place + way * step, radii);
            way = (way + (back * 0.1 + Vec3::NEG_Y * 0.9) * down).normalize_or(way);
            place
        });
        // No hair follows some locks of each side.
        (places.collect(), 0.0, u32::from(root.x > 0.0))
    })
}

/// Tight over the head to a band behind it, and then loose.
pub fn ponytail(hair: &Hair, size: Vec3) -> Vec<HairGuide> {
    let radii = size / 2.0;
    let band = Vec3::new(0.0, 0.35, -1.0).normalize() * radii * 1.12;
    on_a_head(|root| {
        // Around the head, in even steps.
        let to = band / radii;
        let over = (1_u8..=5).map(|part| {
            let toward = root.lerp(to, f32::from(part) / 6.0).normalize_or(Vec3::Y);
            toward * radii * 1.06
        });
        let mut places: Vec<Vec3> = over.collect();
        let mut from = root * radii;
        let mut to_band = 0.0;
        for place in places.iter().chain([&band]) {
            to_band += from.distance(*place);
            from = *place;
        }
        // Through the band, with some room for all of them, and out before it falls.
        let aside = root * 0.012;
        places.extend([band + aside, band + aside * 2.0 + Vec3::new(0.0, 0.01, -0.05)]);
        places.push(band + aside * 3.0 + Vec3::new(0.0, -0.12, -0.09));
        (places, to_band / hair.length, 0)
    })
}

/// Short, up from the forehead and back, as fingers leave it. Its `clump` and `messy` do the rest.
pub fn tousled(hair: &Hair, size: Vec3) -> Vec<HairGuide> {
    let radii = size / 2.0;
    let step = hair.length / PLACES as f32;
    on_a_head(|root| {
        let out = (root / radii).normalize_or(Vec3::Y);
        // More up in the front, and close to the head at the sides and behind.
        let up = (root.z * 0.9 + root.y * 0.5).max(0.0);
        let back = Vec3::new(root.x * 0.5, up - 0.5, -0.8);
        let way =
            |part: f32| (out * (0.35 + up) * (1.0 - part) + back * (0.4 + part)).normalize_or(out);
        let mut place = root * radii;
        let places = (0..PLACES).map(|index| {
            place = outside(place + way(index as f32 / PLACES as f32) * step, radii);
            place
        });
        (places.collect(), 0.0, 0)
    })
}

/// `place`, no nearer than the head.
fn outside(place: Vec3, radii: Vec3) -> Vec3 {
    let share = (place / radii).length();
    if share >= 1.0 || share <= f32::MIN_POSITIVE { place } else { place / share }
}
