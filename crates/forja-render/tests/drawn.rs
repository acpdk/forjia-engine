//! Things that look drawn. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, Renderer};
use forja_schema::{Camera, Fog, Look, Projection, Shape, Sun};

const SIDE: u32 = 200;

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 0, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [0.5; 3] }
}

/// Seen from +z, 50 pixels a metre at a distance of 5 metres.
fn frame(items: Vec<Item>, projection: Projection) -> Frame {
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let look = Look { drawn: true, smooth_edges: false, contact_shade: false, ..Look::default() };
    Frame { items, look: Some(look), ..Frame::new(camera, [0.0; 3]) }
}

fn flat() -> Projection {
    Projection::Orthographic { height: 4.0 }
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

fn green(image: &Image, x: u32, y: u32) -> u8 {
    image.rgba[((y * image.width + x) * 4 + 1) as usize]
}

#[test]
fn in_a_drawing_light_falls_in_steps() {
    let mut frame = frame(vec![item(Shape::Ball, [0.0; 3], [3.0; 3])], flat());
    frame.sun = Sun { direction: [1.0, 0.0, 0.0], color: [1.0; 3], ambient: [0.2; 3], ..frame.sun };
    // From its dark side to the lit one, without the lines around it.
    let across = |frame: &Frame| {
        let image = draw(frame);
        (35..165).map(|x| green(&image, x, 100)).collect::<Vec<_>>()
    };
    // How many pixels have nearly the same light as the one 4 pixels before.
    let still = |row: &[u8]| row.windows(5).filter(|it| it[4].abs_diff(it[0]) <= 1).count();
    let row = across(&frame);
    let [dark, half, lit] = [row[20], row[80], row[120]];
    assert!(dark + 20 < half && half + 20 < lit, "{dark} {half} {lit}");
    assert!(still(&row) > 95, "{row:?}");
    frame.look = Some(Look { contact_shade: false, ..Look::default() });
    assert!(still(&across(&frame)) < 90);
}

#[test]
fn in_a_drawing_a_line_goes_around_what_is_in_front_and_not_on_flat_things() {
    let behind = item(Shape::Box, [0.0, 0.0, -2.0], [9.0, 9.0, 0.1]);
    let front = item(Shape::Box, [0.0; 3], [2.0, 2.0, 0.1]);
    // Its left side is at 50 pixels.
    let around = |frame: &Frame| {
        let image = draw(frame);
        [30, 49, 50, 51, 100].map(|x| green(&image, x, 100))
    };
    let mut near = frame(vec![behind, front], flat());
    let [wall, beside, line, after, middle] = around(&near);
    assert!(line + 40 < middle, "{line} {middle}");
    assert!(wall.abs_diff(beside) <= 1 && after.abs_diff(middle) <= 1, "it is on what is in front");
    near.fog = Some(Fog { visibility: 5.0, color: Some([0.5; 3]), height: None, lit: false });
    let [_, _, line, _, middle] = around(&near);
    assert!(line + 12 > middle, "the fog hides it: {line} {middle}");

    // A floor that goes away has no lines, however far each pixel is from the next.
    let floor = item(Shape::Box, [0.0, -1.0, -45.0], [200.0, 0.1, 100.0]);
    let mut floor = frame(vec![floor], Projection::Perspective { fov_degrees: 60.0 });
    let drawn = draw(&floor);
    floor.look.as_mut().unwrap().drawn = false;
    let as_it_is = draw(&floor);
    for y in 104..SIDE {
        let [a, b] = [&drawn, &as_it_is].map(|it| i16::from(green(it, 100, y)));
        let [first, second] = [&drawn, &as_it_is].map(|it| i16::from(green(it, 100, 150)));
        assert!(((a - first) - (b - second)).abs() <= 1, "{y}");
    }
}
