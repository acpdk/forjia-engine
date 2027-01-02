#![allow(
    clippy::disallowed_methods,
    reason = "light only changes the picture, where the last bit may differ between systems"
)]
#![allow(clippy::arithmetic_side_effects, reason = "only numbers with a point are added up")]

use glam::{Quat, Vec3, Vec4};

/// The light that arrives from all sides, computed before the game is played and kept apart for each
/// source, so that a lamp, the sun or the sky may change their colour. `forja-judge` makes it.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedLight {
    /// Metres of a side of the cells of the first level. Those of each other one have half of it.
    pub coarsest: f32,
    /// For each level, the cubes of four cells that it has: where each one is, in cubes, and its number.
    pub levels: Vec<Vec<([i32; 3], u32)>>,
    /// The places at the corners of the cells of each cube, along x, then y, then z.
    pub cubes: Vec<[u32; 125]>,
    /// How many places there are.
    pub places: u32,
    /// Metres from each place down to what is under it.
    pub below: Vec<f32>,
    /// Whether the sun arrives at each place: a bit for each of its directions, in the order of `sources`.
    pub sunny: Vec<u32>,
    /// Other places of some of those things, as of a door that opens.
    pub poses: Vec<PreparedThing>,
    /// The light of each source.
    pub sources: Vec<PreparedSource>,
    /// The things that were there: their identifier, position, rotation and size.
    pub things: Vec<PreparedThing>,
}

/// What one source gives.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedSource {
    /// Which one it is.
    pub kind: PreparedKind,
    /// 0, or the number from 1 of the one of [`PreparedLight::poses`] of which this is only what changes.
    pub pose: u32,
    /// The places that it lights enough to be seen.
    pub places: Vec<u32>,
    /// Its light in each one, as [`pack_light`] writes it.
    pub light: Vec<[u32; 4]>,
}

/// Something that gives light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreparedKind {
    /// The colour of the sky above, or the light from all sides where there is no sky.
    SkyTop,
    /// The colour of the sky at the horizon.
    SkyHorizon,
    /// The colour that the sky has below the horizon.
    SkyGround,
    /// All that shines by itself.
    Glow,
    /// The sun in this direction.
    Sun([f32; 3]),
    /// The lamp of an entity, and where it was.
    Lamp(u64, [f32; 3]),
}

/// A thing that was there when the light was computed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreparedThing {
    /// Of its item.
    pub id: u64,
    /// Metres.
    pub position: [f32; 3],
    /// A quaternion.
    pub rotation: [f32; 4],
    /// Metres.
    pub size: [f32; 3],
}

const START: &[u8; 8] = b"FORJALIT";
const VERSION: u32 = 3;

/// How large the numbers of a colour are goes in 10 bits, as steps of a power of 2 from this one.
const SMALLEST_POWER: f32 = -20.0;
const STEPS: f32 = 32.0;

/// Writes in 16 bytes the light of a place: for each colour, the numbers `xyz . normal + w` of what a
/// surface there receives.
pub fn pack_light(light: &[Vec4; 3]) -> [u32; 4] {
    let mut out = [0; 4];
    let (sizes, colors) = out.split_at_mut(1);
    for ((color, light), shift) in colors.iter_mut().zip(light).zip([0, 10, 20]) {
        let most = light.abs().max_element().max(f32::MIN_POSITIVE);
        let size = ((most.log2() - SMALLEST_POWER) * STEPS).ceil().clamp(0.0, 1023.0);
        let part = *light / (size / STEPS + SMALLEST_POWER).exp2();
        let bytes = part.to_array().map(|it| (it.clamp(-1.0, 1.0) * 127.0).round() as i8);
        *color = u32::from_le_bytes(bytes.map(i8::cast_unsigned));
        for it in sizes.iter_mut() {
            *it |= (size as u32) << shift;
        }
    }
    out
}

/// Reads what [`pack_light`] wrote.
pub fn unpack_light(light: [u32; 4]) -> [Vec4; 3] {
    let [sizes, colors @ ..] = light;
    let mut shifts = [0, 10, 20].into_iter();
    colors.map(|color| {
        let size = (sizes >> shifts.next().unwrap_or(0) & 1023) as f32;
        let bytes = color.to_le_bytes().map(|it| f32::from(it.cast_signed()) / 127.0);
        Vec4::from(bytes) * (size / STEPS + SMALLEST_POWER).exp2()
    })
}

impl PreparedLight {
    /// Writes it down for a file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Writer(START.to_vec());
        out.number(VERSION);
        out.floats(&[self.coarsest]);
        out.number(self.places);
        out.count(self.levels.len());
        for level in &self.levels {
            out.count(level.len());
            for (place, cube) in level {
                place.iter().for_each(|it| out.number(it.cast_unsigned()));
                out.number(*cube);
            }
        }
        out.count(self.cubes.len());
        self.cubes.iter().flatten().for_each(|it| out.number(*it));
        out.count(self.below.len());
        out.floats(&self.below);
        out.count(self.sunny.len());
        self.sunny.iter().for_each(|it| out.number(*it));
        for things in [&self.things, &self.poses] {
            out.count(things.len());
            for thing in things {
                out.0.extend(thing.id.to_le_bytes());
                out.floats(&thing.position);
                out.floats(&thing.rotation);
                out.floats(&thing.size);
            }
        }
        out.count(self.sources.len());
        for source in &self.sources {
            let (kind, id, place) = match source.kind {
                PreparedKind::SkyTop => (0, 0, [0.0; 3]),
                PreparedKind::SkyHorizon => (1, 0, [0.0; 3]),
                PreparedKind::SkyGround => (2, 0, [0.0; 3]),
                PreparedKind::Glow => (3, 0, [0.0; 3]),
                PreparedKind::Sun(toward) => (4, 0, toward),
                PreparedKind::Lamp(id, place) => (5, id, place),
            };
            out.number(kind);
            out.number(source.pose);
            out.0.extend(id.to_le_bytes());
            out.floats(&place);
            out.count(source.places.len());
            source.places.iter().for_each(|it| out.number(*it));
            source.light.iter().flatten().for_each(|it| out.number(*it));
        }
        out.0
    }

    /// Reads what [`Self::to_bytes`] wrote. Nothing if it is damaged or another version wrote it.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut file = Reader(bytes.strip_prefix(START)?);
        if file.number()? != VERSION {
            return None;
        }
        let coarsest = file.float()?;
        let places = file.number()?;
        let levels = file.list(|it| {
            it.list(|it| {
                Some((
                    [it.number()?, it.number()?, it.number()?].map(u32::cast_signed),
                    it.number()?,
                ))
            })
        })?;
        let cubes = file.list(|it| {
            let mut cube = [0; 125];
            for place in &mut cube {
                *place = it.number()?;
            }
            Some(cube)
        })?;
        let below = file.list(Reader::float)?;
        let sunny = file.list(Reader::number)?;
        let thing = |it: &mut Reader<'_>| {
            let id = it.long()?;
            let (position, rotation, size) = (it.floats()?, it.floats()?, it.floats()?);
            Some(PreparedThing { id, position, rotation, size })
        };
        let (things, poses) = (file.list(thing)?, file.list(thing)?);
        let sources = file.list(|it| {
            let (kind, pose, id, place) = (it.number()?, it.number()?, it.long()?, it.floats()?);
            let kind = match kind {
                0 => PreparedKind::SkyTop,
                1 => PreparedKind::SkyHorizon,
                2 => PreparedKind::SkyGround,
                3 => PreparedKind::Glow,
                4 => PreparedKind::Sun(place),
                5 => PreparedKind::Lamp(id, place),
                _ => return None,
            };
            let places = it.list(Reader::number)?;
            let mut light = Vec::with_capacity(places.len());
            for _ in &places {
                light.push([it.number()?, it.number()?, it.number()?, it.number()?]);
            }
            Some(PreparedSource { kind, pose, places, light })
        })?;
        let light = Self { coarsest, levels, cubes, places, below, sunny, things, poses, sources };
        (file.0.is_empty() && light.is_whole()).then_some(light)
    }

    /// Whether every number is of something that is there.
    fn is_whole(&self) -> bool {
        let count = self.cubes.len();
        let mut cubes = self.levels.iter().flatten().map(|it| it.1 as usize);
        let mut places =
            self.cubes.iter().flatten().chain(self.sources.iter().flat_map(|it| &it.places));
        self.coarsest.is_finite()
            && self.coarsest > 0.0
            && self.levels.len() <= MOST_LEVELS
            && count <= MOST_CUBES
            && self.levels.iter().map(Vec::len).sum::<usize>() == count
            && self.places as usize <= count.saturating_mul(125)
            && self.below.len() == self.places as usize
            && self.sources.iter().all(|it| it.pose as usize <= self.poses.len())
            && self.sunny.len() == self.places as usize
            && self.sources.iter().all(|it| it.places.len() <= self.places as usize)
            && cubes.all(|it| it < count)
            && places.all(|it| *it < self.places)
    }
}

impl PreparedThing {
    /// How far it is from another place: metres, and each radian that it is turned as one more.
    pub fn far_from(&self, position: [f32; 3], rotation: [f32; 4]) -> f32 {
        let turned = Quat::from_array(self.rotation).dot(Quat::from_array(rotation));
        Vec3::from(self.position).distance(position.into()) + turned.abs().min(1.0).acos() * 2.0
    }
}

/// Cubes that the shaders can name in numbers of 16 bits.
const MOST_CUBES: usize = 4096;

/// Levels that the shaders know, as in `prepared.wgsl`.
pub const MOST_LEVELS: usize = 6;

struct Writer(Vec<u8>);

impl Writer {
    fn number(&mut self, number: u32) {
        self.0.extend(number.to_le_bytes());
    }
    fn count(&mut self, count: usize) {
        self.number(u32::try_from(count).unwrap_or(u32::MAX));
    }
    fn floats(&mut self, numbers: &[f32]) {
        numbers.iter().for_each(|it| self.0.extend(it.to_le_bytes()));
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const COUNT: usize>(&mut self) -> Option<[u8; COUNT]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }
    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    fn long(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }
    /// Only one that is a number, and not too large for one of 16 bits.
    fn float(&mut self) -> Option<f32> {
        self.bytes().map(f32::from_le_bytes).filter(|it| it.is_finite())
    }
    fn floats<const COUNT: usize>(&mut self) -> Option<[f32; COUNT]> {
        let mut all = [0.0; COUNT];
        for it in &mut all {
            *it = self.float()?;
        }
        Some(all)
    }
    /// Never makes room for more than the bytes that are left.
    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.number()? as usize;
        let mut all = Vec::with_capacity(count.min(self.0.len() / 4));
        for _ in 0..count {
            all.push(one(self)?);
        }
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light() -> PreparedLight {
        PreparedLight {
            coarsest: 0.5,
            levels: vec![vec![([-1, 0, 2], 0)], vec![]],
            cubes: vec![std::array::from_fn(|it| it as u32 % 3)],
            places: 3,
            below: vec![0.5; 3],
            sunny: vec![0, 1, 2],
            sources: vec![
                PreparedSource {
                    kind: PreparedKind::Sun([0.0, 1.0, 0.0]),
                    pose: 0,
                    places: vec![0, 2],
                    light: vec![[1, 2, 3, 4]; 2],
                },
                PreparedSource {
                    kind: PreparedKind::Lamp(7, [1.0, 2.0, 3.0]),
                    pose: 1,
                    places: vec![],
                    light: vec![],
                },
            ],
            things: vec![PreparedThing {
                id: 9,
                position: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                size: [2.0; 3],
            }],
            poses: vec![PreparedThing {
                id: 9,
                position: [3.0; 3],
                rotation: [0.0, 1.0, 0.0, 0.0],
                size: [2.0; 3],
            }],
        }
    }

    #[test]
    fn a_file_of_light_comes_back_the_same_and_one_that_is_damaged_is_refused() {
        let bytes = light().to_bytes();
        assert_eq!(PreparedLight::from_bytes(&bytes), Some(light()));
        for end in 0..bytes.len() {
            assert_eq!(PreparedLight::from_bytes(&bytes[..end]), None, "{end}");
        }
        for at in 0..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[at] = 0xff;
            // It may still be a file, but never one that points out of itself.
            if let Some(light) = PreparedLight::from_bytes(&damaged) {
                assert!(light.is_whole());
            }
        }
        let long = [bytes, vec![0]].concat();
        assert_eq!(PreparedLight::from_bytes(&long), None);
    }

    #[test]
    fn packed_light_is_right_to_one_part_in_a_hundred_of_its_colour() {
        for size in [1e-5_f32, 0.02, 1.0, 900.0] {
            let light = [
                Vec4::new(0.3, -0.2, 0.9, 1.0) * size,
                Vec4::new(-1.0, 0.0, 0.0, 0.1) * size,
                Vec4::ZERO,
            ];
            for (found, right) in unpack_light(pack_light(&light)).iter().zip(light) {
                assert!((*found - right).abs().max_element() < size * 0.01, "{found} {right}");
            }
        }
    }
}
