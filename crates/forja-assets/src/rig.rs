use std::collections::{BTreeMap, BTreeSet};

use glam::{FloatExt, Mat4, Quat, Vec3};

use crate::Vertex;
use crate::curve::{Curve, Property};

/// Most bones of one model, counting every part that something above it moves.
pub const MAX_BONES: usize = 1_024;

/// What moves a model: its bones, shapes and animations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    /// Every one after the one it hangs from.
    pub(crate) joints: Vec<Joint>,
    /// What the corners of the triangles follow. The first never moves.
    pub(crate) bones: Vec<Bone>,
    pub(crate) clips: BTreeMap<String, Clip>,
    /// The other shapes that its parts may take, in the order of [`Rig::weights`].
    pub(crate) shapes: Vec<Shape>,
}

/// Another shape of one part, such as a smile. Several parts may have one of the same name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) name: String,
    /// How much of it is seen when nothing says otherwise.
    pub(crate) rest: f32,
}

/// A place that others may hang from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Joint {
    /// Written as the names of a scene; empty when the file gives none.
    pub(crate) name: String,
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
    /// How much of each shape is seen. Here [`Track::joint`] is the shape.
    pub(crate) weights: Vec<Track>,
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

    /// Whether something moves it, apart from its shapes.
    pub fn has_bones(&self) -> bool {
        self.bones.len() > 1
    }

    /// How much work a pose is: its bones or what they hang from, whichever is more, and its shapes.
    pub fn size(&self) -> usize {
        self.bones.len().max(self.joints.len()).saturating_add(self.shapes.len())
    }

    /// The names of its shapes, each one once.
    pub fn shapes(&self) -> BTreeSet<&str> {
        self.shapes.iter().map(|shape| shape.name.as_str()).collect()
    }

    /// How much of each shape is seen with `layers`, mixed in order. What `expression` names has the
    /// weight that it says instead.
    pub fn weights(&self, layers: &[Layer<'_>], expression: &BTreeMap<String, f32>) -> Vec<f32> {
        let rest: Vec<f32> = self.shapes.iter().map(|shape| shape.rest).collect();
        let play = |layer: &Layer<'_>| {
            let mut weights = rest.clone();
            let Some(clip) = self.clips.get(layer.animation) else { return weights };
            for track in &clip.weights {
                if let Some(weight) = weights.get_mut(track.joint) {
                    *weight = track.curve.at(clip.moment(layer)).x;
                }
            }
            weights
        };
        let mut layers = layers.iter();
        let mut weights = layers.next().map_or_else(|| rest.clone(), play);
        for layer in layers {
            for (under, over) in weights.iter_mut().zip(play(layer)) {
                *under = under.lerp(over, layer.weight.clamp(0.0, 1.0));
            }
        }
        for (weight, shape) in weights.iter_mut().zip(&self.shapes) {
            if let Some(said) = expression.get(&shape.name) {
                *weight = if said.is_finite() { said.clamp(0.0, 1.0) } else { 0.0 };
            }
        }
        weights
    }

    /// Memory its animations take.
    pub fn animation_bytes(&self) -> usize {
        let tracks = self.clips.values().flat_map(|clip| clip.tracks.iter().chain(&clip.weights));
        tracks.map(|track| track.curve.bytes()).fold(0, usize::saturating_add)
    }

    /// The names of what can move it, such as `head`, each one once.
    pub fn bone_names(&self) -> BTreeSet<&str> {
        let names = self.joints.iter().map(|joint| joint.name.as_str());
        names.filter(|name| !name.is_empty()).collect()
    }

    /// What takes something from where it is beside the bone called `name` at rest to where `layers`
    /// put it. Nothing without a bone of that name.
    pub fn carry(&self, name: &str, layers: &[Layer<'_>]) -> Option<Mat4> {
        let index = self.joints.iter().position(|joint| joint.name == name)?;
        let place = |layers| self.places(layers).get(index).copied();
        let rest = place(&[])?;
        // A bone without size has no place to come back to.
        (rest.determinant() != 0.0).then(|| Some(place(layers)?.mul_mat4(&rest.inverse())))?
    }

    /// What moves the corners of each bone from where the file has them to where `layers`, mixed
    /// in order, put them. Without layers the model is at rest.
    pub fn pose(&self, layers: &[Layer<'_>]) -> Vec<Mat4> {
        let places = self.places(layers);
        let place = |bone: &Bone| {
            let joint = bone.joint.and_then(|joint| places.get(joint));
            joint.map_or(bone.to_joint, |joint| joint.mul_mat4(&bone.to_joint))
        };
        self.bones.iter().map(place).collect()
    }

    /// Where `layers` put each joint.
    fn places(&self, layers: &[Layer<'_>]) -> Vec<Mat4> {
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
        places
    }

    /// Every joint that can move, as `layer` alone puts it.
    fn play(&self, layer: &Layer<'_>, rest: &[Option<Pose>]) -> Vec<Option<Pose>> {
        let mut poses = rest.to_vec();
        let Some(clip) = self.clips.get(layer.animation) else { return poses };
        let seconds = clip.moment(layer);
        for track in &clip.tracks {
            let Some(Some(pose)) = poses.get_mut(track.joint) else { continue };
            let value = track.curve.at(seconds);
            match track.curve.property {
                Property::Translation => pose.translation = value.truncate(),
                Property::Rotation => pose.rotation = Quat::from_vec4(value),
                Property::Scale => pose.scale = value.truncate(),
                Property::Weight => {}
            }
        }
        poses
    }
}

impl Clip {
    /// The second of it that `layer` shows.
    fn moment(&self, layer: &Layer<'_>) -> f32 {
        let end = f64::from(self.seconds);
        let is_over = layer.seconds > end;
        if is_over && layer.repeats && end > 0.0 {
            layer.seconds.rem_euclid(end) as f32
        } else {
            layer.seconds.min(end) as f32
        }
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

/// What `bones`, from [`Rig::pose`], do to a corner.
#[allow(clippy::arithmetic_side_effects, reason = "these are matrices of numbers with a point")]
pub fn corner_move(vertex: &Vertex, bones: &[Mat4]) -> Mat4 {
    let influences = vertex.bones.into_iter().zip(vertex.weights);
    influences.filter(|(_, weight)| *weight > 0).fold(Mat4::ZERO, |sum, (bone, weight)| {
        let bone = bones.get(usize::from(bone)).copied().unwrap_or_default();
        sum + bone * (f32::from(weight) / f32::from(u16::MAX))
    })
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
