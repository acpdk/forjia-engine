//! Materials that fill a box. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_render::{Art, Frame, Image, Item, MaterialArt, PlacedCoat, PlacedGrid, Renderer};
use forja_schema::{Camera, Coat, Projection, Shape, Sun};

const SIDE: u32 = 60;

fn item(position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    Item { id: 1, shape: Shape::Box, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color }
}

fn filled(item: Item, grid: Option<PlacedGrid>) -> PlacedCoat {
    let coat = Coat { name: "own".to_string(), numbers: BTreeMap::new() };
    PlacedCoat { coat, item, grid }
}

/// Two metres of the scene, seen from the front, without a background.
fn frame(coats: Vec<PlacedCoat>, items: Vec<Item>) -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    Frame { coats, items, ..Frame::new(camera, [0.0; 3]) }
}

fn material(body: &str) -> MaterialArt {
    MaterialArt {
        source: format!(
            "fn inside(at: At, plain: Inside) -> Inside {{\n var out = plain; {body} return out;\n}}\n"
        ),
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: true,
        fills: true,
    }
}

fn draw(body: &str, frame: &Frame) -> Image {
    let own = material(body);
    own.check().unwrap();
    let art = Art { materials: [("own".to_string(), own)].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [usize; 2]) -> [u8; 3] {
    let at = (y * SIDE as usize + x) * 4;
    [0, 1, 2].map(|channel| image.rgba[at + channel])
}

#[test]
fn what_fills_a_box_hides_more_the_deeper_it_is_and_nothing_in_front() {
    // The left half is four times as deep as the right one.
    let deep = filled(item([-0.5, 0.0, 0.0], [1.0, 2.0, 2.0], [0.0; 3]), None);
    let thin = filled(item([0.5, 0.0, 0.0], [1.0, 2.0, 0.5], [0.0; 3]), None);
    let wall = item([0.0, 0.0, -3.0], [4.0, 4.0, 0.1], [1.0; 3]);
    let front = item([0.0, 0.8, 3.0], [2.0, 0.4, 0.1], [1.0; 3]);
    let scene = frame(vec![deep, thin], vec![wall, front]);
    let clear = pixel(&draw("", &scene), [15, 30])[0];
    let image = draw("out.thick = 1;", &scene);
    let [left, right] = [15, 45].map(|x| pixel(&image, [x, 30])[0]);
    assert!(left < right && right < clear, "{left} {right} {clear}");
    assert_eq!(pixel(&image, [15, 5]), pixel(&image, [45, 5]), "in front of both");
    // Solid things cut it: half of the deep one is behind this wall.
    let half = item([0.0, 0.0, -0.05], [4.0, 4.0, 0.1], [1.0; 3]);
    let cut = draw("out.thick = 1;", &Frame { items: vec![half], ..scene });
    assert!(pixel(&cut, [15, 30])[0] > left);
}

#[test]
fn it_shows_the_grid_of_each_place_and_its_own_light() {
    // Only the upper right part has something.
    let cells = (0..8).map(|it| [if it & 3 == 3 { 9.0 } else { 0.0 }, 0.0, 0.0, 0.0]).collect();
    let grid = Some(PlacedGrid { size: [2; 3], cells });
    let scene = frame(vec![filled(item([0.0; 3], [2.0; 3], [0.0; 3]), grid)], Vec::new());
    let body = "out.thick = cell_at(vec3i((at.own / at.size + 0.5) * grid_size())).r;
        out.glow = vec3f(0, 1, 0);";
    let image = draw(body, &scene);
    assert_eq!(pixel(&image, [45, 15]), [0, 255, 0]);
    assert_eq!([[15, 15], [45, 45], [15, 45]].map(|it| pixel(&image, it)), [[0; 3]; 3]);
    // It turns with its box: a quarter around z takes that part to the upper left.
    let mut scene = scene;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    scene.coats[0].item.rotation = [0.0, 0.0, half, half];
    let image = draw(body, &scene);
    assert_eq!([[15, 15], [45, 15]].map(|it| pixel(&image, it)), [[0, 255, 0], [0; 3]]);
}

#[test]
fn light_gets_lost_inside_and_a_wall_leaves_a_shadow_there() {
    let sun =
        Sun { direction: [0.0, 1.0, 0.0], ambient: [0.0; 3], shadows: true, ..Sun::default() };
    let cloud = filled(item([0.0; 3], [2.0; 3], [0.5; 3]), None);
    let roof = item([-0.5, 1.5, 0.0], [1.0, 0.1, 2.0], [1.0; 3]);
    let scene = Frame { sun, ..frame(vec![cloud], vec![roof]) };
    let image = draw("out.thick = 2;", &scene);
    let [top, bottom, shadow] = [[50, 5], [50, 55], [8, 5]].map(|it| pixel(&image, it)[0]);
    assert!(top > bottom.saturating_add(20), "{top} {bottom}");
    assert!(top > shadow.saturating_add(20), "{top} {shadow}");
}

#[test]
fn says_what_is_wrong_in_what_fills() {
    let mistake = material("out.thick = nothing;").check().unwrap_err();
    assert_eq!(mistake.line, Some(2), "{mistake:?}");
    assert!(material("out.thick = dpdx(at.own.x);").check().is_err(), "it is not in a surface");
    let source = "fn surface(at: At, plain: Surface) -> Surface { return plain; }\n";
    let surface = MaterialArt { source: source.to_string(), ..material("") };
    assert!(surface.check().is_err());
}
