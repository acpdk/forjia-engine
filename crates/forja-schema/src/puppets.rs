use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{check_color, check_name};
use crate::shape::only_a_name;
use crate::sprites::{MAX_ANIMATIONS, check_animation, check_sheet};
use crate::unique::unique_names;
use crate::{Diagnostic, Scene, Sheet};

/// Most puppets of one scene.
pub const MAX_PUPPETS: usize = 64;
/// Most bones of one puppet.
pub const MAX_PUPPET_BONES: usize = 64;
/// Most parts of one puppet.
pub const MAX_PARTS: usize = 64;
/// Most bones that bend one part.
pub const MAX_PART_BONES: usize = 8;
/// Most poses of one animation.
pub const MAX_POSES: usize = 256;
/// Furthest from the feet that something of a puppet is, in pixels, and its largest height.
const MAX_PIXELS: f32 = 16_384.0;
/// Furthest a bone turns, in degrees.
const MAX_TURN: f32 = 3_600.0;
/// Largest and smallest scale of a bone or a part.
const SCALES: std::ops::RangeInclusive<f32> = 0.01..=100.0;
/// Longest animation, in ticks.
const MAX_ANIMATION_TICKS: u32 = 1_000_000;

/// A drawn character that moves with bones: drawings that hang from them, turn and bend.
///
/// Everything is in pixels of its drawings, from the middle of its feet: x to the right and y up.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Puppet {
    /// Name of the sheet with its drawings, from `sheets`. Each drawing is an animation of it.
    pub sheet: String,
    /// How tall it is, in pixels. It takes the height of `size` of the entity, with its feet at the
    /// bottom of the box, whatever the width of `size`.
    #[schemars(range(min = 1, max = MAX_PIXELS))]
    pub height: f32,
    /// The bones, by name.
    #[serde(deserialize_with = "unique_names")]
    #[schemars(extend("minProperties" = 1, "maxProperties" = MAX_PUPPET_BONES))]
    pub bones: BTreeMap<String, PuppetBone>,
    /// The drawings, from the one behind to the one in front.
    #[schemars(length(min = 1, max = MAX_PARTS))]
    pub parts: Vec<Part>,
    /// What it can do, by name. The `animation` of the entity says which one it plays; without it
    /// the puppet is as `bones` and `parts` say.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_ANIMATIONS))]
    pub animations: BTreeMap<String, PuppetAnimation>,
}

/// A place that turns, with the bones and the parts that hang from it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PuppetBone {
    /// The joint around which it turns, such as the shoulder of an arm, with the puppet at rest. It
    /// is measured from the feet, not from the bone it hangs from.
    pub at: [f32; 2],
    /// Name of the bone it hangs from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

/// A drawing of a puppet.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// Its name. Several parts may show the same drawing.
    #[schemars(regex(pattern = r"^[a-z0-9_-]{1,64}$"))]
    pub name: String,
    /// Name of the animation of the sheet that it shows.
    pub drawing: String,
    /// Where the middle of its cell is with the puppet at rest, from the feet.
    pub at: [f32; 2],
    /// Degrees it is turned at rest around its middle, counter-clockwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = -MAX_TURN, max = MAX_TURN))]
    pub turn: f32,
    /// Times its size, across and up.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    #[schemars(inner(range(min = *SCALES.start(), max = *SCALES.end())))]
    pub scale: [f32; 2],
    /// Multiplies its colours, such as `[0.6, 0.6, 0.7]` for the arm behind.
    #[serde(default = "white", skip_serializing_if = "is_white")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// The bones that move it. With several, each one hanging from the one before, the drawing bends
    /// at their joints: `["arm", "forearm"]` bends at the elbow.
    #[schemars(length(min = 1, max = MAX_PART_BONES))]
    pub bones: Vec<String>,
    /// Pixels to each side of a joint along which it bends: few make a sharp elbow and many a tail.
    /// Without it, three quarters of its narrow side, or less if the joints are nearer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = MAX_PIXELS))]
    pub bend: Option<f32>,
}

/// Something that a puppet does: a few poses, and the engine finds what goes between.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PuppetAnimation {
    /// How long it lasts. After the last pose it goes back to the first one, which it reaches when it
    /// starts again. When it plays `once` it stays in the last one.
    #[schemars(range(min = 1, max = MAX_ANIMATION_TICKS))]
    pub ticks: u32,
    /// The poses, in the order of their `tick`.
    #[schemars(length(min = 1, max = MAX_POSES))]
    pub poses: Vec<Pose>,
}

/// How a puppet is at one tick of an animation. A bone that it does not name goes on from the pose
/// before to the pose after that name it; one that no pose names is at rest.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    /// The tick of the animation, from 0 to its `ticks`.
    #[schemars(range(min = 0, max = MAX_ANIMATION_TICKS))]
    pub tick: u32,
    /// Degrees that each bone is turned from its rest, counter-clockwise. What hangs from it turns
    /// too.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub turn: BTreeMap<String, f32>,
    /// Pixels that each bone is moved from its rest, right and up as the bone it hangs from is turned.
    #[serde(
        default,
        rename = "move",
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub shift: BTreeMap<String, [f32; 2]>,
    /// Times its size that each bone is, across and up, with all that hangs from it.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub scale: BTreeMap<String, [f32; 2]>,
    /// The drawing that some parts show from this pose on, such as `{"eyes": "eyes_closed"}`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub drawing: BTreeMap<String, String>,
    /// How the bones that it names go on to their next pose.
    #[serde(default, deserialize_with = "only_a_name", skip_serializing_if = "Way::is_smooth")]
    pub way: Way,
}

/// How a bone goes from one pose to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Starts and stops little by little, and never goes beyond what the poses say.
    #[default]
    Smooth,
    /// Always at the same speed, such as a wheel.
    Straight,
    /// Stays, and changes at once.
    Hold,
}

/// The puppet that an entity shows.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    /// Name of the puppet, from `puppets`.
    pub name: String,
    /// Whether left and right change places, to look to the other side.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flipped: bool,
    /// Degrees that some bones turn besides what the animation says, such as `{"head": 20}`. The rules
    /// may change them in every tick, to aim or to look at something.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_PUPPET_BONES))]
    pub turn: BTreeMap<String, f32>,
}

fn whole() -> [f32; 2] {
    [1.0; 2]
}

fn is_whole(scale: &[f32; 2]) -> bool {
    *scale == whole()
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

fn is_white(color: &[f32; 3]) -> bool {
    *color == white()
}

fn is_zero(turn: &f32) -> bool {
    *turn == 0.0
}

impl Way {
    fn is_smooth(&self) -> bool {
        *self == Self::Smooth
    }
}

impl Puppet {
    /// The names of its bones, each one after the one it hangs from. Leaves out those in a circle.
    pub fn bones_in_order(&self) -> Vec<&str> {
        let mut order: Vec<&str> = Vec::with_capacity(self.bones.len());
        loop {
            let is_next = |(name, bone): &(&String, &PuppetBone)| {
                let has_place = |of: &String| order.contains(&of.as_str());
                !order.contains(&name.as_str()) && bone.of.as_ref().is_none_or(has_place)
            };
            let next: Vec<&str> =
                self.bones.iter().filter(is_next).map(|(name, _)| name.as_str()).collect();
            if next.is_empty() {
                return order;
            }
            order.extend(next);
        }
    }

    fn validate(&self, path: &str, sheets: &BTreeMap<String, Sheet>, found: &mut Vec<Diagnostic>) {
        check_sheet(path, sheets, &self.sheet, found);
        check_number(&format!("{path}.height"), self.height, 1.0..=MAX_PIXELS, found);
        let counts = [
            ("bones", self.bones.len(), 1, MAX_PUPPET_BONES),
            ("parts", self.parts.len(), 1, MAX_PARTS),
            ("animations", self.animations.len(), 0, MAX_ANIMATIONS),
        ];
        let before = found.len();
        for (name, count, least, most) in counts {
            check_count(&format!("{path}.{name}"), count, least..=most, found);
        }
        if found.len() > before {
            return;
        }
        self.check_bones(&format!("{path}.bones"), found);
        let mut names = BTreeSet::new();
        for (index, part) in self.parts.iter().enumerate() {
            let at = format!("{path}.parts[{index}]");
            if !names.insert(&part.name) {
                found.push(Diagnostic::new(
                    "duplicate_part",
                    format!("{at}.name"),
                    format!("`{}` is already the name of another part", part.name),
                    "Give each part its own name; several may show the same `drawing`.",
                ));
            }
            self.check_part(&at, part, sheets, found);
        }
        for (name, animation) in &self.animations {
            check_name(&format!("{path}.animations"), name, found);
            self.check_poses(&format!("{path}.animations.{name}"), animation, sheets, found);
        }
    }

    fn check_bones(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let before = found.len();
        for (name, bone) in &self.bones {
            check_name(path, name, found);
            check_place(&format!("{path}.{name}.at"), bone.at, found);
            if let Some(of) = &bone.of {
                self.check_bone(&format!("{path}.{name}.of"), of, found);
            }
        }
        if found.len() > before {
            return;
        }
        let order = self.bones_in_order();
        if let Some(name) = self.bones.keys().find(|name| !order.contains(&name.as_str())) {
            found.push(Diagnostic::new(
                "bones_in_a_circle",
                format!("{path}.{name}.of"),
                format!("`{name}` hangs from itself, through the bones it hangs from"),
                "Remove `of` from the bone that carries the others, such as the hip.",
            ));
        }
    }

    /// Checks that there is a bone called `name`.
    fn check_bone(&self, path: &str, name: &str, found: &mut Vec<Diagnostic>) {
        if !self.bones.contains_key(name) {
            found.push(Diagnostic::new(
                "unknown_bone",
                path,
                format!("the puppet has no bone `{name}`"),
                format!("Add it to `bones`, or use one of: {}.", list(self.bones.keys())),
            ));
        }
    }

    fn check_part(
        &self,
        path: &str,
        part: &Part,
        sheets: &BTreeMap<String, Sheet>,
        found: &mut Vec<Diagnostic>,
    ) {
        check_name(&format!("{path}.name"), &part.name, found);
        check_animation(&format!("{path}.drawing"), sheets, &self.sheet, &part.drawing, found);
        check_place(&format!("{path}.at"), part.at, found);
        check_number(&format!("{path}.turn"), part.turn, -MAX_TURN..=MAX_TURN, found);
        for scale in part.scale {
            check_number(&format!("{path}.scale"), scale, SCALES, found);
        }
        check_color(&format!("{path}.color"), part.color, found);
        if let Some(bend) = part.bend {
            check_number(&format!("{path}.bend"), bend, 1.0..=MAX_PIXELS, found);
        }
        let at = format!("{path}.bones");
        check_count(&at, part.bones.len(), 1..=MAX_PART_BONES, found);
        for name in &part.bones {
            self.check_bone(&at, name, found);
        }
        for pair in part.bones.windows(2) {
            let [upper, lower] = pair else { continue };
            let bone = self.bones.get(lower).filter(|_| self.bones.contains_key(upper));
            if bone.is_some_and(|bone| bone.of.as_ref() != Some(upper)) {
                found.push(Diagnostic::new(
                    "bones_not_in_a_row",
                    &at,
                    format!("`{lower}` does not hang from `{upper}`"),
                    "List each bone after the one in its `of`, such as [\"arm\", \"forearm\"].",
                ));
            }
        }
    }

    fn check_poses(
        &self,
        path: &str,
        animation: &PuppetAnimation,
        sheets: &BTreeMap<String, Sheet>,
        found: &mut Vec<Diagnostic>,
    ) {
        if !(1..=MAX_ANIMATION_TICKS).contains(&animation.ticks) {
            found.push(Diagnostic::new(
                "bad_animation",
                format!("{path}.ticks"),
                format!("{} is outside 1 to {MAX_ANIMATION_TICKS}", animation.ticks),
                "Use how long it lasts; 120 is a second at 120 ticks per second.",
            ));
        }
        check_count(&format!("{path}.poses"), animation.poses.len(), 1..=MAX_POSES, found);
        let mut last = None;
        for (index, pose) in animation.poses.iter().take(MAX_POSES).enumerate() {
            let at = format!("{path}.poses[{index}]");
            if last.is_some_and(|last| pose.tick <= last) || pose.tick > animation.ticks {
                found.push(Diagnostic::new(
                    "bad_pose_tick",
                    format!("{at}.tick"),
                    format!(
                        "{} is not after the pose before, or is after the {} ticks of the animation",
                        pose.tick, animation.ticks
                    ),
                    "Write the poses in order, each with a later `tick`, up to `ticks`.",
                ));
            }
            last = Some(pose.tick);
            self.check_pose(&at, pose, sheets, found);
        }
    }

    fn check_pose(
        &self,
        path: &str,
        pose: &Pose,
        sheets: &BTreeMap<String, Sheet>,
        found: &mut Vec<Diagnostic>,
    ) {
        self.check_turns(&format!("{path}.turn"), &pose.turn, found);
        for (name, shift) in &pose.shift {
            let at = format!("{path}.move");
            self.check_bone(&at, name, found);
            check_place(&format!("{at}.{name}"), *shift, found);
        }
        for (name, scale) in &pose.scale {
            let at = format!("{path}.scale");
            self.check_bone(&at, name, found);
            for scale in scale {
                check_number(&format!("{at}.{name}"), *scale, SCALES, found);
            }
        }
        for (part, drawing) in &pose.drawing {
            let at = format!("{path}.drawing");
            if !self.parts.iter().any(|it| it.name == *part) {
                found.push(Diagnostic::new(
                    "unknown_part",
                    &at,
                    format!("the puppet has no part `{part}`"),
                    format!("Use one of: {}.", list(self.parts.iter().map(|part| &part.name))),
                ));
            }
            check_animation(&format!("{at}.{part}"), sheets, &self.sheet, drawing, found);
        }
    }

    fn check_turns(&self, path: &str, turns: &BTreeMap<String, f32>, found: &mut Vec<Diagnostic>) {
        for (name, turn) in turns {
            self.check_bone(path, name, found);
            check_number(&format!("{path}.{name}"), *turn, -MAX_TURN..=MAX_TURN, found);
        }
    }
}

impl Scene {
    pub(crate) fn check_puppets(&self, found: &mut Vec<Diagnostic>) {
        check_count("puppets", self.puppets.len(), 0..=MAX_PUPPETS, found);
        for (name, puppet) in self.puppets.iter().take(MAX_PUPPETS) {
            check_name("puppets", name, found);
            puppet.validate(&format!("puppets.{name}"), &self.sheets, found);
        }
    }

    pub(crate) fn check_actors(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(actor) = &entity.puppet else { continue };
            let path = format!("entities[{index}]");
            let Some(puppet) = self.puppets.get(&actor.name) else {
                found.push(Diagnostic::new(
                    "unknown_puppet",
                    format!("{path}.puppet.name"),
                    format!("`puppets` has no `{}`", actor.name),
                    "Add it to `puppets`, or use a name from there.",
                ));
                continue;
            };
            puppet.check_turns(&format!("{path}.puppet.turn"), &actor.turn, found);
            let animation = entity.animation.as_ref().map(|it| &it.name);
            if let Some(name) = animation.filter(|it| !puppet.animations.contains_key(*it)) {
                found.push(Diagnostic::new(
                    "unknown_animation",
                    format!("{path}.animation.name"),
                    format!("the puppet `{}` has no animation `{name}`", actor.name),
                    match puppet.animations.len() {
                        0 => "Add it to `animations` of the puppet.".to_string(),
                        _ => format!("Use one of: {}.", list(puppet.animations.keys())),
                    },
                ));
            }
        }
    }
}

fn list<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names.map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}

fn check_count(
    path: &str,
    count: usize,
    limits: std::ops::RangeInclusive<usize>,
    found: &mut Vec<Diagnostic>,
) {
    if !limits.contains(&count) {
        found.push(Diagnostic::new(
            "bad_puppet",
            path,
            format!("it has {count}, outside {} to {}", limits.start(), limits.end()),
            "Write at least the least, and split what has too many.",
        ));
    }
}

fn check_place(path: &str, place: [f32; 2], found: &mut Vec<Diagnostic>) {
    if place.iter().any(|it| !(-MAX_PIXELS..=MAX_PIXELS).contains(it)) {
        found.push(Diagnostic::new(
            "bad_puppet",
            path,
            format!("each number must be between -{MAX_PIXELS} and {MAX_PIXELS}"),
            "Use pixels of the drawings, right and up.",
        ));
    }
}

fn check_number(
    path: &str,
    number: f32,
    limits: std::ops::RangeInclusive<f32>,
    found: &mut Vec<Diagnostic>,
) {
    if !limits.contains(&number) {
        found.push(Diagnostic::new(
            "bad_puppet",
            path,
            format!("{number} is outside {} to {}", limits.start(), limits.end()),
            "Use a number between them: pixels for lengths, degrees for turns, times for scales.",
        ));
    }
}
