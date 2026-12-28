use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use glam::{Mat4, Quat, Vec3};
use gltf::animation::Property as Target;
use gltf::{Animation, Document, Node, Skin};

use crate::accessor::read_floats;
use crate::curve::{Curve, Property};
use crate::rig::{Bone, Clip, Joint, Pose, Rest, Shape, Track};
use crate::shapes::{MAX_SHAPES, shapes_of, too_many_shapes};
use crate::source::Source;
use crate::{AssetError, MAX_BONES, Rig};

/// Most values of all the animations of a model.
const MAX_KEYS: usize = 4_000_000;
/// Longest name of an animation, the same as the other names of a scene.
const MAX_NAME: usize = 64;

/// The parts of the scene of a file, each after the one it hangs from.
pub(crate) struct Tree<'a> {
    pub(crate) parts: Vec<Part<'a>>,
    /// Place in `parts` of each part of the file.
    by_node: BTreeMap<usize, usize>,
}

pub(crate) struct Part<'a> {
    pub(crate) node: Node<'a>,
    parent: Option<usize>,
    /// Where it rests in the model.
    pub(crate) place: Mat4,
    /// Whether an animation moves it by itself.
    is_animated: bool,
    /// Whether an animation moves it or one it hangs from.
    pub(crate) moves: bool,
}

impl<'a> Tree<'a> {
    pub(crate) fn read(document: &'a Document) -> Result<Self, AssetError> {
        let mut animated = BTreeSet::new();
        for channel in document.animations().flat_map(|it| it.channels()) {
            if channel.target().property() != Target::MorphTargetWeights {
                animated.insert(channel.target().node().index());
            }
        }
        let scene = document.default_scene().or_else(|| document.scenes().next());
        let nodes = scene.iter().flat_map(|scene| scene.nodes());
        let mut waiting: Vec<(Node<'_>, Option<usize>)> = nodes.map(|node| (node, None)).collect();
        let mut parts: Vec<Part<'_>> = Vec::new();
        let mut by_node = BTreeMap::new();
        while let Some((node, parent)) = waiting.pop() {
            // A part belongs to one other at most, so a second visit may never end.
            if by_node.insert(node.index(), parts.len()).is_some() {
                return Err(AssetError::broken("a part is in two places"));
            }
            let above = parent.and_then(|parent| parts.get(parent));
            let own = Mat4::from_cols_array_2d(&node.transform().matrix());
            let place = above.map_or(Mat4::IDENTITY, |it| it.place).mul_mat4(&own);
            let is_animated = animated.contains(&node.index());
            let moves = is_animated || above.is_some_and(|it| it.moves);
            waiting.extend(node.children().map(|child| (child, Some(parts.len()))));
            parts.push(Part { node, parent, place, is_animated, moves });
        }
        Ok(Self { parts, by_node })
    }
}

/// Collects what the triangles follow while they are read.
pub(crate) struct RigBuilder<'a> {
    source: &'a Source,
    tree: &'a Tree<'a>,
    /// Their joints are places in the tree until [`finish`](Self::finish).
    bones: Vec<Bone>,
    by_part: BTreeMap<usize, u16>,
    by_skin: BTreeMap<usize, Vec<u16>>,
    shapes: Vec<Shape>,
    /// Which of the shapes are of each part of the tree.
    shapes_by_part: BTreeMap<usize, Range<usize>>,
}

impl<'a> RigBuilder<'a> {
    pub(crate) fn new(source: &'a Source, tree: &'a Tree<'a>) -> Self {
        let still = Bone { joint: None, to_joint: Mat4::IDENTITY };
        Self {
            source,
            tree,
            bones: vec![still],
            by_part: BTreeMap::new(),
            by_skin: BTreeMap::new(),
            shapes: Vec::new(),
            shapes_by_part: BTreeMap::new(),
        }
    }

    /// Adds the shapes of the part at `index`, and gives the number of the first.
    pub(crate) fn add_shapes(&mut self, index: usize) -> Result<usize, AssetError> {
        let first = self.shapes.len();
        if let Some(part) = self.tree.parts.get(index) {
            self.shapes.extend(shapes_of(&part.node, first)?);
        }
        if self.shapes.len() > MAX_SHAPES {
            return Err(too_many_shapes());
        }
        self.shapes_by_part.insert(index, first..self.shapes.len());
        Ok(first)
    }

    /// The bone that carries everything in the part at `index`.
    pub(crate) fn bone_of_part(&mut self, index: usize) -> Result<u16, AssetError> {
        if let Some(bone) = self.by_part.get(&index) {
            return Ok(*bone);
        }
        let bone = self.add(Bone { joint: Some(index), to_joint: Mat4::IDENTITY })?;
        self.by_part.insert(index, bone);
        Ok(bone)
    }

    /// The bones that a mesh with `skin` names by their order there.
    pub(crate) fn bones_of_skin(&mut self, skin: &Skin<'_>) -> Result<Vec<u16>, AssetError> {
        if let Some(bones) = self.by_skin.get(&skin.index()) {
            return Ok(bones.clone());
        }
        let count = skin.joints().take(MAX_BONES.saturating_add(1)).count();
        if count.saturating_add(self.bones.len()) > MAX_BONES {
            return Err(too_many_bones());
        }
        let to_joints = match skin.inverse_bind_matrices() {
            Some(accessor) => read_floats::<16>(self.source, &accessor, count)?,
            None => vec![Mat4::IDENTITY.to_cols_array(); count],
        };
        let mut bones = Vec::with_capacity(count);
        for (joint, to_joint) in skin.joints().zip(to_joints) {
            let joint = self.tree.by_node.get(&joint.index()).copied();
            let joint = joint.ok_or_else(|| AssetError::broken("a bone is not in its scene"))?;
            let to_joint = Mat4::from_cols_array(&to_joint);
            bones.push(self.add(Bone { joint: Some(joint), to_joint })?);
        }
        self.by_skin.insert(skin.index(), bones.clone());
        Ok(bones)
    }

    /// Whether `bone` turns the model inside out at rest.
    pub(crate) fn is_mirrored(&self, bone: u16) -> bool {
        self.bones.get(usize::from(bone)).is_some_and(|bone| {
            let part = bone.joint.and_then(|joint| self.tree.parts.get(joint));
            let place = part.map_or(Mat4::IDENTITY, |part| part.place);
            place.determinant() * bone.to_joint.determinant() < 0.0
        })
    }

    fn add(&mut self, bone: Bone) -> Result<u16, AssetError> {
        let index = u16::try_from(self.bones.len()).ok();
        let index = index.filter(|index| usize::from(*index) < MAX_BONES);
        self.bones.push(bone);
        index.ok_or_else(too_many_bones)
    }

    /// The bones, what they hang from and the animations; nothing when no triangle can move.
    pub(crate) fn finish(mut self) -> Result<Option<Rig>, AssetError> {
        if self.bones.len() <= 1 && self.shapes.is_empty() {
            return Ok(None);
        }
        let mut is_needed = vec![false; self.tree.parts.len()];
        for bone in &self.bones {
            let mut next = bone.joint;
            while let Some(is_needed) = next.and_then(|index| is_needed.get_mut(index)) {
                if std::mem::replace(is_needed, true) {
                    break;
                }
                next = next.and_then(|index| self.tree.parts.get(index)?.parent);
            }
        }
        let mut joints = Vec::new();
        // Where each part of the tree is among the joints.
        let mut places = BTreeMap::new();
        let needed = self.tree.parts.iter().enumerate().zip(is_needed);
        for ((index, part), _) in needed.filter(|(_, is_needed)| *is_needed) {
            places.insert(index, joints.len());
            let parent = part.parent.and_then(|parent| places.get(&parent)).copied();
            let name = plain_name(part.node.name().unwrap_or_default());
            joints.push(Joint { name, parent, rest: part.rest() });
        }
        if joints.len() > MAX_BONES {
            return Err(too_many_bones());
        }
        for bone in &mut self.bones {
            bone.joint = bone.joint.and_then(|joint| places.get(&joint)).copied();
        }
        let clips = self.read_clips(&places)?;
        Ok(Some(Rig { joints, bones: self.bones, clips, shapes: self.shapes }))
    }

    fn read_clips(
        &self,
        places: &BTreeMap<usize, usize>,
    ) -> Result<BTreeMap<String, Clip>, AssetError> {
        let mut clips = BTreeMap::new();
        let mut keys = 0_usize;
        for animation in self.source.document.animations() {
            let mut clip = Clip::default();
            let mut changed = BTreeSet::new();
            for channel in animation.channels() {
                let property = match channel.target().property() {
                    Target::Translation => Property::Translation,
                    Target::Rotation => Property::Rotation,
                    Target::Scale => Property::Scale,
                    Target::MorphTargetWeights => Property::Weight,
                };
                let part = self.tree.by_node.get(&channel.target().node().index());
                let shapes = part.and_then(|part| self.shapes_by_part.get(part)).cloned();
                let joint = if property == Property::Weight {
                    shapes.clone().filter(|shapes| !shapes.is_empty()).map(|shapes| shapes.start)
                } else {
                    part.and_then(|part| places.get(part)).copied()
                };
                let Some(joint) = joint else { continue };
                if !changed.insert((joint, property)) {
                    return Err(AssetError::broken("an animation moves a part in two ways"));
                }
                keys = keys.saturating_add(Curve::count(&channel));
                if keys > MAX_KEYS {
                    return Err(AssetError::new(
                        format!("the animations have more than {MAX_KEYS} values"),
                        "Export fewer animations, or with fewer keys per second.",
                    ));
                }
                if let Some(shapes) = shapes.filter(|_| property == Property::Weight) {
                    let curves = Curve::read_weights(self.source, &channel, shapes.len())?;
                    for (joint, curve) in shapes.zip(curves) {
                        clip.seconds = clip.seconds.max(curve.seconds());
                        clip.weights.push(Track { joint, curve });
                    }
                    continue;
                }
                let curve = Curve::read(self.source, &channel, property)?;
                clip.seconds = clip.seconds.max(curve.seconds());
                clip.tracks.push(Track { joint, curve });
            }
            if !(clip.tracks.is_empty() && clip.weights.is_empty()) {
                clips.insert(name_of(&animation, &clips), clip);
            }
        }
        Ok(clips)
    }
}

impl Part<'_> {
    fn rest(&self) -> Rest {
        if !self.is_animated {
            return Rest::Fixed(Mat4::from_cols_array_2d(&self.node.transform().matrix()));
        }
        let (translation, rotation, scale) = self.node.transform().decomposed();
        let rotation = Quat::from_array(rotation);
        Rest::Movable(Pose {
            translation: translation.into(),
            rotation: if rotation.length_squared() > 0.0 {
                rotation.normalize()
            } else {
                Quat::IDENTITY
            },
            scale: Vec3::from(scale),
        })
    }
}

/// `name` written as the names of a scene; empty when nothing of it can be.
pub(crate) fn plain_name(name: &str) -> String {
    let mut plain = String::new();
    for character in name.chars() {
        if plain.len() >= MAX_NAME {
            break;
        }
        if character.is_ascii_alphanumeric() || character == '-' {
            plain.push(character.to_ascii_lowercase());
        } else if !plain.is_empty() && !plain.ends_with('_') {
            plain.push('_');
        }
    }
    plain.trim_end_matches('_').to_string()
}

/// The name of an animation written as the names of a scene, and not in `taken`.
fn name_of(animation: &Animation<'_>, taken: &BTreeMap<String, Clip>) -> String {
    let name = plain_name(animation.name().unwrap_or_default());
    let name = if name.is_empty() { "animation" } else { &name };
    if !taken.contains_key(name) {
        return name.to_string();
    }
    let numbered = |number: usize| {
        let end = format!("_{number}");
        let start = name.get(..MAX_NAME.saturating_sub(end.len())).unwrap_or(name);
        format!("{start}{end}")
    };
    let start = animation.index().saturating_add(1);
    (start..).map(numbered).find(|name| !taken.contains_key(name)).unwrap_or_default()
}

fn too_many_bones() -> AssetError {
    AssetError::new(
        format!("the model has more than {MAX_BONES} bones or parts that move"),
        "Export a simpler skeleton; most game characters have fewer than 100 bones.",
    )
}
