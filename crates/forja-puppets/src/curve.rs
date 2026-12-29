use forja_schema::Way;
use glam::Vec2;

/// How one property of a bone changes during an animation.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Curve {
    /// In the order of their ticks. There is one at least.
    keys: Vec<Key>,
}

/// What a pose says of the bone. A turn only uses the first number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Key {
    pub(crate) tick: f32,
    pub(crate) value: Vec2,
    pub(crate) way: Way,
}

impl Curve {
    pub(crate) fn new(keys: Vec<Key>) -> Self {
        Self { keys }
    }

    /// The value at `tick`. With the `length` of an animation that repeats, the first key comes again
    /// after the last one.
    pub(crate) fn at(&self, tick: f32, length: Option<f32>) -> Vec2 {
        let next = self.keys.partition_point(|key| key.tick <= tick);
        let key = |steps: isize| self.key(next, steps, length);
        let (Some(from), Some(to)) = (key(-1), key(0)) else {
            return key(-1).or_else(|| key(0)).map(|key| key.value).unwrap_or_default();
        };
        let gap = to.tick - from.tick;
        if gap <= 0.0 {
            return from.value;
        }
        let share = ((tick - from.tick) / gap).clamp(0.0, 1.0);
        match from.way {
            Way::Hold => from.value,
            Way::Straight => from.value.lerp(to.value, share),
            Way::Smooth => {
                let slope = |from: Option<Key>, to: Option<Key>| {
                    let (from, to) = (from?, to?);
                    let gap = to.tick - from.tick;
                    (gap > 0.0).then(|| (to.value - from.value) / gap)
                };
                let here = slope(Some(from), Some(to));
                let start = speed(slope(key(-2), Some(from)), here) * gap;
                let end = speed(here, slope(Some(to), key(1))) * gap;
                let (square, cube) = (share * share, share * share * share);
                let rise = 3.0 * square - 2.0 * cube;
                from.value.lerp(to.value, rise)
                    + start * (cube - 2.0 * square + share)
                    + end * (cube - square)
            }
        }
    }

    /// The key that is `steps` after the one at `next`, in other rounds of the animation too.
    fn key(&self, next: usize, steps: isize, length: Option<f32>) -> Option<Key> {
        let index = isize::try_from(next).ok()?.checked_add(steps)?;
        let count = isize::try_from(self.keys.len()).ok()?;
        let round = index.checked_div_euclid(count)?;
        let place = usize::try_from(index.checked_rem_euclid(count)?).ok()?;
        let key = *self.keys.get(place)?;
        if round == 0 {
            return Some(key);
        }
        Some(Key { tick: key.tick + round as f32 * length?, ..key })
    }
}

/// The speed at a key between two slopes: none where the value turns back, so that it never goes
/// beyond what the keys say, and near the smaller one elsewhere.
fn speed(before: Option<Vec2>, after: Option<Vec2>) -> Vec2 {
    let (Some(before), Some(after)) = (before, after) else { return Vec2::ZERO };
    let one = |a: f32, b: f32| if a * b > 0.0 { 2.0 * a * b / (a + b) } else { 0.0 };
    Vec2::new(one(before.x, after.x), one(before.y, after.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(keys: &[(f32, f32)], way: Way) -> Curve {
        let key = |(tick, value): &(f32, f32)| Key { tick: *tick, value: Vec2::splat(*value), way };
        Curve::new(keys.iter().map(key).collect())
    }

    #[test]
    fn goes_through_every_key_and_never_beyond_them() {
        let keys = [(0.0, 0.0), (10.0, 30.0), (20.0, 32.0), (35.0, -8.0)];
        for way in [Way::Smooth, Way::Straight, Way::Hold] {
            let curve = curve(&keys, way);
            for (tick, value) in keys {
                assert_eq!(curve.at(tick, None).x, value, "{way:?}");
                assert!((curve.at(tick, Some(40.0)).x - value).abs() < 1e-4);
            }
            for step in 0..400_i16 {
                let value = curve.at(f32::from(step) / 10.0, Some(40.0)).x;
                assert!((-8.0..=32.0).contains(&value), "{way:?} {step} {value}");
            }
        }
    }

    #[test]
    fn repeats_without_a_jump_in_its_place_or_its_speed() {
        let curve = curve(&[(5.0, 0.0), (15.0, 10.0), (25.0, 20.0), (35.0, 10.0)], Way::Smooth);
        let at = |tick: f32| curve.at(tick.rem_euclid(40.0), Some(40.0)).x;
        assert!((at(39.99) - at(0.0)).abs() < 0.02);
        for step in 0..=400_i16 {
            let tick = f32::from(step) / 10.0;
            let speeds = [at(tick) - at(tick - 0.1), at(tick + 0.1) - at(tick)];
            assert!((speeds[0] - speeds[1]).abs() < 0.02, "{tick}: {speeds:?}");
        }
    }

    #[test]
    fn stays_before_the_first_key_and_after_the_last_when_it_does_not_repeat() {
        let curve = curve(&[(10.0, 1.0), (20.0, 2.0)], Way::Smooth);
        assert_eq!(
            [0.0, 10.0, 20.0, 90.0].map(|tick| curve.at(tick, None).x),
            [1.0, 1.0, 2.0, 2.0]
        );
        assert_eq!(curve.at(15.0, None).x, 1.5);
    }
}
