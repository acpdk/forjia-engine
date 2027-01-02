//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, ImageArt, Item, MaterialArt, PlacedCoat, Quality, Renderer};
use forja_schema::{Camera, Coat, Look, MaterialNumber, Projection, Shape, Sun};

const SIDE: u32 = 60;

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 1, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [0.8, 0.4, 0.2] }
}

fn material(body: &str) -> MaterialArt {
    let source = format!("fn surface(at: At, plain: Surface) -> Surface {{\n{body}\n}}\n");
    let numbers = [
        ("heat".to_string(), MaterialNumber::One(0.5)),
        ("tint".to_string(), MaterialNumber::Three([0.0, 1.0, 0.0])),
    ];
    MaterialArt {
        source,
        numbers: numbers.into(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    }
}

fn coat(numbers: &[(&str, MaterialNumber)]) -> Coat {
    let numbers = numbers.iter().map(|(name, number)| (name.to_string(), *number)).collect();
    Coat { name: "own".to_string(), numbers }
}

/// Two metres of the scene, seen from the front.
fn frame(things: &[(Coat, Item)]) -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let coats = things.iter().map(|(coat, item)| PlacedCoat {
        coat: coat.clone(),
        item: *item,
        grid: None,
    });
    Frame { coats: coats.collect(), ..Frame::new(camera, [0.0; 3]) }
}

fn draw(material: MaterialArt, frame: &Frame) -> Image {
    let art = Art { materials: [("own".to_string(), material)].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// Graphics cards round differently.
fn is_near(found: [u8; 3], expected: [u8; 3]) -> bool {
    found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2)
}

const FLAT: &str = "var out = plain; out.is_unlit = true;";

#[test]
fn a_material_that_changes_nothing_looks_like_a_plain_shape() {
    let sun = Sun { direction: [0.4, 1.0, 0.6], shadows: true, ..Sun::default() };
    for shape in [Shape::Box, Shape::Ball, Shape::Capsule] {
        let item = item(shape, [0.0; 3], [1.0; 3]);
        let with = Frame { sun: sun.clone(), ..frame(&[(coat(&[]), item)]) };
        let plain = Frame { items: vec![item], coats: Vec::new(), ..with.clone() };
        // Without shine, which a plain shape does not have.
        let without_shine = "var out = plain; out.color = plain.color; return out;";
        let [with, plain] = [with, plain].map(|frame| draw(material(without_shine), &frame));
        for (a, b) in with.rgba.iter().zip(&plain.rgba) {
            assert!(a.abs_diff(*b) <= 12, "{shape:?}: {a} {b}");
        }
        assert!(pixel(&with, [30, 30])[0] > 60);
    }
}

#[test]
fn each_thing_has_its_own_numbers() {
    let body = format!("{FLAT} out.color = at.numbers.tint * at.numbers.heat; return out;");
    let left = item(Shape::Box, [-0.5, 0.0, 0.0], [0.9; 3]);
    let right = Item { position: [0.5, 0.0, 0.0], ..left };
    let own = coat(&[("heat", 1.0.into()), ("tint", [0.0, 0.0, 1.0].into())]);
    let image = draw(material(&body), &frame(&[(coat(&[]), left), (own, right)]));
    assert!(is_near(pixel(&image, [15, 30]), [0, 188, 0]), "those of the material");
    assert_eq!(pixel(&image, [45, 30]), [0, 0, 255]);
    // One that rules wrote with other parts is as if it was not there.
    let wrong = coat(&[("tint", 1.0.into()), ("other", 1.0.into())]);
    let image = draw(material(&body), &frame(&[(wrong, left)]));
    assert!(is_near(pixel(&image, [15, 30]), [0, 188, 0]));
}

#[test]
fn a_material_knows_where_it_is_on_its_thing_and_the_time() {
    let turned = Item {
        // A quarter around z: its right is up.
        rotation: [0.0, 0.0, 0.5_f32.sqrt(), 0.5_f32.sqrt()],
        position: [0.2, 0.2, 0.0],
        ..item(Shape::Box, [0.0; 3], [1.0; 3])
    };
    let body = format!("{FLAT} out.color = vec3f(step(0, at.own.x), 0, at.seconds); return out;");
    let frame = Frame { tick: 5, tick_seconds: 0.1, ..frame(&[(coat(&[]), turned)]) };
    let image = draw(material(&body), &frame);
    let [up, down] = [[36, 14], [36, 34]].map(|at| pixel(&image, at));
    assert!(is_near(up, [255, 0, 188]) && is_near(down, [0, 0, 188]), "{up:?} {down:?}");

    // The corners of an image, with the first at the top left.
    let body = format!("{FLAT} out.color = vec3f(at.uv, 0); return out;");
    let image =
        draw(material(&body), &self::frame(&[(coat(&[]), item(Shape::Box, [0.0; 3], [2.0; 3]))]));
    let [first, last] = [[1, 1], [58, 58]].map(|at| pixel(&image, at));
    assert!(first[0] < 60 && first[1] < 60 && last[0] > 240 && last[1] > 240, "{first:?} {last:?}");
}

#[test]
fn holes_are_seen_through_and_leave_light_in_the_shadow() {
    // A screen with a hole on the right, before a white wall that the camera sees from above it.
    let body = "var out = plain; out.opacity = select(1.0, 0.0, at.own.x > 0); return out;";
    let screen = item(Shape::Box, [0.0, 0.0, 1.0], [2.0, 2.0, 0.1]);
    let wall = Item { color: [1.0; 3], ..item(Shape::Box, [0.0, 0.0, -1.0], [4.0, 4.0, 0.1]) };
    let sun = Sun {
        direction: [0.0, 0.01, 1.0],
        color: [1.0; 3],
        ambient: [0.0; 3],
        shadows: true,
        ..Sun::default()
    };
    let camera = Camera {
        position: [0.0, 3.0, 3.0],
        target: [0.0, 0.0, -0.95],
        projection: Projection::Orthographic { height: 2.0 },
    };
    let scene = Frame { camera, sun, items: vec![wall], ..frame(&[(coat(&[]), screen)]) };
    let image = draw(material(body), &scene);
    let [shaded, lit] = [[20, 32], [40, 32]].map(|at| pixel(&image, at)[0]);
    assert!(shaded < 40 && lit > 150, "{shaded} {lit}");
}

#[test]
fn a_material_is_drawn_with_everything_that_a_scene_may_turn_on() {
    let body = "var out = plain; out.metallic = 1; out.roughness = 0.1; return out;";
    let look = Look {
        mirrors: true,
        contact_shade: true,
        bounced_light: true,
        ..serde_json::from_str("{}").unwrap()
    };
    let ball = item(Shape::Ball, [0.0; 3], [1.0; 3]);
    let room = item(Shape::Box, [0.0; 3], [4.0; 3]);
    let mut scene = Frame {
        look: Some(look),
        quality: Quality { steady: true, many_lamps: true, ..Quality::default() },
        ..frame(&[(coat(&[]), ball)])
    };
    scene.rooms = vec![room];
    let art = Art {
        materials: [("own".to_string(), material(body))].into(),
        looks: scene.look.iter().cloned().collect(),
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(&scene, SIDE, SIDE).unwrap();
    scene.coats[0].item.position = [0.1, 0.0, 0.0];
    renderer.render(&scene, SIDE, SIDE).unwrap();
}

#[test]
fn a_thing_whose_material_is_not_loaded_is_drawn_plain() {
    let thing = item(Shape::Box, [0.0; 3], [1.0; 3]);
    let with = frame(&[(Coat { name: "none".to_string(), ..coat(&[]) }, thing)]);
    let plain = Frame { items: vec![thing], coats: Vec::new(), ..with.clone() };
    let [with, plain] = [with, plain].map(|frame| draw(material("return plain;"), &frame));
    assert_eq!(with.rgba, plain.rgba);
}

#[test]
fn a_material_reads_its_images_on_shapes_and_as_colours_or_numbers() {
    // Dark red on the left and full green on the right.
    let pixels = Texture { width: 2, height: 1, rgba: vec![128, 0, 0, 255, 0, 255, 0, 255] };
    let body = "var out = plain; out.is_unlit = true;
        out.color = image_at(paint, pixelated, at.uv).rgb;
        if at.own.y > 0 { out.color = vec3f(0, 0, numbers_at_level(data, soft, vec2f(0.25), 0).r); }
        return out;";
    let image = |is_color| ImageArt { image: pixels.clone(), is_color };
    let images = [("paint".to_string(), image(true)), ("data".to_string(), image(false))];
    let own = MaterialArt { images: images.into(), ..material(body) };
    assert_eq!(own.check(), Ok(()));
    let image = draw(own, &frame(&[(coat(&[]), item(Shape::Box, [0.0; 3], [2.0; 3]))]));
    assert!(is_near(pixel(&image, [15, 45]), [128, 0, 0]), "a colour comes out as it was");
    assert!(is_near(pixel(&image, [45, 45]), [0, 255, 0]));
    // A half as light is lighter on the screen.
    assert!(is_near(pixel(&image, [45, 15]), [0, 0, 188]));
}

#[test]
fn an_image_of_a_material_repeats_beyond_its_edges() {
    let pixels = Texture { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255] };
    let body = "var out = plain; out.is_unlit = true;
        out.color = image_at(paint, pixelated, at.uv * 2 - 1).rgb; return out;";
    let images = [("paint".to_string(), ImageArt { image: pixels, is_color: true })].into();
    let own = MaterialArt { images, ..material(body) };
    let image = draw(own, &frame(&[(coat(&[]), item(Shape::Box, [0.0; 3], [2.0; 3]))]));
    // The box fills the picture, so each colour takes 16 pixels.
    let found = [8, 24, 40, 56].map(|x| pixel(&image, [x, 32]));
    let [red, green] = [[255, 0, 0], [0, 255, 0]];
    assert!(found.iter().zip([red, green, red, green]).all(|(a, b)| is_near(*a, b)), "{found:?}");
}

#[test]
fn large_images_of_a_material_are_still_themselves() {
    // Large enough to be compressed where the graphics card can.
    let side = 512;
    let image = |color: [u8; 4], is_color| ImageArt {
        image: Texture { width: side, height: side, rgba: color.repeat((side * side) as usize) },
        is_color,
    };
    let images = [
        ("a".to_string(), image([200, 100, 50, 255], true)),
        ("b".to_string(), image([64, 128, 230, 255], false)),
    ];
    let body = "let numbers = numbers_at(b, soft, at.uv).rgb;
        var out = plain; out.is_unlit = true; out.color = image_at(a, soft, at.uv).rgb;
        if at.own.y > 0 { out.color = step(abs(numbers - vec3f(64, 128, 230) / 255), vec3f(0.01)); }
        return out;";
    let own = MaterialArt { images: images.into(), ..material(body) };
    let image = draw(own, &frame(&[(coat(&[]), item(Shape::Box, [0.0; 3], [2.0; 3]))]));
    assert!(is_near(pixel(&image, [30, 45]), [200, 100, 50]), "{:?}", pixel(&image, [30, 45]));
    assert_eq!(pixel(&image, [30, 15]), [255; 3], "numbers come out as they were");
}

#[test]
fn an_image_of_relief_turns_the_surface() {
    // It looks up in its image, and light comes from above.
    let relief = Texture { width: 1, height: 1, rgba: vec![128, 255, 128, 255] };
    let body =
        "var out = plain; out.normal = relief_at(at, numbers_at(relief, soft, at.uv)); return out;";
    let images = [("relief".to_string(), ImageArt { image: relief, is_color: false })].into();
    let sun =
        Sun { direction: [0.0, 1.0, 0.2], ambient: [0.0; 3], shadows: false, ..Sun::default() };
    let thing = item(Shape::Box, [0.0; 3], [2.0; 3]);
    let scene = Frame { sun, ..frame(&[(coat(&[]), thing)]) };
    let flat = draw(material("return plain;"), &scene);
    let turned = draw(MaterialArt { images, ..material(body) }, &scene);
    let [flat, turned] = [flat, turned].map(|it| pixel(&it, [30, 30])[0]);
    assert!(turned > flat.saturating_add(40), "{flat} {turned}");
}

#[test]
fn says_the_line_of_each_mistake() {
    let mistake = |source: &str| {
        let numbers = material("").numbers;
        MaterialArt {
            source: source.to_string(),
            numbers,
            images: BTreeMap::new(),
            corners: None,
            sees_behind: false,
            reads_grid: false,
            fills: false,
        }
        .check()
        .unwrap_err()
    };
    let begin = "fn surface(at: At, plain: Surface) -> Surface {\n";
    for (body, line, words) in [
        ("var out = plain;\nout.colour = vec3f(1);\nreturn out; }", Some(3), "colour"),
        ("var out = plain;\nreturn out }", Some(3), ";"),
        ("var out = plain;\n\nout.color = at.numbers.heat;\nreturn out; }", Some(4), ""),
        ("return at.numbers.cold; }", Some(2), "cold"),
        ("return plain; }\n@fragment fn other() {}", Some(3), "@"),
    ] {
        let found = mistake(&format!("{begin}{body}"));
        assert_eq!(found.line, line, "{found:?}");
        assert!(found.message.contains(words), "{found:?}");
    }
    let found = mistake("fn other() {}");
    assert!(found.message.contains("surface"), "{found:?}");
    assert_eq!(material("// Not one: @group.\nreturn plain;").check(), Ok(()));
}
