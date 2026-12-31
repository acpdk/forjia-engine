//! The materials of a game, which the graphics card runs in the engine and the processor in the judge: two
//! programs that share no code agree. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

#[path = "../../forja-render/tests/ball/mod.rs"]
mod ball;

use std::collections::BTreeMap;
use std::sync::Arc;

use ball::ball;

use forja_assets::Texture;
use forja_judge::Judge;
use forja_render::{
    Art, Frame, ImageArt, Item, MaterialArt, PlacedCoat, PlacedGroup, PlacedModel, Renderer,
};
use forja_schema::{Camera, Coat, MaterialCorners, MaterialNumber, Projection, Shape, Sun};
use glam::{Quat, Vec3};

const SIZE: (u32, u32) = (96, 54);

fn material(source: &str) -> MaterialArt {
    MaterialArt {
        source: source.to_string(),
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    }
}

/// A material that shines with the colour that `body` leaves in `color`, whatever its light.
fn painted(body: &str, more: &str) -> MaterialArt {
    material(&format!(
        "{more}
        fn surface(at: At, plain: Surface) -> Surface {{
            var out = plain;
            var color = vec3f(0);
            {body}
            out.color = color;
            out.is_unlit = true;
            return out;
        }}"
    ))
}

/// A box and a ball that have the material, in the sun and before a black background.
fn things(numbers: BTreeMap<String, MaterialNumber>) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 40.0 };
    let camera = Camera { position: [1.0, 1.6, 5.0], target: [0.0, 0.0, 0.0], projection };
    let coat = Coat { name: "own".to_string(), numbers };
    let thing = |shape, position, size, degrees: f32| {
        let rotation = Quat::from_rotation_y(degrees.to_radians()).to_array();
        let item = Item { id: 1, shape, position, rotation, size, color: [0.8, 0.5, 0.3] };
        PlacedCoat { coat: coat.clone(), item, grid: None }
    };
    let coats = vec![
        thing(Shape::Box, [-1.4, 0.0, 0.0], [2.0; 3], 25.0),
        thing(Shape::Ball, [1.4, 0.0, 0.0], [2.2; 3], 40.0),
    ];
    let sun = Sun {
        direction: [0.5, 1.0, 0.8],
        color: [0.9, 0.8, 0.6],
        ambient: [0.0; 3],
        shadows: false,
        ..Sun::default()
    };
    Frame { sun, coats, tick: 90, ..Frame::new(camera, [0.0; 3]) }
}

fn art_of(material: MaterialArt) -> Art {
    Art { materials: [("own".to_string(), material)].into(), ..Art::default() }
}

/// Checks that nearly all the pixels have the same light in the engine and, before it bounces, in the judge.
/// The edges of things are smooth only in the judge.
fn agree(name: &str, material: MaterialArt, frames: &[Frame]) {
    assert_eq!(material.check(), Ok(()), "{name}");
    let mut art = art_of(material);
    if frames.iter().any(|it| it.coats.is_empty()) {
        // So few triangles that the engine shows all of them.
        art.models = [("ball".to_string(), ball(12))].into();
        art.coated_models = [("ball".to_string(), "own".to_string())].into();
    }
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    frames.iter().for_each(|frame| agree_on(name, &renderer, frame, &art));
}

fn agree_on(name: &str, renderer: &Renderer, frame: &Frame, art: &Art) {
    let left_out = Judge::leaves_out(frame, art);
    assert!(left_out.is_empty(), "{name}: {left_out:?}");
    let light = renderer.light(frame, SIZE.0, SIZE.1).unwrap();
    let right = Judge::of_art(frame, art).picture(SIZE.0, SIZE.1, 16).direct;
    let (across, down) = (SIZE.0 as usize, SIZE.1 as usize);
    let is_seen = |at: usize| light[at].iter().any(|it| *it > 0.0);
    // Its four neighbours are seen too.
    let is_inside = |at: &usize| {
        let (x, y) = (at % across, at / across);
        x > 0
            && y > 0
            && x + 1 < across
            && y + 1 < down
            && [*at, at - 1, at + 1, at - across, at + across].into_iter().all(is_seen)
    };
    let pairs: Vec<(Vec3, Vec3)> =
        (0..light.len()).filter(is_inside).map(|at| (light[at].into(), right[at])).collect();
    assert!(pairs.len() > 100, "{name}: only {} pixels are seen", pairs.len());
    let apart = |(light, right): &(Vec3, Vec3)| {
        (light - right).abs().max_element() / right.max_element().max(0.1)
    };
    let wrong: Vec<_> = pairs.iter().filter(|it| apart(it) > 0.04).collect();
    // What has a border is smooth only in the judge.
    let seen = pairs.len();
    assert!(
        wrong.len() * 10 < seen,
        "{name}: {} of {seen}, {:?}",
        wrong.len(),
        wrong[wrong.len() / 2]
    );
}

#[test]
fn a_material_gives_the_same_colours_as_on_the_graphics_card() {
    let numbers = || things(BTreeMap::new());
    let cases = [
        ("the place", "color = abs(at.own) * vec3f(0.6, 0.5, 0.4) + fract(at.world.y * 0.25);", ""),
        ("where it looks", "color = at.normal * 0.4 + 0.5 + at.size * 0.01;", ""),
        ("the image", "color = vec3f(at.uv, 0.3);", ""),
        ("the eye", "color = vec3f(pow(max(dot(at.normal, at.to_eye), 0), 2.5), 0.1, 0.1);", ""),
        ("the time", "color = vec3f(0.5 + 0.4 * sin(at.seconds + at.own));", ""),
        (
            "a loop, a choice and a function that changes what it gets",
            "var sum = 0.0;
            for (var turn = 0; turn < 6; turn++) {
                if turn == 1 { continue; }
                if turn > 4 { break; }
                add(&sum, STEPS[turn] * abs(sin(at.own.y * f32(turn))));
            }
            switch i32(at.normal.y > 0.5) + 2 * i32(at.normal.x > 0.5) {
                case 0: { color = vec3f(sum, 0.2, 0.1); }
                case 1, 3: { color = vec3f(0.2, sum, 0.1); }
                default: { color = early(sum); }
            }",
            "const STEPS = array<f32, 5>(0.1, 9.0, 0.2, 0.15, 0.1);
            fn add(sum: ptr<function, f32>, more: f32) { *sum += more; }
            fn early(sum: f32) -> vec3f {
                if sum > 0.3 { return vec3f(0.1, 0.2, sum); }
                return vec3f(sum + 0.1, 0.4, 0.3);
            }",
        ),
        (
            "matrices and parts by number",
            "let turned = mat3x3f(0.8, 0.6, 0, -0.6, 0.8, 0, 0, 0, 1) * at.own;
            var parts = array<vec3f, 3>(turned, at.own, at.normal);
            for (var side = 0; side < 3; side++) { color[side] = abs(parts[side][side]) * 0.5; }
            color += abs(at.own * mat3x3f(0.1, 0, 0, 0, 0.1, 0, 0, 0, 0.1));",
            "",
        ),
        (
            "whole numbers",
            "let cell = vec2i(floor(at.own.xy * 0.8 + 9));
            let mixed = (u32(cell.x) * 1664525u + u32(cell.y) * 22695477u) ^ 2891336453u;
            color = vec3f(f32((mixed >> 8u) % 7u) / 7, f32((cell.x - 20) / 3 + 7) / 7, 0.2);",
            "",
        ),
        (
            "what is ready for a game",
            "color = vec3f(0.5 + 0.4 * smooth_chance(at.own * 1.5));
            color = mix(color, vec3f(0.2, 0.5, 0.7), smoothstep(-0.6, 0.6, at.own.y));",
            "",
        ),
        (
            "where something grows, as the pixels beside say",
            "let across = dpdx(at.world);
            let down = dpdy(at.world);
            let looks = normalize(cross(down, across));
            let height = at.own.y * at.own.y;
            let sides = mat2x3f(cross(looks, down), cross(across, looks));
            let grown = sides * vec2f(dpdx(height), dpdy(height)) / dot(cross(down, across), looks);
            color = looks * 0.3 + 0.5 + abs(grown) * 0.05;",
            "",
        ),
    ];
    for (name, body, more) in cases {
        agree(name, painted(body, more), &[numbers()]);
    }
    // The three faces of the box that look back have their own `uv`.
    let mut behind = numbers();
    behind.camera.position = [-1.0, -1.6, -5.0];
    agree("the image from behind", painted("color = vec3f(at.uv, 0.3);", ""), &[behind]);
}

#[test]
fn a_material_reads_its_images_and_its_numbers() {
    let image = |rgba: &[u8], is_color| {
        let image = Texture { width: 2, height: 2, rgba: rgba.to_vec() };
        ImageArt { image, is_color }
    };
    let paint =
        image(&[230, 40, 40, 255, 40, 230, 40, 255, 40, 40, 230, 255, 200, 200, 200, 255], true);
    let relief = image(
        &[190, 128, 220, 255, 128, 190, 220, 255, 66, 128, 220, 255, 128, 66, 220, 255],
        false,
    );
    let one = MaterialNumber::One(0.9);
    let numbers =
        [("tint".to_string(), MaterialNumber::Three([0.3, 0.6, 0.9])), ("many".to_string(), one)];
    let of = |body: &str| MaterialArt {
        images: [("paint".to_string(), paint.clone()), ("relief".to_string(), relief.clone())]
            .into(),
        numbers: numbers.clone().into(),
        ..painted(body, "")
    };
    // Only the first number is another one in the things.
    let frame = things([("tint".to_string(), MaterialNumber::Three([0.9, 0.6, 0.5]))].into());
    let cases = [
        ("numbers", "color = at.numbers.tint * at.numbers.many;"),
        ("soft pixels", "color = image_at_level(paint, soft, at.uv, 0).rgb;"),
        ("exact pixels", "color = image_at(paint, pixelated, at.uv).rgb * at.numbers.tint;"),
        ("plain numbers", "color = numbers_at_level(relief, soft, at.uv, 0).rgb;"),
        ("relief", "color = relief_at(at, numbers_at(relief, pixelated, at.uv)) * 0.4 + 0.5;"),
    ];
    for (name, body) in cases {
        agree(name, of(body), std::slice::from_ref(&frame));
    }
}

#[test]
fn a_material_takes_the_light_of_the_sun_as_in_the_engine() {
    let of = |body: &str| {
        format!(
            "fn surface(at: At, plain: Surface) -> Surface {{ var out = plain; {body} return out; }}"
        )
    };
    let cases = [
        ("rough", of("out.roughness = 0.7; out.shine = 0.04;")),
        ("metal", of("out.metallic = 1; out.roughness = 0.6;")),
        ("fuzz", of("out.sheen = vec3f(0.8, 0.5, 0.5); out.roughness = 0.8; out.shine = 0;")),
        ("a leaf", of("out.transmission = 0.6; out.shine = 0;")),
        ("glow", of("out.glow = vec3f(0.1, 0.3, 0.2) * (1 + at.normal.y);")),
        (
            "its own light",
            of("out.shine = 0;")
                + "
                fn light(at: At, facing: f32, clear: f32) -> vec3f {
                    return mix(vec3f(0.3, 0.1, 0.4), vec3f(1), smoothstep(-0.5, 0.8, facing) * clear);
                }",
        ),
    ];
    for (name, source) in cases {
        let frame = things(BTreeMap::new());
        let mut behind = frame.clone();
        // Now from behind.
        behind.sun.direction = [-0.7, 0.8, -0.3];
        agree(name, material(&source), &[frame, behind]);
    }
}

/// Both show where the surface looks, so that corners in another place and other normals are seen.
fn bending(corner: &str, (cells, reach, near_camera): (u32, f32, bool)) -> MaterialArt {
    let more = format!("fn corner(at: At) -> vec3f {{ {corner} }}");
    MaterialArt {
        corners: Some(MaterialCorners { cells, reach, near_camera }),
        ..painted("color = at.normal * 0.4 + 0.5 + 0.1 * vec3f(at.uv, 0);", &more)
    }
}

#[test]
fn a_material_moves_the_corners_as_in_the_engine() {
    let waves = "var to = at.own;
        to.y += 0.25 * sin(at.world.x * 3 + at.seconds) * (at.uv.x + 0.5);
        return to;";
    let swells = "return at.own + at.normal * 0.2 * smooth_chance(at.own * 2 + at.apart);";
    let far = "return at.own + vec3f(0, 9, 0);";
    let cases = [
        ("waves", bending(waves, (12, 0.5, false))),
        ("waves with more corners near the camera", bending(waves, (24, 0.5, true))),
        ("a swollen thing", bending(swells, (16, 0.3, false))),
        ("no further than it says", bending(far, (4, 0.3, false))),
    ];
    let capsules = |frame: &mut Frame| {
        for it in frame.coats.iter_mut().filter(|it| it.item.shape == Shape::Ball) {
            (it.item.shape, it.item.size) = (Shape::Capsule, [1.2, 2.4, 1.2]);
        }
    };
    for (name, it) in cases {
        let shapes = things(BTreeMap::new());
        let mut round = shapes.clone();
        capsules(&mut round);
        // The same things as a model in one place, and as one that is in two.
        let model = |coated: &PlacedCoat| PlacedModel {
            model: "ball".to_string(),
            animation: None,
            expression: BTreeMap::new(),
            coat: Some(coated.coat.clone()),
            item: coated.item,
        };
        let mut models = things(BTreeMap::new());
        models.models = std::mem::take(&mut models.coats).iter().map(model).collect();
        let mut whole = models.models[0].clone();
        whole.item.position = [0.0; 3];
        let copies = vec![[-1.2, -1.0, 0.0, 30.0, 1.0], [1.2, -0.7, 0.0, 80.0, 0.8]];
        let groups = vec![PlacedGroup { model: whole, copies: Arc::new(copies) }];
        let many = Frame { groups, models: Vec::new(), ..models.clone() };
        agree(name, it, &[shapes, round, models, many]);
    }
}

#[test]
fn light_goes_through_the_holes_of_a_material() {
    // A lid with a square hole over a floor, with the sun right above.
    let source = "fn surface(at: At, plain: Surface) -> Surface {
        var out = plain;
        out.cutoff = 0.5;
        out.opacity = select(1.0, 0.0, max(abs(at.own.x), abs(at.own.z)) < 0.5);
        return out;
    }";
    let mut frame = things(BTreeMap::new());
    let mut lid = frame.coats.remove(0);
    lid.item = Item {
        position: [0.0, 1.0, 0.0],
        size: [6.0, 0.1, 6.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        ..lid.item
    };
    let floor =
        Item { position: [0.0, -0.5, 0.0], size: [6.0, 1.0, 6.0], color: [0.5; 3], ..lid.item };
    (frame.coats, frame.items) = (vec![lid], vec![floor]);
    (frame.sun.direction, frame.sun.shadows) = ([0.0, 1.0, 0.0], true);
    let art = art_of(material(source));
    let judge = |x: f32| {
        let mut frame = frame.clone();
        // Under the lid.
        (frame.camera.position, frame.camera.target) = ([x, 0.6, 0.0], [x, 0.0, 0.01]);
        let picture = Judge::of_art(&frame, &art).picture(4, 4, 16);
        picture.direct.iter().sum::<Vec3>().x / 16.0
    };
    let [below, beside] = [0.0, 1.5].map(judge);
    assert!((below - 0.45).abs() < 0.02 && beside < 0.001, "{below} {beside}");
}

#[test]
fn what_the_judge_cannot_follow_is_said_and_seen_without_it() {
    let plain = "fn surface(at: At, plain: Surface) -> Surface { return plain; }";
    let around = "fn surface(at: At, plain: Surface) -> Surface {
        var out = plain;
        out.glow = light_from(at, at.normal);
        return out;
    }";
    let frame = things(BTreeMap::new());
    let refused = [
        MaterialArt { sees_behind: true, ..material(plain) },
        MaterialArt { fills: true, ..material(plain) },
        material(around),
    ];
    for it in refused {
        let art = art_of(it);
        assert_eq!(Judge::leaves_out(&frame, &art), ["the material own"]);
        let seen = Judge::seen_part(&frame, &art);
        assert_eq!((seen.items.len(), seen.coats.len()), (2, 0));
        assert!(Judge::leaves_out(&seen, &art).is_empty());
    }
    let seen = Judge::seen_part(&frame, &art_of(material(plain)));
    assert_eq!((seen.items.len(), seen.coats.len()), (0, 2));
}
