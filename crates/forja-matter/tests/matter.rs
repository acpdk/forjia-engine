//! What liquids and grains do, seen from outside: they rest, float, pile up and repeat.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "a test may panic")]

use std::f32::consts::PI;

use forja_matter::{Form, Kind, Matter, Moving, Place, Turning, Walls};
use glam::Vec2;

const PLACE: Place = Place { size: [60, 40], cell: 0.1 };
const GRAVITY: Vec2 = Vec2::new(0.0, -9.81);
const SECONDS: f32 = 1.0 / 60.0;
const WATER: Kind = Kind { density: 1000.0, friction: 0.0, cohesion: 0.0, viscosity: 0.001 };
const SAND: Kind = Kind { density: 1600.0, friction: 0.65, cohesion: 0.0, viscosity: 0.0 };
const MUD: Kind = Kind { density: 1700.0, friction: 0.1, cohesion: 900.0, viscosity: 250.0 };
const FLOOR: f32 = 0.5;

/// A box of matter with walls of half a metre, open above.
struct Tank {
    matter: Matter,
    walls: Walls,
    kinds: Vec<Kind>,
    turnings: Vec<Turning>,
    bodies: Vec<Moving>,
}

impl Tank {
    fn new(kinds: &[Kind]) -> Self {
        let walls = Walls::new(&PLACE, |at| (at.x - 0.5).min(5.5 - at.x).min(at.y - FLOOR));
        let (kinds, turnings) = (kinds.to_vec(), Vec::new());
        Self { matter: Matter::default(), walls, kinds, turnings, bodies: Vec::new() }
    }

    fn fill(&mut self, low: [f32; 2], high: [f32; 2], kind: u8) -> f32 {
        let area = (Vec2::from(low), Vec2::from(high));
        let is_in = |at: Vec2| at.cmpgt(area.0).all() && at.cmplt(area.1).all();
        self.matter.add(&PLACE, area, is_in, (kind, Vec2::ZERO))
    }

    fn drop_box(&mut self, at: [f32; 2], side: f32, density: f32) {
        let mass = side * side * density;
        self.bodies.push(Moving {
            form: Form::Box(Vec2::splat(side / 2.0)),
            place: at.into(),
            turn: Vec2::X,
            speed: Vec2::ZERO,
            spin: 0.0,
            held: Vec2::ZERO,
            held_spin: 0.0,
            light: 1.0 / mass,
            loose: 6.0 / (mass * side * side),
        });
    }

    fn play(&mut self, seconds: f32) {
        for _ in 0..(seconds / SECONDS).round() as usize {
            let scene = (&PLACE, &self.walls, self.kinds.as_slice(), self.turnings.as_slice());
            self.matter.step(scene, (SECONDS, GRAVITY), &mut self.bodies);
            for body in self.bodies.iter_mut().filter(|it| it.light > 0.0) {
                body.speed += GRAVITY * SECONDS;
                let free = (body.speed, body.spin);
                body.place += body.speed * SECONDS;
                let turned = body.turn + body.turn.perp() * body.spin * SECONDS;
                body.turn = turned.normalize();
                let half = match body.form {
                    Form::Box(half) => half.x * (body.turn.x.abs() + body.turn.y.abs()),
                    Form::Ball(radius) | Form::Capsule(_, radius) => radius,
                };
                if body.place.y < FLOOR + half {
                    body.place.y = FLOOR + half;
                    body.speed *= Vec2::new(0.9, 0.0);
                    body.spin *= 0.9;
                }
                (body.held, body.held_spin) = (body.speed - free.0, body.spin - free.1);
            }
        }
    }

    /// How high matter reaches between two places across.
    fn top(&self, from: f32, to: f32) -> f32 {
        let here = self.matter.points.iter().filter(|it| (from..to).contains(&it.place.x));
        here.map(|it| it.place.y).fold(0.0, f32::max)
    }

    fn mean_speed(&self) -> f32 {
        let sum: f32 = self.matter.points.iter().map(|it| it.speed.length()).sum();
        sum / self.matter.points.len() as f32
    }
}

#[test]
fn still_water_stays_still_and_does_not_climb_its_walls() {
    let mut tank = Tank::new(&[WATER]);
    tank.fill([0.5, FLOOR], [5.5, 2.5], 0);
    let count = tank.matter.points.len();
    tank.play(6.0);
    assert_eq!(tank.matter.points.len(), count);
    assert!(tank.mean_speed() < 0.02, "it moves at {} m/s", tank.mean_speed());
    for from in [0.5, 1.5, 2.5, 3.5, 4.5] {
        let top = tank.top(from, from + 1.0);
        assert!((2.3..2.65).contains(&top), "the water reaches {top} m from {from} m");
    }
}

#[test]
fn water_flows_flat_and_sand_stays_in_a_heap() {
    let [water, sand] = [WATER, SAND].map(|kind| {
        let mut tank = Tank::new(&[kind]);
        tank.fill([2.5, FLOOR], [3.5, 2.5], 0);
        tank.play(8.0);
        tank.top(2.5, 3.5) - tank.top(0.6, 1.0).min(tank.top(5.0, 5.4))
    });
    assert!(water < 0.25, "the water has a slope of {water} m");
    assert!(sand > 0.4, "the heap is only {sand} m high");
}

#[test]
fn cohesion_holds_a_wall_that_water_would_not() {
    let mut tank = Tank::new(&[MUD]);
    tank.fill([2.5, FLOOR], [3.5, 1.0], 0);
    tank.play(3.0);
    assert!(tank.top(2.8, 3.2) > 0.8);
    assert_eq!(tank.top(0.5, 1.5), 0.0);
}

#[test]
fn light_things_float_also_from_the_floor_and_heavy_ones_sink() {
    let mut tank = Tank::new(&[WATER]);
    tank.drop_box([1.8, FLOOR + 0.3], 0.6, 300.0);
    tank.drop_box([4.2, 3.2], 0.6, 2500.0);
    let walls = tank.bodies.clone();
    let area = (Vec2::splat(FLOOR), Vec2::new(5.5, 2.2));
    let is_in = |at: Vec2| walls.iter().all(|it| (at - it.place).abs().max_element() > 0.3);
    tank.matter.add(&PLACE, area, is_in, (0, Vec2::ZERO));
    tank.play(6.0);
    let [wood, stone] = [0, 1].map(|index| tank.bodies[index].place.y);
    assert!(wood > 1.7, "the light box is at {wood} m");
    assert!(stone < 1.1, "the heavy box is at {stone} m");
}

#[test]
fn a_falling_stream_pushes_what_it_hits() {
    let mut tank = Tank::new(&[WATER]);
    tank.drop_box([3.0, 0.8], 0.6, 200.0);
    tank.fill([0.5, FLOOR], [2.2, 3.5], 0);
    tank.play(0.8);
    assert!(tank.bodies[0].place.x > 3.3, "the box is at {} m", tank.bodies[0].place.x);
}

#[test]
fn nothing_goes_through_a_wall_however_fast_it_is() {
    let mut tank = Tank::new(&[WATER]);
    // Closed above too.
    tank.walls = Walls::new(&PLACE, |at| 2.5 - (at.x - 3.0).abs().max((at.y - 2.0).abs() + 1.0));
    let area = (Vec2::new(2.0, 2.0), Vec2::new(4.0, 3.0));
    tank.matter.add(&PLACE, area, |_| true, (0, Vec2::new(500.0, -500.0)));
    let count = tank.matter.points.len();
    tank.play(3.0);
    assert_eq!(tank.matter.points.len(), count);
    assert!(tank.matter.points.iter().all(|it| it.place.y > FLOOR - 0.05 && it.place.x < 5.55));
}

#[test]
fn a_place_is_filled_once() {
    let mut tank = Tank::new(&[WATER]);
    let first = tank.fill([1.0, 1.0], [2.0, 2.0], 0);
    assert!((first - 1.0).abs() < 0.1, "it took {first} square metres");
    assert!(tank.fill([1.0, 1.0], [2.0, 2.0], 0) < 0.25);
}

#[test]
fn a_substance_turns_into_another_where_it_touches_what_changes_it() {
    let mut tank = Tank::new(&[WATER, MUD, SAND]);
    tank.turnings = vec![Turning { from: 1, near: 0, into: 2 }];
    tank.fill([0.5, FLOOR], [3.0, 1.5], 0);
    tank.fill([3.0, FLOOR], [5.5, 1.5], 1);
    let count = |tank: &Tank, kind| tank.matter.points.iter().filter(|it| it.kind == kind).count();
    let (water, mud) = (count(&tank, 0), count(&tank, 1));
    tank.play(1.0);
    assert_eq!(count(&tank, 0), water);
    assert!(count(&tank, 2) > 0);
    assert!(count(&tank, 1) > mud / 2, "what touches nothing changed too");
}

#[test]
fn what_rests_costs_nothing_until_something_touches_it() {
    let mut tank = Tank::new(&[SAND]);
    tank.fill([0.5, FLOOR], [5.5, 1.5], 0);
    tank.play(4.0);
    let before = tank.matter.clone();
    tank.play(0.5);
    assert_eq!(tank.matter, before);
    tank.drop_box([3.0, 2.5], 0.6, 3000.0);
    tank.play(1.0);
    assert_ne!(tank.matter, before);
    assert!(tank.bodies[0].place.y > 1.2, "the box fell through the sand that rested");
}

#[test]
fn the_same_start_gives_the_same_bits_also_from_a_saved_one() {
    let start = || {
        let mut tank = Tank::new(&[WATER, SAND]);
        tank.fill([0.5, FLOOR], [2.0, 3.0], 0);
        tank.fill([3.0, FLOOR], [4.0, 3.0], 1);
        tank.drop_box([2.5, 3.0], 0.5, 500.0);
        tank
    };
    let (mut one, mut two) = (start(), start());
    one.play(1.0);
    two.play(1.0);
    assert_eq!(one.matter, two.matter);
    let saved = serde_json::to_string(&one.matter).unwrap_or_default();
    two.matter = serde_json::from_str(&saved).unwrap_or_default();
    one.play(1.0);
    two.play(1.0);
    assert_eq!(one.matter, two.matter);
    assert_eq!(one.bodies, two.bodies);
}

#[test]
fn what_is_outside_or_is_not_a_number_is_taken_away() {
    let mut tank = Tank::new(&[WATER]);
    tank.fill([2.0, 1.0], [3.0, 2.0], 0);
    let count = tank.matter.points.len();
    for at in [Vec2::splat(-5.0), Vec2::splat(1e9), Vec2::NAN, Vec2::splat(f32::INFINITY)] {
        let place = forja_matter::Point { place: at, ..Default::default() };
        tank.matter.points.push(place);
    }
    tank.play(0.1);
    assert_eq!(tank.matter.points.len(), count);
}

#[test]
fn a_round_thing_pushes_as_much_water_away_as_it_weighs() {
    let mut tank = Tank::new(&[WATER]);
    tank.fill([0.5, FLOOR], [5.5, 2.5], 0);
    let radius = 0.4;
    let mass = PI * radius * radius * 500.0;
    tank.bodies.push(Moving {
        form: Form::Ball(radius),
        place: Vec2::new(3.0, 2.8),
        turn: Vec2::X,
        speed: Vec2::ZERO,
        spin: 0.0,
        held: Vec2::ZERO,
        held_spin: 0.0,
        light: 1.0 / mass,
        loose: 2.0 / (mass * radius * radius),
    });
    tank.play(8.0);
    let (at, top) = (tank.bodies[0].place.y, tank.top(0.6, 1.6));
    assert!((at - top).abs() < 0.25, "its middle is at {at} m and the water at {top} m");
}
