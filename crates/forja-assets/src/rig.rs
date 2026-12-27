use std::collections::BTreeMap;

use glam::{Mat4, Quat, Vec3};

use crate::Vertex;
use crate::curve::{Curve, Property};

/// Most bones of one model, counting every part that something above it moves.
pub const MAX_BONES: usize = 1_024;

/// What moves a model: its bones and animations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    /// Every one after the one it hangs from.
    pub(crate) joints: Vec<Joint>,
    /// What the corners of the triangles follow. The first never moves.
    pub(crate) bones: Vec<Bone>,
    pub(crate) clips: BTreeMap<String, Clip>,
}

/// A place that others may hang from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Joint {
    pub(crate) parent: Option<usize>,
    /// Where it rests, seen from its parent.
    pub(crate) rest: Rest,
}

/// Where a joint is when no animation says otherwise.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Rest {
    /// No animation moves it.
    Fixed(Mat4),
    Movable(Pose),
}

/// A joint and what takes a corner of the file to it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bone {
    /// Nothing for one that never moves.
    pub(crate) joint: Option<usize>,
    pub(crate) to_joint: Mat4,
}

/// One animation.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Clip {
    pub(crate) seconds: f32,
    pub(crate) tracks: Vec<Track>,
}

/// How one property of a joint changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub(crate) joint: usize,
    pub(crate) curve: Curve,
}

/// Where a joint is, seen from its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub(crate) translation: Vec3,
    pub(crate) rotation: Quat,
    pub(crate) scale: Vec3,
}

/// An animation at one moment, to mix with others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer<'a> {
    /// Its name in [`Rig::animations`]. One that is not there leaves the model at rest.
    pub animation: &'a str,
    /// Time since it started. Before 0 it shows its start.
    pub seconds: f64,
    /// Whether it starts again when it ends, instead of staying at its end.
    pub repeats: bool,
    /// How much of it is seen over the layers before: 0 is nothing and 1 hides them. The first
    /// layer has nothing before, so its weight does not count.
    pub weight: f32,
}

impl Rig {
    /// The name of each animation and how many seconds it lasts.
    pub fn animations(&self) -> impl Iterator<Item = (&str, f32)> {
        self.clips.iter().map(|(name, clip)| (name.as_str(), clip.seconds))
    }

    /// Whether there is an animation called `name`.
    pub fn has_animation(&self, name: &str) -> bool {
        self.clips.contains_key(name)
    }

    /// How many matrices [`pose`](Self::pose) gives.
    pub fn bones(&self) -> usize {
        self.bones.len()
    }

    /// How much work a pose is: its bones or what they hang from, whichever is more.
    pub fn size(&self) -> usize {
        self.bones.len().max(self.joints.len())
    }

    /// Memory its animations take.
    pub fn animation_bytes(&self) -> usize {
        let tracks = self.clips.values().flat_map(|clip| &clip.tracks);
        tracks.map(|track| track.curve.bytes()).fold(0, usize::saturating_add)
    }

    /// What moves the corners of each bone from where the file has them to where `layers`, mixed
    /// in order, put them. Without layers the model is at rest.
    pub fn pose(&self, layers: &[Layer<'_>]) -> Vec<Mat4> {
        let rest: Vec<Option<Pose>> = self.joints.iter().map(|joint| joint.rest.pose()).collect();
        let mut layers = layers.iter();
        let mut poses = layers.next().map_or_else(|| rest.clone(), |it| self.play(it, &rest));
        for layer in layers {
            for (under, over) in poses.iter_mut().zip(self.play(layer, &rest)) {
                if let (Some(under), Some(over)) = (under, over) {
                    *under = under.mix(&over, layer.weight.clamp(0.0, 1.0));
                }
            }
        }
        let mut places: Vec<Mat4> = Vec::with_capacity(self.joints.len());
        for (joint, pose) in self.joints.iter().zip(&poses) {
            let own = match (&joint.rest, pose) {
                (Rest::Fixed(place), _) => *place,
                (Rest::Movable(_), Some(pose)) => pose.matrix(),
                (Rest::Movable(rest), None) => rest.matrix(),
            };
            let parent = joint.parent.and_then(|parent| places.get(parent));
            places.push(parent.map_or(own, |parent| parent.mul_mat4(&own)));
        }
        let place = |bone: &Bone| {
            let joint = bone.joint.and_then(|joint| places.get(joint));
            joint.map_or(bone.to_joint, |joint| joint.mul_mat4(&bone.to_joint))
        };
        self.bones.iter().map(place).collect()
    }

    /// Every joint that can move, as `layer` alone puts it.
    fn play(&self, layer: &Layer<'_>, rest: &[Option<Pose>]) -> Vec<Option<Pose>> {
        let mut poses = rest.to_vec();
        let Some(clip) = self.clips.get(layer.animation) else { return poses };
        let end = f64::from(clip.seconds);
        let is_over = layer.seconds > end;
        let seconds = if is_over && layer.repeats && end > 0.0 {
            layer.seconds.rem_euclid(end)
        } else {
            layer.seconds.min(end)
        };
        for track in &clip.tracks {
            let Some(Some(pose)) = poses.get_mut(track.joint) else { continue };
            let value = track.curve.at(seconds as f32);
            match track.curve.property {
                Property::Translation => pose.translation = value.truncate(),
                Property::Rotation => pose.rotation = Quat::from_vec4(value),
                Property::Scale => pose.scale = value.truncate(),
            }
        }
        poses
    }
}

impl Rest {
    fn pose(&self) -> Option<Pose> {
        match self {
            Self::Fixed(_) => None,
            Self::Movable(pose) => Some(*pose),
        }
    }
}

impl Pose {
    fn mix(&self, over: &Self, weight: f32) -> Self {
        Self {
            translation: self.translation.lerp(over.translation, weight),
            rotation: self.rotation.slerp(over.rotation, weight),
            scale: self.scale.lerp(over.scale, weight),
        }
    }

    pub(crate) fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// Where `bones`, from [`Rig::pose`], put a corner.
pub(crate) fn place_corner(vertex: &Vertex, bones: &[Mat4]) -> Vec3 {
    let influences = vertex.bones.into_iter().zip(vertex.weights);
    influences.filter(|(_, weight)| *weight > 0).fold(Vec3::ZERO, |sum, (bone, weight)| {
        let bone = bones.get(usize::from(bone)).copied().unwrap_or_default();
        let share = f32::from(weight) / f32::from(u16::MAX);
        sum + bone.transform_point3(vertex.position) * share
    })
}
