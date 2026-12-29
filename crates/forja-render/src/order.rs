//! In which order goes all that is mixed with what is behind it.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ops::Range;

use glam::Vec3;

use crate::Frame;
use crate::smoke::may_hide;

/// When something is drawn: first the lowest layers, and in each one what is farther.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Turn {
    pub(crate) layer: i32,
    /// Whether it is before all the smoke that fills rooms. It is always so out of layer 0, which has
    /// the smoke.
    pub(crate) is_clear: bool,
    pub(crate) away: f32,
}

/// Things to draw one after another, by their places in the order of their turns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Images(Range<usize>),
    Puppets(Range<usize>),
    Labels(Range<u32>),
    Particles(Range<u32>),
    /// The smoke that fills rooms.
    Smoke,
}

/// Everything that is mixed with what is behind it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Order {
    /// In the layers below 0, which go before everything else.
    pub(crate) behind: Vec<Part>,
    /// In layer 0, where what is nearer and solid hides them.
    pub(crate) among: Vec<Part>,
    /// In the layers above 0, over everything.
    pub(crate) front: Vec<Part>,
}

impl Turn {
    pub(crate) fn new(frame: &Frame, point: Vec3, layer: i32) -> Self {
        let is_clear = layer != 0 || !may_hide(frame, point);
        Self { layer, is_clear, away: frame.distance(point.to_array()) }
    }

    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        let sides = (self.layer, self.is_clear).cmp(&(other.layer, other.is_clear));
        sides.then(other.away.total_cmp(&self.away))
    }
}

/// What a group is cut at.
enum Mark {
    /// The start of a layer.
    Layer,
    Smoke,
    Image(usize),
    Puppet(usize),
}

impl Order {
    /// Each list has the turns of its things, already in order. At the same distance images go first,
    /// then puppets, and then letters. Images may be left out with `is_seen`.
    pub(crate) fn new(
        images: &[Turn],
        is_seen: impl Fn(usize) -> bool,
        puppets: &[Turn],
        labels: &[Turn],
        particles: &[Turn],
    ) -> Self {
        let layers: BTreeSet<i32> = images
            .iter()
            .chain(puppets)
            .chain(labels)
            .chain(particles)
            .map(|it| it.layer)
            .collect();
        let start = |layer, is_clear| Turn { layer, is_clear, away: f32::INFINITY };
        let starts = layers.into_iter().map(|layer| (start(layer, false), Mark::Layer));
        let images = images.iter().enumerate().filter(|(index, _)| is_seen(*index));
        let images = images.map(|(index, turn)| (*turn, Mark::Image(index)));
        let puppets = puppets.iter().enumerate().map(|(index, turn)| (*turn, Mark::Puppet(index)));
        let smoke = [(start(0, true), Mark::Smoke)];
        let mut marks: Vec<(Turn, Mark)> =
            starts.chain(smoke).chain(images).chain(puppets).collect();
        marks.sort_by(|(a, _), (b, _)| a.compare(b));

        let mut order = Self { behind: Vec::new(), among: Vec::new(), front: Vec::new() };
        let (mut labels, mut particles) = (Line::new(labels), Line::new(particles));
        for (turn, mark) in marks {
            order.add(labels.until(Some(&turn)), Part::Labels);
            order.add(particles.until(Some(&turn)), Part::Particles);
            match mark {
                Mark::Layer => {}
                Mark::Smoke => order.among.push(Part::Smoke),
                Mark::Image(index) => order.add_image(turn.layer, index),
                Mark::Puppet(index) => order.add_puppet(turn.layer, index),
            }
        }
        order.add(labels.until(None), Part::Labels);
        order.add(particles.until(None), Part::Particles);
        order
    }

    fn of_layer(&mut self, layer: i32) -> &mut Vec<Part> {
        match layer.cmp(&0) {
            Ordering::Less => &mut self.behind,
            Ordering::Equal => &mut self.among,
            Ordering::Greater => &mut self.front,
        }
    }

    fn add(&mut self, found: Option<(i32, Range<u32>)>, part: fn(Range<u32>) -> Part) {
        if let Some((layer, places)) = found {
            self.of_layer(layer).push(part(places));
        }
    }

    fn add_image(&mut self, layer: i32, index: usize) {
        let parts = self.of_layer(layer);
        let after = index.saturating_add(1);
        match parts.last_mut() {
            Some(Part::Images(places)) if places.end == index => places.end = after,
            _ => parts.push(Part::Images(index..after)),
        }
    }
}

impl Order {
    fn add_puppet(&mut self, layer: i32, index: usize) {
        let parts = self.of_layer(layer);
        let after = index.saturating_add(1);
        match parts.last_mut() {
            Some(Part::Puppets(places)) if places.end == index => places.end = after,
            _ => parts.push(Part::Puppets(index..after)),
        }
    }
}

/// Turns that are taken from the first to the last.
struct Line<'a> {
    turns: &'a [Turn],
    taken: usize,
}

impl<'a> Line<'a> {
    fn new(turns: &'a [Turn]) -> Self {
        Self { turns, taken: 0 }
    }

    /// Those that go before `turn`, or all that are left, and their layer. A layer starts with a
    /// mark, so they are all of the same.
    fn until(&mut self, turn: Option<&Turn>) -> Option<(i32, Range<u32>)> {
        let left = self.turns.get(self.taken..)?;
        let count = turn.map_or(left.len(), |turn| {
            left.partition_point(|it| it.compare(turn) == Ordering::Less)
        });
        let layer = left.get(..count)?.first()?.layer;
        let start = self.taken;
        self.taken = start.saturating_add(count);
        let as_place = |it: usize| u32::try_from(it).unwrap_or(u32::MAX);
        Some((layer, as_place(start)..as_place(self.taken)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(layer: i32, away: f32) -> Turn {
        Turn { layer, is_clear: true, away }
    }

    fn order(images: &[Turn], labels: &[Turn], particles: &[Turn]) -> Order {
        Order::new(images, |_| true, &[], labels, particles)
    }

    #[test]
    fn without_images_or_layers_letters_go_before_particles_on_each_side_of_the_smoke() {
        let hidden = |away| Turn { is_clear: false, ..turn(0, away) };
        let labels = [hidden(9.0), hidden(8.0), turn(0, 2.0)];
        let particles = [hidden(20.0), turn(0, 5.0), turn(0, 1.0)];
        let found = order(&[], &labels, &particles);
        let expected = [
            Part::Labels(0..2),
            Part::Particles(0..1),
            Part::Smoke,
            Part::Labels(2..3),
            Part::Particles(1..3),
        ];
        assert_eq!(found, Order { behind: vec![], among: expected.into(), front: vec![] });
    }

    #[test]
    fn what_is_nearer_goes_after_and_at_the_same_distance_images_go_first() {
        let images = [turn(0, 9.0), turn(0, 8.0), turn(0, 5.0), turn(0, 1.0)];
        let found = order(&images, &[turn(0, 5.0)], &[turn(0, 6.0), turn(0, 5.0), turn(0, 0.5)]);
        let expected = [
            Part::Smoke,
            Part::Images(0..2),
            Part::Particles(0..1),
            Part::Images(2..3),
            Part::Labels(0..1),
            Part::Particles(1..2),
            Part::Images(3..4),
            Part::Particles(2..3),
        ];
        assert_eq!(found.among, expected);
    }

    #[test]
    fn a_higher_layer_goes_after_whatever_the_distance() {
        let images = [turn(-2, 1.0), turn(-1, 9.0), turn(1, 90.0), turn(2, 99.0)];
        let labels = [turn(1, 5.0), turn(2, 100.0)];
        let found = order(&images, &labels, &[turn(-1, 5.0), turn(1, 100.0)]);
        assert_eq!(found.behind, [Part::Images(0..2), Part::Particles(0..1)]);
        assert_eq!(found.among, [Part::Smoke]);
        let front = [
            Part::Particles(1..2),
            Part::Images(2..3),
            Part::Labels(0..1),
            Part::Labels(1..2),
            Part::Images(3..4),
        ];
        assert_eq!(found.front, front);
    }

    #[test]
    fn what_is_not_seen_is_left_out() {
        let images = [turn(0, 3.0), turn(0, 2.0), turn(0, 1.0)];
        let found = Order::new(&images, |index| index != 1, &[], &[], &[]);
        assert_eq!(found.among, [Part::Smoke, Part::Images(0..1), Part::Images(2..3)]);
    }
}
