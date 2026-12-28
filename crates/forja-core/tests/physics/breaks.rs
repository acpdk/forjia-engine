//! What breaks into pieces, when and how.

use forja_schema::{Breaks, MAX_PIECES, MIN_SOLID_SIZE};

use super::*;

fn breakable(entity: Entity, hit_speed: Option<f32>) -> Entity {
    Entity { breaks: Some(Breaks { hit_speed, ..Breaks::default() }), ..entity }
}

fn pieces(world: &World<()>) -> Vec<&Body> {
    world.bodies.values().filter(|body| body.piece.is_some()).collect()
}

/// The world after `ticks`, as the test wants to see it.
fn at_the_end<T>(scene: &Scene, ticks: u64, rule: Rule, see: impl Fn(&World<()>) -> T) -> T {
    let mut found = None;
    play(scene, ticks, rule, |world| {
        if world.tick() == ticks {
            found = Some(see(world));
        }
    });
    found.unwrap()
}

#[test]
fn what_falls_breaks_when_it_hits_as_fast_as_it_says() {
    for space in SPACES {
        for shape in [Shape::Box, Shape::Ball, Shape::Capsule] {
            for (height, breaks) in [(1.0, false), (1.5, true)] {
                // It gets to the floor at 4.5 or 5.5 metres per second.
                // In 2D the depth is only for the picture.
                let depth = if space == Space::Flat { 3.0 } else { 0.0 };
                let thing = cube("jar", [0.0, height + 0.5, depth], dynamic());
                let thing = breakable(Entity { shape, ..thing }, Some(5.0));
                let scene = scene(space, vec![floor(), thing]);
                let events = at_the_end(&scene, 3 * SECOND, nothing, |world| {
                    assert_eq!(world.bodies.contains_key("jar"), !breaks, "{space:?} {shape:?}");
                    let found = pieces(world);
                    assert_eq!(found.is_empty(), !breaks);
                    assert!(
                        found.iter().all(|it| it.position.y > 0.0 && it.velocity.length() < 1.0)
                    );
                    world.events().map(|it| (it.kind, it.entity.clone())).collect::<Vec<_>>()
                });
                let expected = [("broke", "jar".to_string())];
                assert_eq!(events, expected[..usize::from(breaks)], "{space:?} {shape:?}");
            }
        }
    }
}

#[test]
fn a_fast_ball_breaks_a_window_and_goes_on() {
    for space in SPACES {
        let throw = |speed: f32| {
            let window = Entity { size: [0.05, 2.0, 2.0], ..cube("window", [0.0; 3], fixed()) };
            let ball = Entity {
                shape: Shape::Ball,
                size: [0.5; 3],
                ..cube("ball", [-2.0, 0.0, 0.0], EntityPhysics { density: speed, ..dynamic() })
            };
            // The rules read the speed from the density, which no other thing has.
            let rule = |world: &mut World<()>| {
                let is_first = world.tick() == 0;
                let ball = world.bodies.get_mut("ball").unwrap();
                if is_first {
                    ball.velocity.x = ball.physics.as_ref().unwrap().density;
                }
            };
            let physics = EntityPhysics { density: 10.0, ..fixed() };
            let window = Entity { physics: Some(physics), ..breakable(window, Some(2.0)) };
            let scene = weightless(space, vec![window, ball]);
            at_the_end(&scene, SECOND, rule, |world| {
                let found = pieces(world);
                let ahead: f32 = found.iter().map(|it| it.velocity.x).sum();
                let ball = world.bodies["ball"].velocity.x;
                (found.len(), ahead / found.len().max(1) as f32, ball)
            })
        };
        assert_eq!(throw(3.0).0, 0, "{space:?}");
        let (count, ahead, ball) = throw(30.0);
        assert!(count > 6 && ahead > 1.0, "{space:?}: {count} pieces at {ahead}");
        assert!(ball > 5.0, "{space:?}: it lost some of its speed and has {ball}");
    }
}

#[test]
fn the_rules_break_a_thing_and_its_pieces_go_on_with_it() {
    let rule = |world: &mut World<()>| match world.tick() {
        0 => {
            let wheel = world.bodies.get_mut("wheel").unwrap();
            (wheel.velocity, wheel.spin) = (Vec3::X * 3.0, Vec3::Z * 2.0);
        }
        1 => {
            let ids = world.break_apart("wheel", None);
            assert_eq!(ids.len(), 12);
            assert!(ids.contains(&"wheel-piece-12".to_string()), "the name 0 is taken: {ids:?}");
            assert!(ids.iter().all(|id| world.bodies[id].piece.is_some()));
            assert_eq!(world.bodies["wheel-piece-0"].piece, None);
            assert!(world.break_apart("wheel", None).is_empty(), "it is no longer there");
            assert!(world.break_apart("rock", None).is_empty(), "it does not break");
        }
        _ => {}
    };
    for space in SPACES {
        let wheel = breakable(cube("wheel", [0.0; 3], dynamic()), None);
        let taken = cube("wheel-piece-0", [0.0, 9.0, 0.0], dynamic());
        let scene = weightless(space, vec![wheel, taken, cube("rock", [0.0, -9.0, 0.0], fixed())]);
        at_the_end(&scene, 2, rule, |world| {
            for piece in pieces(world) {
                let from_middle = piece.position - Vec3::X * 0.05;
                let expected = Vec3::X * 3.0 + Vec3::Z.cross(from_middle) * 2.0;
                assert!(piece.velocity.distance(expected) < 0.1, "{space:?}: {piece:?}");
                assert_eq!((piece.color, &piece.breaks), ([1.0; 3], &None));
            }
        });
    }
}

#[test]
fn pieces_last_as_long_as_it_says() {
    let rule = |world: &mut World<()>| {
        world.break_apart("box", None);
    };
    let thing = cube("box", [0.0; 3], dynamic());
    let breaks = Some(Breaks { lasts: Some(1.0), ..Breaks::default() });
    let scene = weightless(Space::Full, vec![Entity { breaks, ..thing }]);
    let count = |ticks| at_the_end(&scene, ticks, rule, |world| pieces(world).len());
    assert_eq!([count(SECOND - 2), count(SECOND + 2)], [12, 0]);
}

#[test]
fn everything_breaks_the_same_way_every_time() {
    for space in SPACES {
        let things = (0..6).map(|index| {
            let at = index as f32;
            let thing = cube(&format!("box{index}"), [at * 0.3, 2.0 + at * 1.1, 0.0], dynamic());
            breakable(thing, Some(3.0))
        });
        let scene = scene(space, [floor()].into_iter().chain(things).collect());
        let game = OneRule(nothing);
        assert_eq!(first_divergence(&game, &scene, &idle(2 * SECOND)).unwrap(), None);
        let bits = at_the_end(&scene, 2 * SECOND, nothing, |world| {
            assert!(pieces(world).len() > 40);
            pieces(world).iter().map(|it| it.position).sum::<Vec3>().to_array().map(f32::to_bits)
        });
        let expected = match space {
            Space::Flat => [0x42a1_ced6, 0x4222_5d92, 0x3298_becb],
            Space::Full => [0x42e6_a1b5, 0x41b9_fcb6, 0x4125_7ddc],
        };
        assert_eq!(bits, expected, "the same on every system: {space:?} {bits:x?}");
    }
}

#[test]
fn whatever_breaks_can_be_simulated() {
    let rule = |world: &mut World<()>| {
        for id in world.bodies.keys().cloned().collect::<Vec<_>>() {
            let point = world.bodies[&id].position + Vec3::new(0.3, 0.2, 0.0);
            world.break_apart(&id, Some(point));
        }
    };
    let thin = MIN_SOLID_SIZE;
    let sizes = [
        [thin; 3],
        [thin, 3.0, 2.0],
        [0.02, 0.03, 0.05],
        [1.0, 1.0, 1.0],
        [thin, 100.0, thin],
        [MAX_DYNAMIC_SIZE; 3],
        [MAX_DYNAMIC_SIZE, thin, MAX_DYNAMIC_SIZE],
    ];
    for space in SPACES {
        for density in [0.01, MAX_DENSITY] {
            for (size, seed) in
                sizes.into_iter().flat_map(|size| [1, 2, 3].map(|seed| (size, seed)))
            {
                let physics = EntityPhysics { density, bounce: 1.0, ..dynamic() };
                let height = size[1] / 2.0;
                let thing = Entity { size, ..cube("thing", [0.0, height, 0.0], physics) };
                let breaks = Some(Breaks { pieces: MAX_PIECES, ..Breaks::default() });
                let thing = Entity { breaks, ..thing };
                let scene = Scene { seed, ..scene(space, vec![floor(), thing]) };
                play(&scene, 60, rule, |world| {
                    assert!(!world.bodies.contains_key("thing"));
                    assert!(world.bodies.values().all(|body| body.position.is_finite()));
                });
            }
        }
    }
}

#[test]
fn the_pieces_of_a_thin_sheet_fall() {
    let rule = |world: &mut World<()>| {
        world.break_apart("sheet", None);
    };
    let sheet = Entity { size: [12.0, 12.0, 0.01], ..cube("sheet", [0.0; 3], dynamic()) };
    let breaks = Some(Breaks { pieces: 2, ..Breaks::default() });
    let sheet = Entity { breaks, ..sheet };
    for seed in 0..10 {
        let scene = Scene { seed, ..scene(Space::Full, vec![sheet.clone()]) };
        let speeds = at_the_end(&scene, SECOND, rule, |world| {
            pieces(world).iter().map(|it| it.velocity.y).collect::<Vec<_>>()
        });
        assert!(speeds.len() == 2 && speeds.iter().all(|it| *it < -5.0), "{seed}: {speeds:?}");
    }
}

#[test]
fn a_bounce_counts_twice_and_what_the_rules_move_does_not_break_what_is_fixed() {
    let falls = |bounce: f32| {
        // It gets to the floor at 3.2 metres per second.
        let thing = cube("box", [0.0, 1.0, 0.0], EntityPhysics { bounce, ..dynamic() });
        let scene = scene(Space::Full, vec![floor(), breakable(thing, Some(5.0))]);
        at_the_end(&scene, SECOND, nothing, |world| pieces(world).len())
    };
    assert_eq!([falls(0.0), falls(1.0)], [0, 12]);
    let rule = |world: &mut World<()>| world.bodies.get_mut("door").unwrap().velocity.x = 20.0;
    let window = breakable(cube("window", [0.0; 3], fixed()), Some(1.0));
    let door = cube("door", [-2.0, 0.0, 0.0], EntityPhysics::new(Motion::Kinematic));
    let scene = weightless(Space::Full, vec![window, door]);
    assert_eq!(at_the_end(&scene, SECOND, rule, |world| pieces(world).len()), 0);
}
