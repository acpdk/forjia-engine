//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use forja_render::{Art, Frame, Item, PlacedLamp, Quality, Renderer};
use forja_schema::{Camera, Fog, Lamp, Look, Projection, Shape, SlowThing, Sun};

const SIDE: u32 = 120;

fn item(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [0.8, 0.5, 0.3] }
}

/// A box over a floor, with nothing but the plain light of the sun.
fn plain() -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: [3.0, 3.0, 5.0], target: [0.0; 3], projection };
    let items = vec![item([0.0, -0.5, 0.0], [9.0, 1.0, 9.0]), item([0.0, 0.5, 0.0], [1.0; 3])];
    Frame { items, ..Frame::new(camera, [0.1; 3]) }
}

fn lamp(x: f32) -> PlacedLamp {
    let lamp = Lamp { color: [3.0; 3], reach: 6.0, shadows: true, ..Lamp::default() };
    PlacedLamp { lamp, item: item([x, 1.5, 1.2], [0.1; 3]) }
}

#[test]
fn what_a_level_did_not_say_that_it_may_show_is_drawn_the_same_when_it_comes() {
    let fog = serde_json::from_value::<Fog>(serde_json::json!({"visibility": 20})).unwrap();
    let many = (0..70_u8).map(|it| lamp(f32::from(it) / 20.0 - 1.7)).collect();
    let look = Some(Look { mirrors: true, ..Look::default() });
    let sun = Sun { shadows: true, direction: [-0.6, 0.6, 0.5], ..Sun::default() };
    let rooms = vec![item([0.0, 2.0, 0.0], [8.0, 6.0, 8.0])];
    let later = [
        (Some(SlowThing::Lamps), Frame { lamps: vec![lamp(1.0)], ..plain() }),
        (Some(SlowThing::SunShadows), Frame { sun, ..plain() }),
        (Some(SlowThing::Rooms), Frame { rooms, ..plain() }),
        (Some(SlowThing::Fog), Frame { fog: Some(fog), ..plain() }),
        (None, Frame { look: look.clone(), ..plain() }),
        (Some(SlowThing::Lamps), Frame { lamps: many, look, ..plain() }),
    ];
    let draw = |renderer: &Renderer, frame: &Frame| {
        let frame = Frame { quality: Quality::of(frame), ..frame.clone() };
        renderer.render(&frame, SIDE, SIDE).unwrap().rgba
    };
    let level = |may_show: Option<&[SlowThing]>| {
        let may_show = may_show.map(|it| it.iter().copied().collect());
        Art { may_show, ..Art::default() }
    };
    let game = |may_show| {
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&level(may_show)).unwrap();
        renderer
    };
    let whole = game(None);
    let before = draw(&whole, &plain());
    for (thing, frame) in &later {
        let right = draw(&whole, frame);
        assert!(right != before, "{thing:?} is seen");
        for said in [&[][..], thing.as_slice()] {
            let renderer = game(Some(said));
            assert!(draw(&renderer, &plain()) == before, "without {thing:?} after {said:?}");
            assert!(draw(&renderer, frame) == right, "{thing:?} after {said:?}");
        }
        let mut renderer = game(Some(&[]));
        renderer.load(&level(Some(thing.as_slice()))).unwrap();
        assert!(draw(&renderer, frame) == right, "{thing:?} in the next level");
    }
}
