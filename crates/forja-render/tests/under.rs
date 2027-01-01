//! Light that goes into things and comes out beside. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod ball;

use std::collections::BTreeMap;

use ball::ball;
use forja_assets::Alpha;
use forja_render::{
    Art, Frame, Image, Item, MaterialArt, PlacedCoat, PlacedLamp, PlacedModel, Quality, Renderer,
};
use forja_schema::{Camera, Coat, Lamp, Projection, Shape, Sun};

const SIDE: u32 = 96;
/// Metres of the scene that a picture shows, small enough for some millimetres to be seen.
const SEEN: f32 = 0.12;

fn material(body: &str) -> MaterialArt {
    MaterialArt {
        source: format!("fn surface(at: At, plain: Surface) -> Surface {{\n{body}\n}}\n"),
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    }
}

/// White and matt, and light goes `softness` millimetres into it.
fn soft(softness: [f32; 3]) -> MaterialArt {
    let [red, green, blue] = softness;
    material(&format!(
        "var out = plain; out.color = vec3f(0.8); out.shine = 0;
        out.softness = vec3f({red:?}, {green:?}, {blue:?}); return out;"
    ))
}

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 1, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [0.8; 3] }
}

fn coated(name: &str, item: Item) -> PlacedCoat {
    PlacedCoat { coat: Coat { name: name.to_string(), numbers: BTreeMap::new() }, item, grid: None }
}

fn frame(sun: Sun) -> Frame {
    let projection = Projection::Orthographic { height: SEEN };
    let camera = Camera { position: [0.0, 0.0, 1.0], target: [0.0; 3], projection };
    Frame { sun, ..Frame::new(camera, [0.0; 3]) }
}

fn dark() -> Sun {
    Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() }
}

fn draw(materials: &[(&str, MaterialArt)], frame: &Frame) -> Image {
    let materials = materials.iter().map(|(name, it)| (name.to_string(), it.clone()));
    let mut glass = ball(24);
    let look = &mut glass.meshes[0].material;
    (look.base_color, look.alpha) = ([1.0, 1.0, 1.0, 0.5], Alpha::Blend);
    let models = [("ball".to_string(), ball(24)), ("glass".to_string(), glass)];
    let art = Art { materials: materials.collect(), models: models.into(), ..Art::default() };
    art.materials.values().for_each(|it| it.check().unwrap());
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// The pixel that shows a place, in millimetres from the middle.
fn at(image: &Image, [x, y]: [f32; 2]) -> [u8; 3] {
    let [x, y] = [x, -y].map(|it| ((it / 1000.0 / SEEN + 0.5) * SIDE as f32) as usize);
    let start = (y * SIDE as usize + x) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// Lit from the front to the left of the middle, and dark to the right.
const HALF_LIT: &str = "out.normal = select(vec3f(0, 1, 0), vec3f(0, 0, 1), at.world.x < 0);";

fn half_lit(softness: [f32; 3]) -> MaterialArt {
    let plain = soft(softness);
    let source = plain.source.replace("return out;", &format!("{HALF_LIT} return out;"));
    MaterialArt { source, ..plain }
}

fn from_front() -> Sun {
    Sun { direction: [0.0, 0.0, 1.0], color: [0.8; 3], ..dark() }
}

/// The two ways that a picture may be drawn.
fn both_ways(frame: Frame) -> [Frame; 2] {
    let clean = Quality { clean: true, ..Quality::default() };
    [Quality::default(), clean].map(|quality| Frame { quality, ..frame.clone() })
}

#[test]
fn light_comes_out_beside_where_it_went_in_and_red_the_farthest() {
    let wall = item(Shape::Box, [0.0; 3], [0.1; 3]);
    for frame in both_ways(Frame { coats: vec![coated("own", wall)], ..frame(from_front()) }) {
        let hard = draw(&[("own", half_lit([0.0; 3]))], &frame);
        let soft = draw(&[("own", half_lit([8.0, 3.0, 1.0]))], &frame);
        assert_eq!(at(&hard, [5.0, 0.0]), [0; 3]);
        let [red, green, blue] = at(&soft, [5.0, 0.0]);
        assert!(red > green + 10 && green > blue + 10, "{red} {green} {blue}");
        assert!(at(&soft, [-5.0, 0.0])[0] < at(&hard, [-5.0, 0.0])[0], "what goes out is lost");
        for far in [-40.0, 40.0] {
            for (soft, hard) in at(&soft, [far, 0.0]).into_iter().zip(at(&hard, [far, 0.0])) {
                assert!(soft.abs_diff(hard) <= 2, "{far}: {soft} {hard}");
            }
        }
    }
}

#[test]
fn light_does_not_pass_to_what_is_behind() {
    let left = item(Shape::Box, [-0.05, 0.0, 0.1], [0.1; 3]);
    let right = item(Shape::Box, [0.05, 0.0, 0.0], [0.1; 3]);
    let coats = vec![coated("own", left), coated("own", right)];
    for frame in both_ways(Frame { coats, ..frame(from_front()) }) {
        let image = draw(&[("own", half_lit([8.0, 3.0, 1.0]))], &frame);
        assert!(at(&image, [-5.0, 0.0])[0] > 100);
        assert!(at(&image, [5.0, 0.0])[0] <= 2, "{:?}", at(&image, [5.0, 0.0]));
    }
}

#[test]
fn light_goes_through_what_is_thin() {
    let behind = Sun { direction: [0.0, 0.0, -1.0], color: [4.0; 3], shadows: true, ..dark() };
    let lamp = PlacedLamp {
        item: item(Shape::Ball, [0.0, 0.0, -0.5], [0.01; 3]),
        lamp: Lamp { color: [4.0; 3], reach: 2.0, shadows: true, ..Lamp::default() },
    };
    let lit = [frame(behind), Frame { lamps: vec![lamp], ..frame(dark()) }];
    for frame in lit.into_iter().flat_map(both_ways) {
        let [thin, thick] = [0.004, 0.09].map(|deep| {
            let coats = vec![coated("own", item(Shape::Box, [0.0; 3], [0.1, 0.1, deep]))];
            at(
                &draw(&[("own", soft([8.0, 3.0, 1.0]))], &Frame { coats, ..frame.clone() }),
                [0.0; 2],
            )
        });
        assert!(thin[0] > 30 && thin[0] > thin[2] + 10, "{thin:?}");
        assert!(thick[0] <= 2, "{thick:?}");
    }
}

#[test]
fn a_material_that_light_hardly_goes_into_looks_like_one_that_it_does_not() {
    let sun = Sun { direction: [0.3, 0.5, 1.0], shadows: true, ..Sun::default() };
    let scene = |name: &str| {
        let placed = |model: &str, position, size: f32| PlacedModel {
            model: model.to_string(),
            animation: None,
            expression: BTreeMap::new(),
            coat: (model == "ball")
                .then(|| Coat { name: name.to_string(), numbers: BTreeMap::new() }),
            item: item(Shape::Box, position, [size; 3]),
        };
        Frame {
            coats: vec![coated(name, item(Shape::Ball, [-0.03, 0.0, 0.0], [0.05; 3]))],
            items: vec![item(Shape::Box, [0.0, -0.05, 0.0], [0.1, 0.02, 0.1])],
            // One of them see-through, in front of everything.
            models: vec![
                placed("ball", [0.03, 0.0, 0.0], 0.05),
                placed("glass", [0.0, 0.0, 0.1], 0.06),
            ],
            ..frame(sun.clone())
        }
    };
    let materials = [("soft", soft([0.02, 0.01, 0.01])), ("hard", soft([0.0; 3]))];
    for (soft, hard) in both_ways(scene("soft")).iter().zip(&both_ways(scene("hard"))) {
        let [soft, hard] = [soft, hard].map(|frame| draw(&materials, frame));
        let most = soft.rgba.iter().zip(&hard.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 6, "{most}");
        assert!(at(&soft, [0.0, 0.0])[0] > 20, "the glass is there");
    }
}
