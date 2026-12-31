//! Up to four players push the balls off a table together. The rules do not know that the players are far away.

#![forbid(unsafe_code)]

use forja_core::{Game, Input, Status, Vec3, View, World};
use forja_schema::{Diagnostic, Scene};

/// Metres per second.
const SPEED: f32 = 6.0;
/// The share of the speed that a player changes in each tick. Who turns little by little is seen in their place
/// by the others, also from far away.
const GRIP: f32 = 0.1;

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

impl Game for Example {
    type State = ();
    type Action = Way;
    type Axis = Stick;
    const ACTIONS: &'static [(&'static str, Way)] =
        &[("left", Way::Left), ("right", Way::Right), ("up", Way::Up), ("down", Way::Down)];
    const AXES: &'static [(&'static str, Stick)] = &[("x", Stick::X), ("y", Stick::Y)];
    const PLAYERS: usize = 4;

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let has = |id: &String| scene.entities.iter().any(|it| it.id == *id);
        let missing = (0..Self::PLAYERS).map(body_of).filter(|id| !has(id));
        let say =
            |id| Diagnostic::new("missing_entity", "entities", format!("no `{id}`"), "Add it.");
        missing.map(say).collect()
    }

    fn start(&self, _scene: &Scene) {}

    fn step(&self, world: &mut World<()>, input: &Input<Self>) {
        for player in 0..Self::PLAYERS {
            // Nobody in the place: the ball of that player brakes.
            let way = input.player(player).map_or(Vec3::ZERO, |player| {
                let key = |way: Way| f32::from(u8::from(player.is_held(way)));
                let x = player.axis(Stick::X) + key(Way::Right) - key(Way::Left);
                let y = player.axis(Stick::Y) + key(Way::Up) - key(Way::Down);
                Vec3::new(x, 0.0, -y).clamp_length_max(1.0)
            });
            if let Some(body) = world.bodies.get_mut(&body_of(player)) {
                let wanted = Vec3::new(way.x * SPEED, body.velocity.y, way.z * SPEED);
                body.velocity += (wanted - body.velocity) * GRIP;
            }
        }
    }

    /// Each player from behind their ball.
    fn seen_by(&self, world: &World<()>, player: usize) -> View {
        let mut camera = world.camera.clone();
        if let Some(body) = world.bodies.get(&body_of(player)) {
            camera.position = (body.position + Vec3::new(0.0, 5.0, 6.0)).into();
            camera.target = body.position.into();
        }
        View { camera, look: world.look.clone(), texts: world.texts.clone() }
    }

    fn status(&self, world: &World<()>) -> Status {
        let mut balls = world.bodies.iter().filter(|(id, _)| id.starts_with("ball_"));
        if balls.any(|(_, ball)| ball.position.y > -1.0) { Status::Playing } else { Status::Won }
    }
}
