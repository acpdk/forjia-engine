use std::collections::BTreeMap;

use forja_core::{Body, Quat, Vec3};

use crate::LONGEST_GUESS;

/// Half of a correction is left at most after this many seconds.
const EASED_IN: f32 = 0.07;
/// Nobody sees less than this, in parts of the size of the thing and in radians.
const UNSEEN: f32 = 0.001;
/// Farther than this many times its size, and than it could have gone, a thing did not move: the rules put it in
/// another place, and there it is seen at once.
const SIZES: f32 = 4.0;

type Bodies = BTreeMap<String, Body>;

/// Shows what was guessed wrong going to its place little by little, and not at once.
///
/// It only changes what is seen: the rules know where everything is.
#[derive(Default)]
pub(crate) struct Easing {
    /// How far from its place each thing is still seen, and how turned.
    apart: BTreeMap<String, (Vec3, Quat)>,
}

impl Easing {
    /// The game was `before` and is `now` for the same moment.
    pub(crate) fn correct(&mut self, before: &Bodies, now: &Bodies) {
        let old = std::mem::take(&mut self.apart);
        for (id, body) in now {
            let Some(was) = before.get(id) else { continue };
            let (aside, turned) = old.get(id).copied().unwrap_or_default();
            let aside = was.position + aside - body.position;
            let turned = (turned * was.rotation * body.rotation.inverse()).normalize();
            let speeds = was.velocity.length() + body.velocity.length();
            let reach = speeds * LONGEST_GUESS.as_secs_f32() + body.size.max_element() * SIZES;
            // What is not a number is neither.
            if aside.length() <= reach && is_seen(body, aside, turned) {
                self.apart.insert(id.clone(), (aside, turned));
            }
        }
    }

    /// A tick of `seconds` was played, which left the game as `now`.
    pub(crate) fn pass(&mut self, now: &Bodies, seconds: f32) {
        let left = EASED_IN / (EASED_IN + seconds);
        self.apart.retain(|id, (aside, turned)| {
            *aside *= left;
            *turned = Quat::IDENTITY.lerp(*turned, left);
            now.get(id).is_some_and(|body| is_seen(body, *aside, *turned))
        });
    }

    /// Where to show what is not in its place yet.
    pub(crate) fn places(&self, now: &Bodies) -> BTreeMap<String, (Vec3, Quat)> {
        let place = |(id, (aside, turned)): (&String, &(Vec3, Quat))| {
            let body = now.get(id)?;
            Some((id.clone(), (body.position + *aside, *turned * body.rotation)))
        };
        self.apart.iter().filter_map(place).collect()
    }
}

fn is_seen(body: &Body, aside: Vec3, turned: Quat) -> bool {
    aside.length() > body.size.max_element() * UNSEEN || turned.xyz().length() * 2.0 > UNSEEN
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn at(x: f32) -> Bodies {
        [("one".to_string(), Body { position: Vec3::X * x, ..Body::default() })].into()
    }

    #[test]
    fn what_was_guessed_wrong_slides_to_its_place() {
        let mut easing = Easing::default();
        easing.correct(&at(1.0), &at(0.0));
        assert_eq!(easing.places(&at(0.0))["one"].0.x, 1.0);
        easing.pass(&at(0.5), EASED_IN);
        assert_eq!(easing.places(&at(0.5))["one"].0.x, 1.0, "half of it is left, where it is now");
        // Another correction goes on from what was seen.
        easing.correct(&at(0.5), &at(0.25));
        assert_eq!(easing.places(&at(0.25))["one"].0.x, 1.0);
        (0..100).for_each(|_| easing.pass(&at(0.25), 0.01));
        assert!(easing.places(&at(0.25)).is_empty());
    }

    #[test]
    fn what_the_rules_put_far_away_is_seen_there_at_once() {
        let mut easing = Easing::default();
        easing.correct(&at(50.0), &at(0.0));
        assert!(easing.places(&at(0.0)).is_empty());
        easing.correct(&at(f32::NAN), &at(0.0));
        assert!(easing.places(&at(0.0)).is_empty());
        easing.correct(&at(1.0), &Bodies::new());
        assert!(easing.places(&at(0.0)).is_empty());
    }
}
