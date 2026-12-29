//! A game without a player: every entity with a `path` walks along it, again and again. It exists to try
//! what an agent sees of a level.

#![forbid(unsafe_code)]

use forja_core::{EulerRot, Game, Input, Quat, Status, Vec3, World};
use forja_schema::{Diagnostic, Scene};

/// The rules of the game.
pub struct Walks;

impl Game for Walks {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let paths = scene.entities.iter().enumerate().filter_map(|(index, entity)| {
            let path = entity.values.get("path")?.as_text()?;
            points_of(path).is_none().then(|| {
                Diagnostic::new(
                    "bad_path",
                    format!("entities[{index}].values.path"),
                    format!("`{path}` is not a path"),
                    "Write two or more places as \"x y z; x y z\".",
                )
            })
        });
        paths.collect()
    }

    fn start(&self, _: &Scene) {}

    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        let seconds = world.tick() as f32 * Self::TICK_SECONDS;
        for body in world.bodies.values_mut() {
            let Some(points) = body.text("path").and_then(points_of) else { continue };
            let speed = body.number("speed").unwrap_or(1.0) as f32;
            let (place, way) = place_on(&points, seconds * speed);
            body.position = place;
            if body.flag("turns").unwrap_or(false) && way.length_squared() > 0.0 {
                body.rotation = Quat::from_euler(
                    EulerRot::YXZ,
                    glam::Vec2::new(way.z, way.x).to_angle(),
                    0.0,
                    0.0,
                );
            }
        }
    }

    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn points_of(path: &str) -> Option<Vec<Vec3>> {
    let point = |text: &str| {
        let numbers: Result<Vec<f32>, _> = text.split_whitespace().map(str::parse).collect();
        <[f32; 3]>::try_from(numbers.ok()?).ok().map(Vec3::from)
    };
    let points: Option<Vec<Vec3>> = path.split(';').map(point).collect();
    points.filter(|it| it.len() >= 2)
}

/// Where something is after `metres` of a closed path, and the way that it goes.
fn place_on(points: &[Vec3], metres: f32) -> (Vec3, Vec3) {
    let next = points.iter().cycle().skip(1);
    let sides: Vec<(Vec3, Vec3)> = points.iter().copied().zip(next.copied()).collect();
    let whole: f32 = sides.iter().map(|(a, b)| a.distance(*b)).sum();
    let mut left = if whole > 0.0 { metres % whole } else { 0.0 };
    for (a, b) in &sides {
        let length = a.distance(*b);
        if left <= length && length > 0.0 {
            return (a.lerp(*b, left / length), *b - *a);
        }
        left -= length;
    }
    (points.first().copied().unwrap_or_default(), Vec3::ZERO)
}
