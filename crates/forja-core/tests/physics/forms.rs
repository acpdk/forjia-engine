//! Things that collide as their model and not as a box around it.

use std::collections::BTreeMap;

use forja_core::{Form, Forms, Levels};
use forja_made::{Made, Solid};

use super::*;

const SKIN: &str =
    "fn skin(p: vec3f, n: vec3f, open: f32) -> Skin { return Skin(vec3f(0.5), 0.5, 0.0); }";
/// A bowl of 2 metres, with a hollow of 0.8 metres of radius. Its middle is at the origin.
const BOWL: &str =
    "return meet(cut(ball(p, 1.0), ball(p - vec3f(0.0, 0.5, 0.0), 0.8)), p.y - 0.5);";
/// It lies flat; the hole has a radius of 0.7.
const RING: &str = "return ring(p, 0.9, 0.2);";
const HILL: &str = "return meet(ball(p + vec3f(0.0, 9.0, 0.0), 10.0), -p.y);";

fn forms(shapes: &[(&str, &str)]) -> Forms {
    let mut forms = Forms::default();
    for (name, shape) in shapes {
        let text = format!("fn shape(p: vec3f) -> f32 {{ {shape} }}\n{SKIN}");
        let make = move || {
            let made = Made::read(&text, 0.0).map_err(|it| it.message)?;
            let Solid { bounds, corners, triangles } =
                made.solid(120_000).map_err(|it| it.message)?;
            Ok(Form::new(bounds, (corners, triangles), move |it| made.distances(it, 0.005)))
        };
        forms.insert(format!("{name}.made"), make);
    }
    forms
}

/// An entity called `id` with the model `model`.
fn thing(id: &str, model: &str, size: [f32; 3], position: [f32; 3], motion: Motion) -> Entity {
    let physics = EntityPhysics { as_model: true, ..EntityPhysics::new(motion) };
    Entity { size, model: Some(model.to_string()), ..cube(id, position, physics) }
}

fn ball(id: &str, width: f32, position: [f32; 3]) -> Entity {
    Entity { shape: Shape::Ball, size: [width; 3], ..cube(id, position, dynamic()) }
}

fn level(entities: Vec<Entity>) -> Scene {
    let models = ["bowl", "ring", "hill"];
    let models = models.map(|it| (it.to_string(), format!("{it}.made")));
    let scene = Scene { models: models.into(), entities, ..scene(Space::Full, Vec::new()) };
    assert_eq!(scene.validate(), []);
    scene
}

/// Plays `ticks` in a scene with these forms, and shows every tick.
fn watch(scene: &Scene, forms: &Forms, ticks: u64, rule: Rule, mut see: impl FnMut(&World<()>)) {
    let (game, others, inputs) = (OneRule(rule), BTreeMap::new(), idle(ticks));
    let mut replay = Replay::new(&game, Levels { first: scene, others: &others, forms }, &inputs);
    while replay.step() {
        see(replay.world());
    }
}

fn last(scene: &Scene, forms: &Forms, ticks: u64, id: &str) -> Body {
    let mut found = None;
    watch(scene, forms, ticks, nothing, |world| found = world.bodies.get(id).cloned());
    found.unwrap()
}

#[test]
fn a_ball_rests_inside_a_hollow() {
    let forms = forms(&[("bowl", BOWL)]);
    for motion in [Motion::Fixed, Motion::Kinematic] {
        // Twice as large as it is described.
        let bowl = thing("bowl", "bowl", [4.0, 3.0, 4.0], [0.0; 3], motion);
        let scene = level(vec![bowl, ball("ball", 0.4, [0.6, 1.4, 0.3])]);
        // The bowl goes from -1 to 0.5, so its middle is at -0.25 and that of its hollow at 0.5.
        let middle = Vec3::new(0.0, 1.5, 0.0);
        watch(&scene, &forms, 8 * SECOND, nothing, |world| {
            let far = world.bodies["ball"].position.distance(middle);
            assert!(far < 1.43, "{motion:?}: {far} at {}", world.tick());
            // It rolls from side to side, always on the surface.
            assert!(far > 1.38 || world.tick() < 2 * SECOND, "{motion:?}: {far}");
        });
    }
}

#[test]
fn a_ring_falls_around_a_post_and_stays_on_the_floor() {
    let forms = forms(&[("ring", RING)]);
    let post = Entity {
        shape: Shape::Capsule,
        size: [0.8, 3.0, 0.8],
        ..cube("post", [0.0, 0.0, 0.0], fixed())
    };
    let ring = thing("ring", "ring", [2.2, 0.4, 2.2], [0.05, 2.5, 0.0], Motion::Dynamic);
    let ring = last(&level(vec![floor(), post, ring]), &forms, 4 * SECOND, "ring");
    assert!((ring.position.y - 0.2).abs() < 0.02, "{ring:?}");
    assert!(ring.velocity.length() < 0.01, "{ring:?}");
}

#[test]
fn what_falls_weighs_what_it_fills() {
    let forms = forms(&[("ring", RING)]);
    let mut speeds = Vec::new();
    // As wide as a ball with the volume of the ring, which is 2 pi^2 0.9 0.2^2.
    let width = 1.107;
    let ring = thing("ring", "ring", [2.2, 0.4, 2.2], [0.0; 3], Motion::Dynamic);
    let mut hits = ball("ball", width, [-3.0, 0.0, 0.0]);
    hits.physics = Some(EntityPhysics { friction: 0.0, bounce: 1.0, ..dynamic() });
    let scene = Scene {
        physics: Some(ScenePhysics { space: Space::Full, gravity: [0.0; 3] }),
        ..level(vec![ring, hits])
    };
    fn push(world: &mut World<()>) {
        if world.tick() == 0 {
            world.bodies.get_mut("ball").unwrap().velocity = Vec3::X * 4.0;
        }
    }
    watch(&scene, &forms, SECOND, push, |world| {
        speeds.push(["ring", "ball"].map(|it| world.bodies[it].velocity.x));
    });
    // Both weigh the same, so one gives its speed to the other.
    let [ring, ball] = *speeds.last().unwrap();
    assert!((ring - 4.0).abs() < 0.25 && ball.abs() < 0.25, "{ring} {ball}");
}

#[test]
fn a_ray_finds_the_surface_and_goes_through_a_hole() {
    let forms = forms(&[("ring", RING), ("hill", HILL)]);
    let ring = thing("ring", "ring", [2.2, 0.4, 2.2], [0.0, 5.0, 0.0], Motion::Kinematic);
    // The hill ends at a height of 1, and is 0 where it is 4.36 metres wide.
    let wide = 2.0 * 19.0_f32.sqrt();
    let hill = thing("hill", "hill", [wide, 1.0, wide], [0.0, 0.5, 0.0], Motion::Fixed);
    watch(&level(vec![ring, hill]), &forms, 1, nothing, |world| {
        let down = |x: f32| {
            let ray = Ray { from: Vec3::new(x, 9.0, 0.0), direction: -Vec3::Y, length: 20.0 };
            world.cast_ray(&ray, "").unwrap()
        };
        let through = down(0.0);
        assert_eq!(through.entity, "hill");
        assert!((through.distance - 8.0).abs() < 0.02, "{through:?}");
        let on_ring = down(0.9);
        assert_eq!(on_ring.entity, "ring");
        assert!((on_ring.distance - 3.8).abs() < 0.01, "{on_ring:?}");
        let on_slope = down(3.0);
        let normal = Vec3::new(3.0, 91.0_f32.sqrt(), 0.0) / 10.0;
        assert!(on_slope.normal.distance(normal) < 0.05, "{on_slope:?}");
        assert!((on_slope.distance - (18.0 - 91.0_f32.sqrt())).abs() < 0.02, "{on_slope:?}");
    });
}

#[test]
fn a_character_walks_over_a_hill() {
    fn right(world: &mut World<()>) {
        let is_on_ground = world.ground_under("person").is_some();
        let person = world.bodies.get_mut("person").unwrap();
        person.velocity = Vec3::new(2.0, if is_on_ground { 0.0 } else { person.velocity.y }, 0.0);
    }
    let forms = forms(&[("hill", HILL)]);
    let wide = 2.0 * 19.0_f32.sqrt();
    let hill = thing("hill", "hill", [wide, 1.0, wide], [0.0, 0.5, 0.0], Motion::Fixed);
    let person = Entity {
        shape: Shape::Capsule,
        size: [0.6, 1.8, 0.6],
        ..cube("person", [-6.0, 0.91, 0.0], EntityPhysics::new(Motion::Character))
    };
    let (mut highest, mut end) = (0.0_f32, 0.0);
    watch(&level(vec![floor(), hill, person]), &forms, 6 * SECOND, right, |world| {
        let at = world.bodies["person"].position;
        let feet = at.y - 0.9;
        // The end of a round foot is a little over a slope.
        let ground = ((100.0 - at.x * at.x).max(0.0).sqrt() - 9.0).max(0.0);
        let stands = world.ground_under("person").is_some_and(|it| it.entity == "hill");
        assert!(stands || at.x.abs() > 4.1, "it is in the air at {at}");
        assert!((-0.02..0.05).contains(&(feet - ground)), "{feet} over {ground} at {at}");
        (highest, end) = (highest.max(feet), at.x);
    });
    assert!((highest - 1.0).abs() < 0.03, "{highest}");
    assert!(end > 5.5, "{end}");
}

/// A bowl, rings and balls that fall into it and out of it.
fn heap() -> Scene {
    let mut things =
        vec![floor(), thing("bowl", "bowl", [4.0, 3.0, 4.0], [0.0, 1.5, 0.0], Motion::Fixed)];
    for index in 0..6_u8 {
        let height = 4.0 + f32::from(index);
        let ring = thing(
            &format!("ring_{index}"),
            "ring",
            [1.1, 0.2, 1.1],
            [0.3, height, 0.1],
            Motion::Dynamic,
        );
        things.push(Entity { rotation: [20.0, 0.0, f32::from(index) * 30.0], ..ring });
        things.push(ball(&format!("ball_{index}"), 0.3, [-0.2, height + 0.5, 0.2]));
    }
    level(things)
}

#[test]
fn every_play_is_the_same_to_the_last_bit() {
    let play = || {
        let mut hash = 0;
        let forms = forms(&[("bowl", BOWL), ("ring", RING)]);
        watch(&heap(), &forms, 4 * SECOND, nothing, |world| hash = world.hash().unwrap());
        hash
    };
    let first = play();
    assert_eq!(first, play());
    // On every system. It only changes when the physics or the shapes do.
    assert_eq!(first, 0xbaff_9317_b2a0_ed31, "{first:#018x}");
}

#[test]
fn a_saved_game_goes_on_in_the_same_way() {
    let forms = forms(&[("bowl", BOWL), ("ring", RING)]);
    let (scene, game, others) = (heap(), OneRule(nothing), BTreeMap::new());
    let levels = Levels { first: &scene, others: &others, forms: &forms };
    let input = Input::from(&Default::default());
    let mut whole = Simulation::new(&game, levels);
    (0..150).for_each(|_| assert!(whole.step(&input)));
    let save = whole.world().save().unwrap();
    let resume = || {
        let mut resumed = Simulation::resume(&game, levels, &save).unwrap();
        assert_eq!(resumed.world().bodies, whole.world().bodies);
        (0..150).for_each(|_| assert!(resumed.step(&input)));
        resumed.world().hash().unwrap()
    };
    assert_eq!(resume(), resume());
}

#[test]
fn the_rules_may_change_the_model_that_it_collides_with() {
    fn change(world: &mut World<()>) {
        if world.tick() == SECOND {
            world.bodies.get_mut("thing").unwrap().model = Some("ring".to_string());
        }
    }
    let forms = forms(&[("bowl", BOWL), ("ring", RING)]);
    let scene = level(vec![
        floor(),
        thing("thing", "bowl", [2.2, 1.65, 2.2], [0.0, 1.0, 0.0], Motion::Fixed),
        ball("ball", 0.4, [0.0, 1.5, 0.0]),
    ]);
    let mut heights = Vec::new();
    watch(&scene, &forms, 3 * SECOND, change, |world| {
        heights.push(world.bodies["ball"].position.y)
    });
    assert!(heights[SECOND as usize - 1] > 0.9, "{heights:?}");
    assert!((heights.last().unwrap() - 0.2).abs() < 0.01, "{heights:?}");
}

#[test]
#[should_panic(expected = "`thing` cannot collide as its model `bowl`: the thing does not end")]
fn a_form_with_mistakes_says_why() {
    let forms = forms(&[("bowl", "return 1.0;")]);
    let bowl = thing("thing", "bowl", [1.0; 3], [0.0; 3], Motion::Fixed);
    last(&level(vec![bowl]), &forms, 1, "thing");
}

#[test]
#[should_panic(expected = "the rules broke thing.physics.as_model")]
fn the_rules_cannot_use_a_model_that_no_program_describes() {
    let bowl = thing("thing", "bowl", [1.0; 3], [0.0; 3], Motion::Fixed);
    last(&level(vec![bowl]), &Forms::default(), 1, "thing");
}
