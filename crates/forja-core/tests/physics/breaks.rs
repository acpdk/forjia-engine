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
            Space::Flat => [0x4321_cf49, 0x4202_48c8, 0x336e_d3eb],
            Space::Full => [0x4313_e994, 0x41c7_c4f4, 0x419b_c6aa],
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

#[test]
fn in_2d_the_depth_only_changes_the_picture() {
    let play = |depth: f32| {
        let thing = cube("jar", [0.0, 2.0, 0.0], dynamic());
        let thing = breakable(Entity { size: [0.05, 0.06, depth], ..thing }, Some(3.0));
        at_the_end(&scene(Space::Flat, vec![floor(), thing]), SECOND, nothing, |world| {
            let found = pieces(world);
            assert!(found.len() > 5 && found.iter().all(|it| it.size.z == depth), "{depth}");
            found.iter().map(|it| it.position).collect::<Vec<_>>()
        })
    };
    assert_eq!(play(0.05), play(10.0));
    assert_eq!(play(0.05), play(MAX_DYNAMIC_SIZE));
}

#[test]
fn pieces_that_nothing_hits_stay_where_they_are() {
    let rule = |world: &mut World<()>| {
        world.break_apart("thing", None);
    };
    for space in SPACES {
        for (shape, size) in [
            (Shape::Box, [1.0; 3]),
            (Shape::Box, [2.0, 2.0, 0.05]),
            (Shape::Box, [12.0, 12.0, 0.01]),
            (Shape::Ball, [1.0; 3]),
        ] {
            let thing = Entity { shape, size, ..cube("thing", [0.0; 3], fixed()) };
            for seed in 0..10 {
                let things = vec![breakable(thing.clone(), None)];
                let scene = Scene { seed, ..weightless(space, things) };
                let speeds = at_the_end(&scene, SECOND / 4, rule, |world| {
                    pieces(world).iter().map(|it| it.velocity.length()).fold(0.0, f32::max)
                });
                assert!(speeds < 0.1, "{space:?} {shape:?} {size:?} {seed}: {speeds}");
            }
        }
    }
}

#[test]
fn a_jar_under_an_anvil_does_not_explode() {
    let light = EntityPhysics { density: 100.0, ..dynamic() };
    let jar = Entity { size: [0.3; 3], ..cube("jar", [0.0, 0.65, 0.0], light) };
    let heavy = EntityPhysics { density: 7_800.0, ..dynamic() };
    let anvil = cube("anvil", [0.0, 2.3, 0.0], heavy);
    let scene = scene(Space::Full, vec![floor(), breakable(jar, Some(3.0)), anvil]);
    let mut last = 0.0;
    let mut thrown = None;
    play(&scene, 2 * SECOND, nothing, |world| {
        let speeds = pieces(world).iter().map(|it| it.velocity.length()).fold(0.0, f32::max);
        if speeds > 0.0 && thrown.is_none() {
            thrown = Some((last, speeds));
        }
        last = world.bodies["anvil"].velocity.length();
    });
    let (came, went) = thrown.unwrap();
    assert!(came > 3.0 && went < came * 1.5, "the anvil came at {came} and a piece left at {went}");
}

#[test]
fn a_heap_of_pieces_sleeps_although_some_tremble() {
    let things = (0..16_u8).map(|n| {
        let (column, row) = (f32::from(n % 4), f32::from(n / 4));
        // Not all at the same height, so that they fall one on another in many ways.
        let place = [column * 2.2, 3.0 + f32::from(n * 7 % 5) * 0.1, row * 2.2];
        let thing = Entity { size: [2.0; 3], ..cube(&format!("thing{n:02}"), place, dynamic()) };
        let breaks = Some(Breaks { pieces: 20, ..Breaks::default() });
        Entity { breaks, ..thing }
    });
    let rule = |world: &mut World<()>| {
        if world.tick() == 1 {
            for id in world.bodies.keys().cloned().collect::<Vec<_>>() {
                world.break_apart(&id, None);
            }
        }
    };
    let scene = scene(Space::Full, things.chain([floor()]).collect());
    at_the_end(&scene, 10 * SECOND, rule, |world| {
        let awake = |it: &&&Body| it.velocity != Vec3::ZERO || it.spin != Vec3::ZERO;
        let found = pieces(world);
        assert!(found.len() > 300, "{}", found.len());
        assert_eq!(found.iter().filter(awake).count(), 0);
    });
}

#[test]
fn what_rests_does_not_break_by_its_own_weight() {
    let vase = breakable(cube("vase", [0.0, 0.5, 0.0], dynamic()), Some(0.2));
    let scene = scene(Space::Full, vec![floor(), vase]);
    let strong = ScenePhysics { gravity: [0.0, -60.0, 0.0], ..scene.physics.clone().unwrap() };
    let scene = Scene { physics: Some(strong), ..scene };
    assert_eq!(at_the_end(&scene, SECOND, nothing, |world| pieces(world).len()), 0);
}

#[test]
fn a_character_that_walks_or_steps_on_a_thing_does_not_break_it() {
    for space in SPACES {
        for physics in [fixed(), dynamic()] {
            // In one it pushes the crate, and in the other it gets on it and stays.
            for (at, rule) in [([-2.0, 0.0], characters::walk_right as Rule), ([0.0, 1.4], nothing)]
            {
                let person = characters::person(Shape::Capsule, at[0], at[1]);
                let case = cube("crate", [0.0, 0.5, 0.0], physics.clone());
                let scene = scene(space, vec![floor(), breakable(case, Some(1.0)), person]);
                at_the_end(&scene, 3 * SECOND, rule, |world| {
                    assert!(world.bodies.contains_key("crate"), "{space:?} {physics:?} {at:?}");
                });
            }
        }
    }
}

#[test]
fn a_character_breaks_into_pieces_that_fall() {
    for space in SPACES {
        let person = breakable(characters::person(Shape::Capsule, 0.0, 2.0), None);
        let rule = |world: &mut World<()>| {
            if world.tick() == 0 {
                world.break_apart("person", None);
            }
        };
        at_the_end(&scene(space, vec![floor(), person]), 3 * SECOND, rule, |world| {
            let found = pieces(world);
            assert!(found.len() > 5 && found.iter().all(|it| it.position.y < 1.0), "{space:?}");
        });
    }
}
