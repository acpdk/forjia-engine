//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Art, Frame, Item, PlacedEffect, RenderError, Renderer};
use forja_schema::{Camera, Effect, Emitter, Fog, Projection, Shape};

const SIDE: u32 = 64;
const GREY: [f32; 3] = [0.51; 3];

fn item(z: f32) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { shape: Shape::Box, position: [0.0, 0.0, z], rotation, size: [0.001; 3], color: [1.0; 3] }
}

/// One still particle, 2 metres wide, in the middle of a picture of 4.
fn puff(color: [f32; 3], adds_light: bool) -> Effect {
    Effect {
        count: 1,
        life: 60.0,
        once: false,
        direction: [0.0, 1.0, 0.0],
        spread: 0.0,
        speed: [0.0; 2],
        gravity: [0.0; 3],
        size: [2.0; 2],
        color: [color; 2],
        opacity: [1.0; 2],
        adds_light,
    }
}

fn frame(places: &[(&str, f32)]) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let placed = |(name, z): &(&str, f32)| PlacedEffect {
        emitter: Emitter { effect: name.to_string(), start: 0 },
        item: item(*z),
        seed: 0,
    };
    let effects = places.iter().map(placed).collect();
    Frame { effects, tick: 1, tick_seconds: 0.01, ..Frame::new(camera, GREY) }
}

/// The colours in the middle of the picture and outside the particle.
fn draw(effects: &[(&str, Effect)], frame: &Frame) -> Result<[[u8; 3]; 2], RenderError> {
    let effects = effects.iter().map(|(name, effect)| (name.to_string(), effect.clone())).collect();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { effects, ..Art::default() }).unwrap();
    let image = renderer.render(frame, SIDE, SIDE)?;
    let pixel = |x: u32, y: u32| {
        let start = ((y * SIDE + x) * 4) as usize;
        image.rgba[start..start + 3].try_into().unwrap()
    };
    Ok([pixel(SIDE / 2, SIDE / 2), pixel(SIDE / 2, 12)])
}

#[test]
fn smoke_hides_and_fire_adds_its_light() {
    let red = [0.4, 0.0, 0.0];
    let effects = [("smoke", puff(red, false)), ("fire", puff(red, true))];
    // 0.4, 0.51 and 0.91 of the light, in sRGB.
    let [smoke, outside] = draw(&effects, &frame(&[("smoke", 0.0)])).unwrap();
    assert!(smoke[0].abs_diff(170) <= 2 && smoke[1] < 20, "{smoke:?}");
    assert_eq!(outside, [189; 3]);
    let [fire, outside] = draw(&effects, &frame(&[("fire", 0.0)])).unwrap();
    assert!(fire[0].abs_diff(244) <= 2 && fire[1] == 189, "{fire:?}");
    assert_eq!(outside, [189; 3]);
}

#[test]
fn the_nearest_particle_is_on_top_and_solid_things_hide_them() {
    let effects = [("red", puff([1.0, 0.0, 0.0], false)), ("blue", puff([0.0, 0.0, 1.0], false))];
    for places in [[("red", 1.0), ("blue", 0.0)], [("blue", 0.0), ("red", 1.0)]] {
        let mut frame = frame(&places);
        let [middle, _] = draw(&effects, &frame).unwrap();
        assert!(middle[0] > 250 && middle[2] < 30, "{middle:?}");
        frame.items = vec![Item { size: [9.0, 9.0, 0.1], color: [0.0; 3], ..item(2.0) }];
        assert_eq!(draw(&effects, &frame).unwrap()[0], [0; 3]);
    }
}

#[test]
fn an_effect_starts_at_its_tick_and_fog_covers_it() {
    let effects = [("a", puff([1.0; 3], true)), ("b", puff([0.0; 3], false))];
    let mut late = frame(&[("a", 0.0)]);
    late.effects[0].emitter.start = 2;
    assert_eq!(draw(&effects, &late).unwrap()[0], [189; 3]);
    late.tick = 2;
    assert_eq!(draw(&effects, &late).unwrap()[0], [255; 3]);
    for name in ["a", "b"] {
        let mut frame = frame(&[(name, 0.0)]);
        frame.fog = Some(Fog { visibility: 0.1, color: None, height: None });
        assert_eq!(draw(&effects, &frame).unwrap()[0], [189; 3], "{name}");
    }
}

#[test]
fn a_picture_with_too_many_particles_is_refused() {
    let effects = [("many", Effect { count: 10_000, ..puff(GREY, false) })];
    let refused = draw(&effects, &frame(&[("many", 0.0); 21]));
    assert!(matches!(refused, Err(RenderError::TooManyParticles)));
}
