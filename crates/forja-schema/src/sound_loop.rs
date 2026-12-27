use serde::Serialize;

/// A sound that lasts and changes with the game, such as an engine. It is heard while the rules
/// keep giving it, and fades out quickly when they stop.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SoundLoop {
    /// Its name in `loops` of the sounds file.
    pub sound: &'static str,
    /// The entity that makes it, which gives its place. Each entity has its own, and only the
    /// first of two with the same name counts. Without such an entity in the world it comes from the
    /// centre.
    pub entity: String,
    /// How strong it is: 1 is as recorded, 0 is silent.
    pub strength: f32,
    /// What its layers are chosen by, such as the turns of an engine per minute. It is heard as
    /// recorded where it equals `at` of a layer, and twice as fast and high at the double.
    pub value: f32,
}
