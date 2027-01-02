//! What is where a person points at in the picture, so that they can ask for a change about it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use forja_core::{Body, World};
use forja_judge::ray_of;
use forja_schema::{Camera, Scene};
use glam::Vec3;
use serde_json::{Value, json};

/// More than these say little about what the person meant.
const MOST: usize = 8;
/// More metres than any scene has.
const FARTHEST: f32 = 1e20;
/// Metres beside a box that are also of it, so that a click just between two boxes finds them.
const EDGE: f32 = 1e-4;

/// The entities whose box is at a place of a window of these pixels, given in shares of it from its
/// top left corner. What is seen over the others goes first, and what surrounds them, last.
pub(crate) fn pointed_at<S>(
    world: &World<S>,
    scene: &Scene,
    window: (u32, u32),
    at: [f32; 2],
) -> Vec<Value> {
    pointed_in(&world.bodies, &world.camera, scene, window, at)
}

fn pointed_in(
    bodies: &BTreeMap<String, Body>,
    camera: &Camera,
    scene: &Scene,
    (width, height): (u32, u32),
    [x, y]: [f32; 2],
) -> Vec<Value> {
    let [across, down] = scene.share_of_window((width, height));
    let place = [(x * 2.0 - 1.0) / across, (1.0 - y * 2.0) / down];
    // In the black bars there is nothing.
    if place.iter().any(|part| part.abs() > 1.0) {
        return Vec::new();
    }
    let aspect = (width as f32 * across) / (height as f32 * down).max(1.0);
    let (start, direction) = ray_of(camera, place, aspect);
    let found = bodies.iter().filter(|(_, body)| !is_flat(body) || body.paint.opacity > 0.0);
    let found =
        found.filter_map(|(id, body)| Some((id, body, distance_to(body, start, direction)?)));
    let mut found: Vec<_> = found.collect();
    found.sort_by(|(_, a, near), (_, b, far)| {
        let order = |body: &Body, distance: f32| {
            (distance <= 0.0 || is_around(body) || is_unseen(body), Reverse(layer_of(body)))
        };
        order(a, *near).cmp(&order(b, *far)).then(near.total_cmp(far))
    });
    let described = found.into_iter().take(MOST).map(|(id, body, distance)| {
        let place = start + direction * distance;
        let place = place.to_array().map(|part| (f64::from(part) * 1000.0).round() / 1000.0);
        json!({ "entity": id, "tags": body.tags, "place": place })
    });
    described.collect()
}

/// Whether it is drawn flat. Only then do its layer and its opacity count.
fn is_flat(body: &Body) -> bool {
    body.sprite.is_some() || body.puppet.is_some() || body.map.is_some()
}

fn layer_of(body: &Body) -> i32 {
    if is_flat(body) { body.paint.layer } else { 0 }
}

/// Whether it gives light, particles or smoke and nothing is drawn in its box.
fn is_unseen(body: &Body) -> bool {
    let gives = body.lamp.is_some() || body.emitter.is_some() || body.smoke.is_some();
    gives && !is_flat(body) && body.model.is_none() && body.piece.is_none()
}

/// Whether its box has in it things that are seen before it, as the one of a ground or a room.
fn is_around(body: &Body) -> bool {
    body.room
        || body.land.is_some()
        || body.map.is_some()
        || body.water.is_some()
        || body.pool.is_some()
}

/// Metres until the box of an entity, or 0 from inside.
fn distance_to(body: &Body, start: Vec3, direction: Vec3) -> Option<f32> {
    let turn = body.rotation.inverse();
    // With an infinite way, a start that is just at a side would be at no number of metres.
    let way = (turn * direction).recip().clamp(Vec3::splat(-FARTHEST), Vec3::splat(FARTHEST));
    let start = turn * (start - body.position);
    let half = body.size / 2.0 + EDGE;
    let (one, other) = ((-half - start) * way, (half - start) * way);
    let enters = one.min(other).max_element().max(0.0);
    (enters <= one.max(other).min_element()).then_some(enters)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use forja_core::{Game, Input, Levels, Simulation, Status};
    use forja_schema::{Diagnostic, parse_scene};

    use super::*;

    struct Still;

    impl Game for Still {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, _: &mut World<()>, _: &Input<Self>) {}
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    /// What is at a place of a window of 200 by 100 pixels, whose middle looks at the centre from 10
    /// metres in front. It is 10 metres high.
    fn found(entities: Value, more: Value, change: impl Fn(&mut Body), at: [f32; 2]) -> Vec<Value> {
        let mut scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0], "entities": entities,
            "camera": {"position": [0, 0, 10], "target": [0, 0, 0],
                "projection": {"kind": "orthographic", "height": 10}}});
        scene.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let scene = parse_scene(&scene.to_string()).unwrap();
        let others = BTreeMap::new();
        let simulation = Simulation::new(&Still, Levels { first: &scene, others: &others });
        let mut world = simulation.world().bodies.clone();
        world.values_mut().for_each(change);
        pointed_in(&world, &scene.camera, &scene, (200, 100), at)
    }

    fn thing(id: &str, position: [f32; 3], size: f32) -> Value {
        json!({"id": id, "position": position, "size": [size, size, size], "color": [1, 1, 1]})
    }

    fn names(found: &[Value]) -> Vec<&str> {
        found.iter().map(|it| it["entity"].as_str().unwrap()).collect()
    }

    const MIDDLE: [f32; 2] = [0.5, 0.5];

    #[test]
    fn says_what_is_under_the_click_from_the_nearest_and_where() {
        let mut near = thing("near", [0.5, 0.0, 2.0], 2.0);
        near["tags"] = json!(["coin"]);
        let things =
            json!([thing("far", [0.0, 0.0, 0.0], 2.0), near, thing("up", [0.0, 4.0, 0.0], 1.0)]);
        let at = |place| found(things.clone(), json!({}), |_| {}, place);
        assert_eq!(names(&at(MIDDLE)), ["near", "far"]);
        assert_eq!(
            at(MIDDLE)[0],
            json!({"entity": "near", "tags": ["coin"], "place": [0.0, 0.0, 3.0]})
        );
        // A tenth of the height is a metre, and so is a twentieth of the width.
        assert_eq!(names(&at([0.56, 0.5])), ["near"]);
        assert_eq!(at([0.5, 0.1])[0]["entity"], "up", "the top of the window is up");
        assert_eq!(at([0.1, 0.9]), Vec::<Value>::new());
    }

    #[test]
    fn a_turned_thing_is_where_it_is_seen() {
        let mut bar = thing("bar", [0.0; 3], 1.0);
        bar["size"] = json!([6, 1, 1]);
        let at = |bar: &Value, place| found(json!([bar]), json!({}), |_| {}, place).len();
        assert_eq!((at(&bar, [0.6, 0.5]), at(&bar, [0.5, 0.3])), (1, 0));
        bar["rotation"] = json!([0, 0, 90]);
        assert_eq!((at(&bar, [0.6, 0.5]), at(&bar, [0.5, 0.3])), (0, 1));
    }

    #[test]
    fn a_thing_beside_the_click_is_not_there_however_its_sides_are() {
        // Its top is just as high as the middle of the picture, and the camera looks along it.
        let things = json!([thing("beside", [6.0, -0.5, 0.0], 1.0)]);
        let at = |place| names(&found(things.clone(), json!({}), |_| {}, place)).len();
        assert_eq!((at(MIDDLE), at([0.8, 0.5]), at([0.8, 0.49])), (0, 1, 0));
    }

    #[test]
    fn what_is_far_from_an_eye_is_nearer_to_the_middle() {
        let camera = json!({"camera": {"position": [0, 0, 10], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 90}}});
        let things =
            json!([thing("near", [4.0, 0.0, 5.0], 1.0), thing("far", [4.0, 0.0, -10.0], 1.0)]);
        let at = |x: f32| found(things.clone(), camera.clone(), |_| {}, [x, 0.5]);
        // At 5 metres the picture is 20 metres wide, and at 20 metres, 80.
        assert_eq!(at(0.55)[0]["entity"], "far");
        assert_eq!(at(0.7)[0]["entity"], "near");
        assert_eq!((at(0.5).len(), at(0.62).len()), (0, 0));
    }

    #[test]
    fn what_is_seen_goes_before_what_is_near() {
        let things = json!([
            thing("drawn_over", [0.0; 3], 1.0),
            thing("nearest_seen", [0.0, 0.0, 3.0], 1.0),
            thing("room", [0.0, 0.0, 5.0], 1.0),
            thing("lamp", [0.0, 0.0, 6.0], 1.0),
            thing("faded", [0.0, 0.0, 7.0], 1.0)
        ]);
        let sprite = json!({"sheet": "s", "animation": "a"});
        let sprite: forja_schema::Sprite = serde_json::from_value(sprite).unwrap();
        let change = |body: &mut Body| match body.position.z as u32 {
            0 => (body.sprite, body.paint.layer) = (Some(sprite.clone()), 2),
            // A solid thing has no layers.
            3 => body.paint.layer = -1,
            5 => body.room = true,
            6 => {
                let lamp = json!({"color": [1, 1, 1], "reach": 5});
                body.lamp = Some(serde_json::from_value(lamp).unwrap());
            }
            _ => (body.sprite, body.paint.opacity) = (Some(sprite.clone()), 0.0),
        };
        let found_names = found(things, json!({}), change, MIDDLE);
        assert_eq!(names(&found_names), ["drawn_over", "nearest_seen", "lamp", "room"]);
        let inside = json!([thing("around", [0.0, 0.0, 9.0], 9.0), thing("a", [0.0; 3], 1.0)]);
        assert_eq!(names(&found(inside, json!({}), |_| {}, MIDDLE)), ["a", "around"]);
    }

    #[test]
    fn the_bars_have_nothing_and_the_picture_is_between_them() {
        let things = json!([thing("left", [-4.0, 0.0, 0.0], 2.0)]);
        let square = json!({"screen": {"narrowest": [1, 1], "widest": [1, 1]}});
        // The picture goes from a quarter to three quarters of the window.
        let at = |x: f32| found(things.clone(), square.clone(), |_| {}, [x, 0.5]).len();
        assert_eq!([0.2, 0.26, 0.34, 0.36, 0.5].map(at), [0, 1, 1, 0, 0]);
    }

    #[test]
    fn only_the_first_things_are_told() {
        let many: Vec<Value> =
            (0..20).map(|n| thing(&format!("t{n}"), [0.0, 0.0, n as f32 / 4.0], 1.0)).collect();
        let found = found(json!(many), json!({}), |_| {}, MIDDLE);
        assert_eq!((found.len(), &found[0]["entity"]), (MOST, &json!("t19")));
    }
}
