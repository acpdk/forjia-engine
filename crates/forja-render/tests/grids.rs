//! Materials that read the grid of a thing. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_render::{Art, Frame, Image, Item, MaterialArt, PlacedCoat, PlacedGrid, Renderer};
use forja_schema::{Camera, Coat, Projection, Shape};

const SIDE: u32 = 60;

/// Two metres of the scene from the front, with two boxes of a metre side by side.
fn frame(grids: [Option<PlacedGrid>; 2]) -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let coats = [-0.5, 0.5].into_iter().zip(grids).map(|(x, grid)| {
        let rotation = [0.0, 0.0, 0.0, 1.0];
        let (position, size, color) = ([x, 0.0, 0.0], [1.0; 3], [1.0; 3]);
        let item = Item { id: 1, shape: Shape::Box, position, rotation, size, color };
        PlacedCoat { coat: Coat { name: "own".to_string(), numbers: BTreeMap::new() }, item, grid }
    });
    Frame { coats: coats.collect(), ..Frame::new(camera, [0.0; 3]) }
}

fn draw(color: &str, grids: [Option<PlacedGrid>; 2], sees_behind: bool) -> Image {
    renderer(color, sees_behind).render(&frame(grids), SIDE, SIDE).unwrap()
}

fn renderer(color: &str, sees_behind: bool) -> Renderer {
    let source = format!(
        "fn surface(at: At, plain: Surface) -> Surface {{
            let place = at.own / at.size + 0.5;
            var out = plain; out.is_unlit = true; out.color = {color}; return out; }}"
    );
    let own = MaterialArt {
        source,
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind,
        reads_grid: true,
        fills: false,
    };
    own.check().unwrap();
    let art = Art { materials: [("own".to_string(), own)].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer
}

fn pixel(image: &Image, [x, y]: [usize; 2]) -> [u8; 3] {
    let at = (y * SIDE as usize + x) * 4;
    [0, 1, 2].map(|channel| image.rgba[at + channel])
}

/// Two cells along each axis: red grows with x, green with y and blue with z.
fn corners() -> Option<PlacedGrid> {
    let cell = |it: u32| [it & 1, it >> 1 & 1, it >> 2 & 1, 1].map(|it| it as f32);
    Some(PlacedGrid { size: [2; 3], cells: (0..8).map(cell).collect() })
}

#[test]
fn each_thing_shows_its_own_grid() {
    for sees_behind in [false, true] {
        let blue = Some(PlacedGrid { size: [1; 3], cells: vec![[0.0, 0.0, 1.0, 0.0]] });
        let image = draw("cell_at(vec3i(place * grid_size())).rgb", [corners(), blue], sees_behind);
        // The left one, seen from +z: its upper right corner and its lower left one.
        assert_eq!(pixel(&image, [25, 20]), [255; 3]);
        assert_eq!(pixel(&image, [5, 40]), [0, 0, 255]);
        assert_eq!(pixel(&image, [45, 30]), [0, 0, 255], "the right one");
    }
}

#[test]
fn a_grid_may_be_another_one_in_each_picture() {
    let plain = |color: [f32; 3], width| {
        let [r, g, b] = color;
        Some(PlacedGrid { size: [width, 1, 1], cells: vec![[r, g, b, 0.0]; width as usize] })
    };
    let (red, green, blue) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let renderer = renderer("cell_at(vec3i(0)).rgb", false);
    let colors = |grids| {
        let image = renderer.render(&frame(grids), SIDE, SIDE).unwrap();
        [[15, 30], [45, 30]].map(|place| pixel(&image, place))
    };
    let (red_seen, green_seen, blue_seen) = ([255, 0, 0], [0, 255, 0], [0, 0, 255]);
    assert_eq!(colors([plain(red, 2), plain(green, 2)]), [red_seen, green_seen]);
    assert_eq!(colors([plain(green, 2), plain(blue, 2)]), [green_seen, blue_seen]);
    assert_eq!(colors([plain(blue, 3), plain(red, 2)]), [blue_seen, red_seen], "another size");
    assert_eq!(colors([None, plain(green, 3)]), [[0; 3], green_seen]);
}

#[test]
fn a_grid_changes_little_by_little_and_does_not_mix_its_sides() {
    let color = "vec3f(step(abs(grid_at(place).r - 0.5), 0.05), step(0.99, grid_at(place).r), 0)";
    let image = draw(color, [corners(), None], false);
    assert_eq!(pixel(&image, [15, 30]), [255, 0, 0], "half way");
    assert_eq!(pixel(&image, [28, 30]), [0, 255, 0], "the end of a side is only its own");
    assert_eq!(pixel(&image, [2, 30]), [0; 3]);
}

#[test]
fn what_a_grid_lacks_is_0() {
    let short = Some(PlacedGrid { size: [2, 1, 1], cells: vec![[1.0; 4]] });
    let image = draw("vec3f(1) - cell_at(vec3i(place * grid_size())).rgb", [short, None], false);
    assert_eq!(pixel(&image, [5, 30]), [0; 3]);
    assert_eq!(pixel(&image, [25, 30]), [255; 3], "a cell that is missing");
    assert_eq!(pixel(&image, [45, 30]), [255; 3], "a thing without a grid");
}
