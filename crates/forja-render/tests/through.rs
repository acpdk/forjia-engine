//! Materials that see what is behind. Needs a graphics driver, such as Mesa's software one.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_methods,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use std::collections::BTreeMap;

use forja_render::{Art, Frame, Image, Item, MaterialArt, PlacedCoat, Quality, Renderer};
use forja_schema::{Camera, Coat, Look, MaterialCorners, MaterialNumber, Projection, Shape, Sun};
use glam::Vec3;

const SIDE: u32 = 60;
/// Half of the light of what is right behind it.
const DARK: &str = "var out = plain;
    out.is_unlit = true;
    out.color = behind_at(picture_at(at.world)).color * 0.5;
    return out;";

fn item(position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 1, shape: Shape::Box, position, rotation, size, color }
}

fn pane(position: [f32; 3], size: [f32; 3]) -> PlacedCoat {
    let coat = Coat { name: "own".to_string(), numbers: BTreeMap::new() };
    PlacedCoat { coat, item: item(position, size, [1.0; 3]), grid: None }
}

/// Two metres of the scene, seen from the front, with a white wall far behind.
fn frame(coats: Vec<PlacedCoat>) -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    let items = vec![item([0.0, 0.0, -3.0], [2.0, 2.0, 0.1], [0.8; 3])];
    Frame { sun, coats, items, ..Frame::new(camera, [0.0; 3]) }
}

fn material(body: &str) -> MaterialArt {
    let source = format!("fn surface(at: At, plain: Surface) -> Surface {{\n    {body}\n}}\n");
    let (numbers, images) = (BTreeMap::new(), BTreeMap::new());
    MaterialArt {
        source,
        numbers,
        images,
        corners: None,
        sees_behind: true,
        reads_grid: false,
        fills: false,
    }
}

fn draw(material: MaterialArt, frame: &Frame) -> Image {
    material.check().unwrap();
    let art = Art {
        materials: [("own".to_string(), material)].into(),
        looks: frame.look.iter().cloned().collect(),
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    // The second picture has one before.
    renderer.render(frame, SIDE, SIDE).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// Linear light of a pixel.
fn light(image: &Image, [x, y]: [u32; 2]) -> Vec3 {
    let start = ((y * SIDE + x) * 4) as usize;
    let parts: [u8; 3] = image.rgba[start..start + 3].try_into().unwrap();
    Vec3::from(parts.map(|it| (f32::from(it) / 255.0).powf(2.2)))
}

fn is_near(found: f32, right: f32) -> bool {
    (found - right).abs() < 0.03
}

#[test]
fn a_pane_shows_what_is_behind_it_and_another_pane_too() {
    // The nearest goes first in the list, to see that its place there says nothing.
    let near = pane([0.0, 0.0, 1.0], [0.5, 2.0, 0.1]);
    let far = pane([0.0, 0.0, 0.0], [1.0, 2.0, 0.1]);
    let image = draw(material(DARK), &frame(vec![near, far]));
    let [wall, one, two] = [[5, 30], [18, 30], [30, 30]].map(|at| light(&image, at).x);
    assert!(is_near(one, wall / 2.0) && is_near(two, wall / 4.0), "{wall} {one} {two}");
}

#[test]
fn a_pane_hides_nothing_in_front_of_it() {
    let mut scene = frame(vec![pane([0.0; 3], [1.0, 2.0, 0.1])]);
    scene.items.push(item([0.0, 0.0, 1.0], [0.4, 0.4, 0.1], [0.8, 0.0, 0.0]));
    let image = draw(material(DARK), &scene);
    let front = light(&image, [30, 30]);
    assert!(front.x > 0.7 && front.y < 0.01, "{front}");
}

#[test]
fn a_material_knows_how_far_what_is_behind_is() {
    let body = "var out = plain;
    out.is_unlit = true;
    let far = distance(behind_at(picture_at(at.world)).place, at.world);
    out.color = vec3f(far / 10);
    return out;";
    let image = draw(material(body), &frame(vec![pane([0.0; 3], [1.0, 2.0, 0.2])]));
    // From the front of the pane, at 0.1, to that of the wall, at -2.95.
    let far = light(&image, [30, 30]).x;
    assert!(is_near(far, 0.305), "{far}");
}

#[test]
fn a_shiny_one_reflects_the_picture_and_goes_with_all_that_a_scene_may_turn_on() {
    let body = "var out = plain;
    out.color = vec3f(1);
    out.metallic = 1;
    out.roughness = 0.05;
    return out;";
    // A floor in front of a red wall, seen from above.
    let floor = pane([0.0, -0.5, 0.0], [2.0, 0.1, 4.0]);
    let mut scene = frame(vec![floor]);
    scene.items = vec![item([0.0, 0.5, -2.0], [2.0, 2.0, 0.1], [0.9, 0.0, 0.0])];
    scene.camera.position = [0.0, 1.5, 4.0];
    scene.camera.projection = Projection::Perspective { fov_degrees: 40.0 };
    let red = light(&draw(material(body), &scene), [30, 34]);
    assert!(red.x > 0.4 && red.y < 0.1, "{red}");

    let look = Look {
        mirrors: true,
        contact_shade: true,
        bounced_light: true,
        drawn: true,
        ..serde_json::from_str("{}").unwrap()
    };
    scene.look = Some(look);
    scene.quality = Quality { steady: true, many_lamps: true, ..Quality::default() };
    let corners = Some(MaterialCorners { cells: 8, reach: 0.1, near_camera: false });
    let mut bent = MaterialArt { corners, ..material(body) };
    bent.source.push_str("fn corner(at: At) -> vec3f { return at.own + vec3f(0, 0.1, 0); }\n");
    bent.source
        .push_str("fn light(at: At, facing: f32, clear: f32) -> vec3f { return vec3f(clear); }\n");
    let red = light(&draw(bent, &scene), [30, 34]);
    assert!(red.x > red.y, "{red}");
}

#[test]
fn a_material_may_say_how_much_it_reflects() {
    let floor = pane([0.0, -0.5, 0.0], [2.0, 0.1, 4.0]);
    let mut scene = frame(vec![floor]);
    scene.items = vec![item([0.0, 0.5, -2.0], [2.0, 2.0, 0.1], [0.9, 0.0, 0.0])];
    scene.camera.position = [0.0, 1.5, 4.0];
    scene.camera.projection = Projection::Perspective { fov_degrees: 40.0 };
    let seen = |share: f32| {
        let body = format!(
            "var out = plain;
            out.color = vec3f(0);
            out.roughness = 0.05;
            out.reflectivity = {share:?};
            return out;"
        );
        light(&draw(material(&body), &scene), [30, 34]).x
    };
    let [all, half, little, usual] = [1.0, 0.5, 0.01, 0.0].map(seen);
    assert!(is_near(half, all / 2.0) && all > 0.4, "{all} {half}");
    // So little is not looked for, and by itself it reflects a little more.
    assert!(little < 0.02 && usual > little && usual < half, "{little} {usual}");
}

#[test]
fn a_film_goes_over_the_whole_picture_and_the_next_one_over_it() {
    let films: Look = serde_json::from_str(
        r#"{"exposure": 1, "films": [{"name": "own", "numbers": {"left": 0.5}}, {"name": "own"},
            {"name": "none"}]}"#,
    )
    .unwrap();
    // The first leaves half of the left side, and the second all that is there.
    let body = "var out = plain;
    if at.uv.x < 0.5 { out.color = behind_at(at.uv).color * at.numbers.left; }
    if behind_at(at.uv).is_sky { out.color = vec3f(0, 0, 1); }
    return out;";
    let mut scene = frame(Vec::new());
    scene.items[0].size[1] = 1.0;
    let numbers = BTreeMap::from([("left".to_string(), 0.5.into())]);
    let plain = Look { films: Vec::new(), ..films.clone() };
    let [with, without] = [films, plain].map(|look| {
        scene.look = Some(look);
        draw(MaterialArt { numbers: numbers.clone(), ..material(body) }, &scene)
    });
    let [left, right, sky] = [[10, 30], [50, 30], [30, 5]].map(|at| light(&with, at));
    let before = light(&without, [50, 30]);
    assert!(right.distance(before) < 0.01, "{right} {before}");
    assert!(left.x < before.x * 0.5 && left.x > before.x * 0.1, "{left} {before}");
    assert!(sky.z > 0.5 && sky.x < 0.2, "{sky}");
}

#[test]
fn the_water_of_the_examples_shows_its_ground_loses_light_and_moves() {
    let mut water = material("");
    water.source = include_str!("../../../examples/water/water.wgsl").to_string();
    water.corners = Some(MaterialCorners { cells: 32, reach: 1.0, near_camera: true });
    let scene = |waves: f32, clarity: f32, tick: u64| {
        let mut water = pane([0.0, -0.5, 0.0], [4.0, 1.0, 4.0]);
        water.item.color = [0.05, 0.22, 0.25];
        let numbers = [("waves", waves), ("clarity", clarity), ("foam", 0.0)];
        water.coat.numbers = numbers.map(|(name, it)| (name.to_string(), it.into())).into();
        water.coat.numbers.insert("direction".to_string(), MaterialNumber::Two([1.0, 0.3]));
        water.coat.numbers.insert("flow".to_string(), MaterialNumber::Two([0.0; 2]));
        let mut scene = frame(vec![water]);
        scene.items = vec![item([0.0, -1.5, 0.0], [4.0, 1.0, 4.0], [0.8; 3])];
        scene.camera.position = [0.0, 5.0, 0.5];
        (scene.tick, scene.tick_seconds) = (tick, 0.1);
        scene
    };
    let draw = |scene: Frame| {
        let numbers = scene.coats.iter().flat_map(|it| it.coat.numbers.clone()).collect();
        draw(MaterialArt { numbers, ..water.clone() }, &scene)
    };
    let mut dry = scene(0.0, 1.0, 1);
    dry.coats[0].item.position[1] = -50.0;
    let ground = light(&draw(dry), [30, 30]);
    let clear = light(&draw(scene(0.0, 1000.0, 1)), [30, 30]);
    assert!(ground.distance(clear) < 0.1, "{ground} {clear}");
    let deep = light(&draw(scene(0.0, 1.0, 1)), [30, 30]);
    assert!(deep.x < 0.2 * ground.x && deep.x < 0.5 * deep.y, "{deep}");
    let [now, later] = [1, 5].map(|tick| draw(scene(0.1, 1.0, tick)));
    let still = draw(scene(0.0, 1.0, 5));
    assert!(now != later && now != still);
}
