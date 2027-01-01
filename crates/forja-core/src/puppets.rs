use std::collections::BTreeMap;

use forja_puppets::{Bones, Skeleton, Stand};
use forja_schema::Scene;
use serde::Serialize;

use crate::world::Body;
use crate::{Vec3, World};

/// The puppets of the scene, ready to say where their bones are.
#[derive(Clone, Debug, Default)]
pub(crate) struct Puppets(BTreeMap<String, Skeleton>);

/// Where a bone of a puppet is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct BonePlace {
    /// Its joint, in metres.
    pub position: Vec3,
    /// Where what was to its right with the puppet at rest looks now, with a length of 1. With a
    /// `flipped` puppet at rest, that is the left.
    pub right: Vec3,
}

impl From<&Scene> for Puppets {
    fn from(scene: &Scene) -> Self {
        let puppets = scene.puppets.iter();
        Self(puppets.map(|(name, puppet)| (name.clone(), Skeleton::from(puppet))).collect())
    }
}

impl Puppets {
    /// The puppet that `body` shows, as it is at `tick`, and what takes it to the level.
    fn pose(&self, body: &Body, tick: u64) -> Option<(&Skeleton, Bones, Stand)> {
        let actor = body.puppet.as_ref()?;
        let skeleton = self.0.get(&actor.name)?;
        let moments = body.animation.as_ref().map(|it| it.moments(tick)).unwrap_or_default();
        let bones = skeleton.pose(&moments, &actor.turn);
        let place = (body.position, body.rotation, body.size);
        Some((skeleton, bones, Stand::new(place, skeleton.height, actor.flipped)))
    }
}

fn place_of(bones: &Bones, stand: &Stand, index: usize) -> Option<BonePlace> {
    let (joint, right) = bones.joint(index)?;
    let right = stand.turn(right).normalize_or(Vec3::X);
    Some(BonePlace { position: stand.place(joint), right })
}

impl<S: Serialize> World<S> {
    /// Where the bone `bone` of the puppet of the entity `id` is in this tick, exactly as it is drawn:
    /// for the tip of a sword, or to put something in a hand. Nothing without that bone.
    pub fn bone(&self, id: &str, bone: &str) -> Option<BonePlace> {
        let (skeleton, bones, stand) = self.puppets.pose(self.bodies.get(id)?, self.tick())?;
        place_of(&bones, &stand, skeleton.index_of(bone)?)
    }

    /// Where every bone of the puppet of `id` is, by name. Nothing for an entity without one.
    pub fn bones(&self, id: &str) -> BTreeMap<&str, BonePlace> {
        let posed = self.bodies.get(id).and_then(|body| self.puppets.pose(body, self.tick()));
        let Some((skeleton, bones, stand)) = posed else { return BTreeMap::new() };
        let place = |name| Some((name, place_of(&bones, &stand, skeleton.index_of(name)?)?));
        skeleton.names().filter_map(place).collect()
    }
}
