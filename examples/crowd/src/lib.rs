//! Hundreds of players push boxes in a field. Each computer only has what is near its player.

#![forbid(unsafe_code)]

use forja_core::{Body, Game, Input, Status, Vec3, View, World};
use forja_schema::{Diagnostic, EntityPhysics, Motion, Scene, Shape};

/// Metres per second.
const SPEED: f32 = 6.0;
/// The share of the speed that a player changes in each tick.
const GRIP: f32 = 0.2;
/// Boxes in the field.
const BOXES: u32 = 600;
/// Players appear and boxes are at most so many metres from the middle.
const FARTHEST: f32 = 150.0;
/// Players who appear beside each other.
const IN_A_ROW: usize = 23;

/// The rules.
pub struct Example;

/// Where the stick of a player points.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stick {
    /// To the right.
    X,
    /// Away from the camera.
    Y,
}

/// The keys, for who has no stick.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Way {
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Away from the camera.
    Up,
    /// Towards the camera.
    Down,
}

fn body_of(player: usize) -> String {
    format!("player_{player}")
}

/// Something that moves and collides.
fn thing(shape: Shape, size: f32, color: [f32; 3], [x, z]: [f32; 2]) -> Body {
    let physics = EntityPhysics {
        motion: Motion::Dynamic,
        sensor: false,
        density: 300.0,
        friction: 0.5,
        bounce: 0.0,
        turns: true,
        fast: false,
        drops: false,
        character: None,
    };
    let position = Vec3::new(x, size / 2.0, z);
    Body {
        shape,
        size: Vec3::splat(size),
        color,
        position,
        physics: Some(physics),
        ..Body::default()
    }
}

/// A place for each player, in rows.
fn place_for(player: usize) -> [f32; 2] {
    let row = player / IN_A_ROW;
    [player % IN_A_ROW, row]
        .map(|it| (it as f32 + 0.5) * 2.0 * FARTHEST / IN_A_ROW as f32 - FARTHEST)
}

fn scatter_boxes(world: &mut World<()>) {
    let mut share = || world.random_u32() as f32 / u32::MAX as f32 - 0.5;
    let places: Vec<_> =
        (0..BOXES).map(|_| [share(), share()].map(|it| it * FARTHEST * 2.0)).collect();
    for (number, place) in places.into_iter().enumerate() {
        world
            .bodies
            .insert(format!("box_{number}"), thing(Shape::Box, 0.8, [0.7, 0.5, 0.3], place));
    }
}

impl Game for Example {
    type State = ();
    type Action = Way;
    type Axis = Stick;
    const ACTIONS: &'static [(&'static str, Way)] =
        &[("left", Way::Left), ("right", Way::Right), ("up", Way::Up), ("down", Way::Down)];
    const AXES: &'static [(&'static str, Stick)] = &[("x", Stick::X), ("y", Stick::Y)];
    const PLAYERS: usize = 500;
    const SIGHT: Option<f32> = Some(40.0);
    const TICKS_PER_SECOND: u32 = 30;
    const PICTURES_PER_SECOND: u32 = 30;

    fn check_scene(&self, _scene: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, _scene: &Scene) {}

    fn step(&self, world: &mut World<()>, input: &Input<Self>) {
        if world.tick() == 0 {
            scatter_boxes(world);
        }
        for number in 0..Self::PLAYERS {
            let id = body_of(number);
            let Some(player) = input.player(number) else {
                world.bodies.remove(&id);
                continue;
            };
            let body = world.bodies.entry(id);
            let body =
                body.or_insert_with(|| thing(Shape::Ball, 1.0, [0.9, 0.3, 0.2], place_for(number)));
            let key = |way: Way| f32::from(u8::from(player.is_held(way)));
            let x = player.axis(Stick::X) + key(Way::Right) - key(Way::Left);
            let y = player.axis(Stick::Y) + key(Way::Up) - key(Way::Down);
            let way = Vec3::new(x, 0.0, -y).clamp_length_max(1.0) * SPEED;
            let wanted = Vec3::new(way.x, body.velocity.y, way.z);
            body.velocity += (wanted - body.velocity) * GRIP;
        }
    }

    fn place_of(&self, world: &World<()>, player: usize) -> Option<Vec3> {
        world.bodies.get(&body_of(player)).map(|body| body.position)
    }

    /// Each player from behind their ball.
    fn seen_by(&self, world: &World<()>, player: usize) -> View {
        let mut camera = world.camera.clone();
        if let Some(body) = world.bodies.get(&body_of(player)) {
            camera.position = (body.position + Vec3::new(0.0, 7.0, 10.0)).into();
            camera.target = body.position.into();
        }
        View { camera, look: world.look.clone(), texts: world.texts.clone() }
    }

    fn status(&self, _world: &World<()>) -> Status {
        Status::Playing
    }
}
