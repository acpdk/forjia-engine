use std::collections::BTreeMap;

use forja_schema::{AnimationMoment, Pose, Puppet, PuppetAnimation};
use glam::{Affine2, Mat2, Vec2};

use crate::curve::{Curve, Key};

/// The bones of a puppet and its animations, ready to say where everything is.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    /// How tall the puppet is, in pixels.
    pub height: f32,
    /// Every one after the one it hangs from.
    joints: Vec<Joint>,
    places: BTreeMap<String, usize>,
    /// The drawing of each part when nothing says otherwise.
    drawings: Vec<String>,
    clips: BTreeMap<String, Clip>,
}

#[derive(Clone, Debug, PartialEq)]
struct Joint {
    at: Vec2,
    parent: Option<usize>,
}

/// An animation, by what it changes.
#[derive(Clone, Debug, PartialEq)]
struct Clip {
    ticks: f64,
    turns: Vec<(usize, Curve)>,
    shifts: Vec<(usize, Curve)>,
    scales: Vec<(usize, Curve)>,
    /// For each part that changes, the tick of each new drawing.
    drawings: Vec<(usize, Vec<(f64, String)>)>,
}

/// How far a bone is from its rest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    degrees: f32,
    shift: Vec2,
    scale: Vec2,
}

/// Where the bones of a puppet are at a moment, in its pixels, and what its parts show.
#[derive(Clone, Debug, PartialEq)]
pub struct Bones {
    pub(crate) bones: Vec<Bone>,
    /// The drawing of each part.
    pub drawings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bone {
    pub(crate) at: Vec2,
    radians: f32,
    shift: Vec2,
    scale: Vec2,
    /// Takes a point from where it is at rest to where the bone puts it.
    pub(crate) place: Affine2,
}

impl From<&Puppet> for Skeleton {
    fn from(puppet: &Puppet) -> Self {
        let order = puppet.bones_in_order();
        let places: BTreeMap<String, usize> =
            order.iter().enumerate().map(|(index, name)| ((*name).to_string(), index)).collect();
        let joints = order.iter().filter_map(|name| puppet.bones.get(*name));
        let joints = joints.map(|bone| Joint {
            at: bone.at.into(),
            parent: bone.of.as_ref().and_then(|of| places.get(of)).copied(),
        });
        let parts: Vec<&str> = puppet.parts.iter().map(|part| part.name.as_str()).collect();
        let clips = puppet.animations.iter();
        let clips = clips.map(|(name, it)| (name.clone(), Clip::new(it, &places, &parts)));
        Self {
            height: puppet.height,
            joints: joints.collect(),
            drawings: puppet.parts.iter().map(|part| part.drawing.clone()).collect(),
            clips: clips.collect(),
            places,
        }
    }
}

impl Skeleton {
    /// Which bone of [`Bones`] is called `name`.
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }

    /// Where the joint of each bone is at rest.
    pub(crate) fn rests(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.joints.iter().map(|joint| joint.at)
    }

    /// The names of the bones.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.places.keys().map(String::as_str)
    }

    /// Where `moments`, mixed in order, put the bones, each one then turned the degrees of `turns`.
    /// An animation that is not there leaves the puppet at rest, and so do no moments.
    pub fn pose(&self, moments: &[AnimationMoment<'_>], turns: &BTreeMap<String, f32>) -> Bones {
        let mut changes = vec![Change::NONE; self.joints.len()];
        let mut drawings = self.drawings.clone();
        for moment in moments {
            let clip = self.clips.get(moment.name);
            let over = clip.map(|clip| clip.changes(self.joints.len(), moment));
            let over = over.unwrap_or_else(|| vec![Change::NONE; self.joints.len()]);
            for (under, over) in changes.iter_mut().zip(over) {
                *under = under.mix(&over, moment.weight);
            }
            // A drawing does not mix: the one that is seen most stays.
            if moment.weight >= 0.5 {
                drawings.clone_from(&self.drawings);
                clip.into_iter().for_each(|clip| clip.draw(moment, &mut drawings));
            }
        }
        for (name, degrees) in turns {
            if let Some(change) = self.index_of(name).and_then(|index| changes.get_mut(index)) {
                change.degrees += degrees;
            }
        }
        let mut bones: Vec<Bone> = Vec::with_capacity(self.joints.len());
        for (joint, change) in self.joints.iter().zip(changes) {
            let bone = Bone {
                at: joint.at,
                radians: change.degrees.to_radians(),
                shift: change.shift,
                scale: change.scale,
                place: Affine2::IDENTITY,
            };
            let parent = joint.parent.and_then(|parent| bones.get(parent)).map(|it| it.place);
            let own = bone.part_of_change(1.0);
            bones.push(Bone { place: parent.map_or(own, |it| after(&it, &own)), ..bone });
        }
        Bones { bones, drawings }
    }
}

/// Does `first` and then `second`.
fn after(second: &Affine2, first: &Affine2) -> Affine2 {
    Affine2 {
        matrix2: second.matrix2.mul_mat2(&first.matrix2),
        translation: second.transform_point2(first.translation),
    }
}

impl Bones {
    /// Where the joint of a bone is and the direction in which what was to its right at rest is now.
    pub fn joint(&self, index: usize) -> Option<(Vec2, Vec2)> {
        let bone = self.bones.get(index)?;
        let right = bone.place.matrix2.x_axis;
        Some((bone.place.transform_point2(bone.at), right.normalize_or(Vec2::X)))
    }

    /// The numbers that say where every bone is, to know whether something changed.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        self.bones.iter().flat_map(|bone| bone.place.to_cols_array())
    }
}

impl Bone {
    /// Takes a point as this bone does, seen from the one it hangs from, when only a `share` of its
    /// change is made.
    pub(crate) fn part_of_change(&self, share: f32) -> Affine2 {
        let scale = Vec2::ONE.lerp(self.scale, share);
        let turned = Mat2::from_scale_angle(scale, self.radians * share);
        let at = self.at + self.shift * share - turned.mul_vec2(self.at);
        Affine2::from_mat2_translation(turned, at)
    }
}

impl Change {
    const NONE: Self = Self { degrees: 0.0, shift: Vec2::ZERO, scale: Vec2::ONE };

    fn mix(&self, over: &Self, weight: f32) -> Self {
        // The first moment hides all the rest, to the last bit.
        if weight >= 1.0 {
            return *over;
        }
        Self {
            degrees: self.degrees + (over.degrees - self.degrees) * weight,
            shift: self.shift.lerp(over.shift, weight),
            scale: self.scale.lerp(over.scale, weight),
        }
    }
}

impl Clip {
    fn new(animation: &PuppetAnimation, places: &BTreeMap<String, usize>, parts: &[&str]) -> Self {
        let curves = |values: &dyn Fn(&Pose) -> Vec<(&String, Vec2)>| {
            let mut keys: BTreeMap<usize, Vec<Key>> = BTreeMap::new();
            for pose in &animation.poses {
                for (name, value) in values(pose) {
                    let Some(bone) = places.get(name) else { continue };
                    let key = Key { tick: pose.tick as f32, value, way: pose.way };
                    keys.entry(*bone).or_default().push(key);
                }
            }
            let curves = keys.into_iter().map(|(bone, keys)| (bone, Curve::new(keys)));
            curves.collect::<Vec<_>>()
        };
        let mut drawings: BTreeMap<usize, Vec<(f64, String)>> = BTreeMap::new();
        for pose in &animation.poses {
            for (part, drawing) in &pose.drawing {
                let Some(part) = parts.iter().position(|name| name == part) else { continue };
                drawings.entry(part).or_default().push((pose.tick.into(), drawing.clone()));
            }
        }
        Self {
            ticks: animation.ticks.into(),
            turns: curves(&|pose| {
                pose.turn.iter().map(|(name, it)| (name, Vec2::X * *it)).collect()
            }),
            shifts: curves(&|pose| {
                pose.shift.iter().map(|(name, it)| (name, (*it).into())).collect()
            }),
            scales: curves(&|pose| {
                pose.scale.iter().map(|(name, it)| (name, (*it).into())).collect()
            }),
            drawings: drawings.into_iter().collect(),
        }
    }

    /// The tick of the animation that is seen.
    fn tick(&self, moment: &AnimationMoment<'_>) -> f64 {
        if moment.once || self.ticks <= 0.0 {
            moment.ticks.min(self.ticks)
        } else {
            moment.ticks.rem_euclid(self.ticks)
        }
    }

    fn changes(&self, count: usize, moment: &AnimationMoment<'_>) -> Vec<Change> {
        let tick = self.tick(moment) as f32;
        let length = (!moment.once).then_some(self.ticks as f32);
        let mut changes = vec![Change::NONE; count];
        for (bone, curve) in &self.turns {
            if let Some(change) = changes.get_mut(*bone) {
                change.degrees = curve.at(tick, length).x;
            }
        }
        for (bone, curve) in &self.shifts {
            if let Some(change) = changes.get_mut(*bone) {
                change.shift = curve.at(tick, length);
            }
        }
        for (bone, curve) in &self.scales {
            if let Some(change) = changes.get_mut(*bone) {
                change.scale = curve.at(tick, length);
            }
        }
        changes
    }

    /// Changes the drawings of the parts that it names. Before the first change of an animation that
    /// repeats, the last one of the round before is seen.
    fn draw(&self, moment: &AnimationMoment<'_>, drawings: &mut [String]) {
        let tick = self.tick(moment);
        for (part, changes) in &self.drawings {
            let now = changes.iter().rev().find(|(start, _)| *start <= tick);
            let is_later_round = !moment.once && moment.ticks >= self.ticks;
            let now = now.or_else(|| changes.last().filter(|_| is_later_round));
            if let (Some(drawing), Some((_, now))) = (drawings.get_mut(*part), now) {
                drawing.clone_from(now);
            }
        }
    }
}
