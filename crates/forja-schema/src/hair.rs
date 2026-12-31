use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::scene::check_color;

/// Shortest and longest hair, in metres.
const MIN_LENGTH: f32 = 0.005;
const MAX_LENGTH: f32 = 2.0;
/// Fewest and most hairs of one entity.
const MIN_STRANDS: u32 = 100;
const MAX_STRANDS: u32 = 100_000;
/// About how many locks of an entity are moved. Each hair that is drawn follows the nearest ones.
pub const HAIR_LOCKS: u32 = 128;
/// Most guides of a hairstyle, points that one is combed through, and how far each may be, in metres.
const MAX_GUIDES: usize = 256;
const MAX_POINTS: usize = 12;
const MAX_PLACE: f32 = 4.0;
/// Longest side of what has hair, in metres.
const MAX_SIDE: f32 = 10.0;

/// Hair or fur that grows from the ball that fits in the box of an entity, flattened as the box is.
/// It falls, moves with the entity and the wind of the scene, and lies on that ball and on what has
/// `physics`. The shape of the entity is not drawn: put the box around the head of a model.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hair {
    /// Metres that each hair measures.
    #[schemars(range(min = MIN_LENGTH, max = MAX_LENGTH))]
    pub length: f32,
    /// How many hairs there are. They are as wide as it takes to cover what is under them, so fewer
    /// look coarser. A picture shows fewer and wider ones from far.
    #[serde(default = "many")]
    #[schemars(range(min = MIN_STRANDS, max = MAX_STRANDS))]
    pub strands: u32,
    /// How well it keeps its shape: 0 hangs, 0.3 is combed hair and 1 stands, as short fur.
    #[serde(default = "a_little")]
    #[schemars(range(min = 0, max = 1))]
    pub stiffness: f32,
    /// How curly it is: 0 is straight, 0.4 wavy and 1 has tight curls.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub curl: f32,
    /// How much the hairs gather in small locks, one inside another: 0 lie one by one, as brushed fur, and 0.9
    /// is short hair combed with the fingers.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = 1))]
    pub clump: f32,
    /// How much each lock goes its own way, over or under those beside it, and how many hairs leave them:
    /// 0.35 is natural.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = 1))]
    pub messy: f32,
    /// The colour of the ends. `color` of the entity is that of the roots, and of the whole hair
    /// without this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub tip_color: Option<[f32; 3]>,
    /// A hairstyle of the game: the guide hairs that every hair follows, up to 256. Without it, hair grows
    /// everywhere, as the fur of an animal.
    /// The rules may make them with a formula.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<HairGuide>,
}

/// A guide hair, which stands for a lock. The hairs around it go where it goes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HairGuide {
    /// Where it grows: the direction from the middle of the ball, before the entity turns.
    pub root: [f32; 3],
    /// Up to 12 points that it is combed through, in metres from the middle of the entity before it turns.
    /// It goes on straight after the last one. It falls from there: `stiffness` says how much it comes back.
    pub points: Vec<[f32; 3]>,
    /// How long it is, as a share of `length`.
    #[serde(default = "whole")]
    pub length_scale: f32,
    /// The share of it, from its root, that stays as it is combed, as in a ponytail up to its band.
    #[serde(default)]
    pub pinned_fraction: f32,
    /// How far from its root hairs grow, on a ball of radius 1: 0.2 for one of 128 that cover a head.
    #[serde(default = "a_part")]
    pub radius: f32,
    /// A hair only follows guides with the same number, so that a parting opens between two of them.
    #[serde(default)]
    pub group: u32,
}

fn is_zero(share: &f32) -> bool {
    *share == 0.0
}

impl Hair {
    /// Where each guide grows, as directions of length 1.
    pub fn roots(&self) -> Vec<[f32; 3]> {
        roots_of(&self.guides)
    }
}

/// Where each of `guides` grows, or [`HAIR_LOCKS`] evenly spread without them, as directions of length 1.
pub fn roots_of(guides: &[HairGuide]) -> Vec<[f32; 3]> {
    if guides.is_empty() {
        return even_directions(HAIR_LOCKS);
    }
    let unit = |guide: &HairGuide| {
        let length = guide.root.iter().map(|it| it * it).sum::<f32>().sqrt();
        // The rules may give one that says nothing.
        let is_right = length.is_finite() && length > 0.0;
        if is_right { guide.root.map(|it| it / length) } else { [0.0, 1.0, 0.0] }
    };
    // The number of a guide is a byte in the graphics card.
    guides.iter().take(MAX_GUIDES).map(unit).collect()
}

/// `count` directions of length 1, evenly spread around a ball: the same ones for the same count. Rules can
/// choose among them where the guides of a hairstyle grow.
pub fn even_directions(count: u32) -> Vec<[f32; 3]> {
    // The cosine and the sine of the golden angle, which never lines points up.
    const TURN: [f32; 2] = [-0.737_368_9, 0.675_490_3];
    let [mut x, mut z] = [1.0_f32, 0.0_f32];
    let around = (0..count).map(|index| {
        let height = 1.0 - (index as f32 + 0.5) * 2.0 / count as f32;
        let wide = (1.0 - height * height).max(0.0).sqrt();
        let toward = [x * wide, height, z * wide];
        let [cosine, sine] = TURN;
        [x, z] = [x * cosine - z * sine, x * sine + z * cosine];
        // Rounding must not take it away from the circle.
        let length = (x * x + z * z).sqrt();
        [x, z] = [x / length, z / length];
        toward
    });
    around.collect()
}

fn whole() -> f32 {
    1.0
}

fn a_part() -> f32 {
    0.2
}

fn many() -> u32 {
    20_000
}

fn a_little() -> f32 {
    0.3
}

impl Hair {
    pub(crate) fn validate(&self, path: &str, size: [f32; 3], found: &mut Vec<Diagnostic>) {
        let mut check = |field: &str, is_right: bool, problem: String| {
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_hair",
                    format!("{path}.{field}"),
                    problem,
                    "The command `schema scene` describes each field of a hair.",
                ));
            }
        };
        check(
            "hair.length",
            (MIN_LENGTH..=MAX_LENGTH).contains(&self.length),
            format!("{} is outside {MIN_LENGTH} to {MAX_LENGTH} metres", self.length),
        );
        check(
            "hair.strands",
            (MIN_STRANDS..=MAX_STRANDS).contains(&self.strands),
            format!("{} is outside {MIN_STRANDS} to {MAX_STRANDS}", self.strands),
        );
        for (field, value) in [
            ("stiffness", self.stiffness),
            ("curl", self.curl),
            ("clump", self.clump),
            ("messy", self.messy),
        ] {
            let is_right = (0.0..=1.0).contains(&value);
            check(&format!("hair.{field}"), is_right, format!("{value} is outside 0 to 1"));
        }
        check(
            "hair.guides",
            self.guides.len() <= MAX_GUIDES,
            format!("{} guides, the limit is {MAX_GUIDES}", self.guides.len()),
        );
        for (index, guide) in self.guides.iter().enumerate().take(MAX_GUIDES) {
            let HairGuide { root, points, length_scale, pinned_fraction, radius, .. } = guide;
            let square: f32 = root.iter().map(|it| it * it).sum();
            let is_near = |it: &f32| it.abs() <= MAX_PLACE;
            check(
                &format!("hair.guides[{index}]"),
                square.is_finite()
                    && square > 1e-6
                    && (1..=MAX_POINTS).contains(&points.len())
                    && points.iter().flatten().all(is_near)
                    && (0.05..=1.0).contains(length_scale)
                    && (0.0..=1.0).contains(pinned_fraction)
                    && (0.01..=2.0).contains(radius),
                format!(
                    "`root` cannot be 0, `points` has 1 to {MAX_POINTS} points up to {MAX_PLACE} metres away, \
                     `length_scale` goes from 0.05 to 1, `pinned_fraction` from 0 to 1 and `radius` \
                     from 0.01 to 2"
                ),
            );
        }
        check(
            "size",
            size.iter().all(|side| *side <= MAX_SIDE),
            format!("what has hair measures {MAX_SIDE} metres at most"),
        );
        check_color(&format!("{path}.hair.tip_color"), self.tip_color.unwrap_or_default(), found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hair_grows_evenly_everywhere() {
        for count in [128_u32, 20_000] {
            let roots = even_directions(count);
            assert_eq!(roots.len(), count as usize);
            assert!(roots.iter().all(|[x, y, z]| (x * x + y * y + z * z - 1.0).abs() < 1e-3));
            for axis in 0..3 {
                let beyond = roots.iter().filter(|it| it[axis] > 0.0).count() as f32;
                assert!((0.45..0.55).contains(&(beyond / count as f32)));
            }
        }
    }
}
