//! The exposure that follows how bright the pictures are.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Art, Frame, Item, Renderer};
use forja_schema::{AutoExposure, Camera, Colors, Look, Pixels, Projection, Shape, Sun};
use glam::Quat;

const SIDE: u32 = 96;
const TICKS_PER_SECOND: u16 = 240;

/// A wall that fills the picture with the light `light`, and maybe one in front of a part of it.
fn wall(light: f32, front: Option<(f32, f32)>, auto_exposure: Option<AutoExposure>) -> Frame {
    let projection = Projection::Orthographic { height: 1.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    let item = |position, width, light| Item {
        id: 0,
        shape: Shape::Box,
        position,
        rotation: Quat::IDENTITY.to_array(),
        size: [width, 9.0, 0.001],
        color: [light; 3],
    };
    let mut items = vec![item([0.0, 0.0, -2.0], 9.0, light)];
    // From the left side.
    items.extend(front.map(|(share, light)| item([share / 2.0 - 0.5, 0.0, -1.0], share, light)));
    let look = Look { auto_exposure, smooth_edges: false, contact_shade: false, ..Look::default() };
    let tick_seconds = 1.0 / f32::from(TICKS_PER_SECOND);
    Frame { items, sun, look: Some(look), tick_seconds, ..Frame::new(camera, [0.0; 3]) }
}

fn auto() -> Option<AutoExposure> {
    Some(AutoExposure::default())
}

/// The mean of the green of the right side, from 0 to 255.
fn shown(rgba: &[u8]) -> f32 {
    let right = |(place, _): &(usize, &[u8])| place % SIDE as usize >= SIDE as usize * 3 / 4;
    let greens: Vec<_> =
        rgba.chunks(4).enumerate().filter(right).map(|(_, pixel)| f32::from(pixel[1])).collect();
    greens.iter().sum::<f32>() / greens.len() as f32
}

fn alone(renderer: &Renderer, frame: &Frame) -> f32 {
    shown(&renderer.render(frame, SIDE, SIDE).unwrap().rgba)
}

/// `frame` after the last one, at `tick`.
fn next(renderer: &Renderer, frame: &Frame, tick: u64) -> f32 {
    let frame = Frame { tick, ..frame.clone() };
    shown(&renderer.render_next(&frame, SIDE, SIDE).unwrap().rgba)
}

fn assert_near(found: f32, expected: f32, most: f32, what: &str) {
    assert!((found - expected).abs() <= most, "{what}: {found}, not {expected}");
}

#[test]
fn dark_and_bright_places_come_near_a_middle_grey_and_no_further_than_asked() {
    let renderer = Renderer::new().unwrap();
    // Six tenths of the way as powers of 2: 0.18 * (light / 0.18) ^ 0.4.
    for (light, near_grey) in [(0.06, 0.116), (0.18, 0.18), (0.6, 0.291)] {
        let expected = alone(&renderer, &wall(near_grey, None, None));
        let found = alone(&renderer, &wall(light, None, auto()));
        assert_near(found, expected, 2.0, &light.to_string());
    }
    // As with a fixed exposure of the most and of the least.
    let limits = AutoExposure { least: 0.5, most: 2.0, ..AutoExposure::default() };
    for (light, exposed) in [(0.02, 0.04), (0.9, 0.45), (0.0, 0.0)] {
        let expected = alone(&renderer, &wall(exposed, None, None));
        let found = alone(&renderer, &wall(light, None, Some(limits.clone())));
        assert_near(found, expected, 1.0, &light.to_string());
    }
    // `exposure` counts besides it.
    let mut frame = wall(0.18, None, auto());
    frame.look.as_mut().unwrap().exposure = 0.5;
    let half = alone(&renderer, &wall(0.09, None, None));
    assert_near(alone(&renderer, &frame), half, 1.0, "exposure");
}

#[test]
fn a_small_lamp_and_a_small_dark_corner_do_not_change_the_exposure() {
    let renderer = Renderer::new().unwrap();
    let plain = alone(&renderer, &wall(0.3, None, auto()));
    for light in [0.0, 1.0] {
        let found = alone(&renderer, &wall(0.3, Some((0.08, light)), auto()));
        assert_near(found, plain, 2.0, &light.to_string());
    }
    let half = alone(&renderer, &wall(0.3, Some((0.5, 0.0)), auto()));
    assert!(half > plain + 20.0, "a large one does: {half} {plain}");
}

#[test]
fn the_exposure_follows_the_time_of_the_game_and_not_the_number_of_pictures() {
    let mut renderer = Renderer::new().unwrap();
    let (dark, bright) = (wall(0.05, None, auto()), wall(0.6, None, auto()));
    let used = [&dark, &bright].map(|frame| alone(&renderer, frame));
    // What is seen of `to` a quarter of a second after `from`.
    let mut after = |from: &Frame, to: &Frame, pictures_per_second: u16| {
        renderer.load(&Art::default()).unwrap();
        next(&renderer, from, 0);
        let step = TICKS_PER_SECOND / pictures_per_second;
        let ticks = (1..=TICKS_PER_SECOND / 4).filter(|tick| tick % step == 0);
        ticks.map(|tick| next(&renderer, to, tick.into())).last().unwrap()
    };
    let [darken, brighten] = [(&dark, &bright), (&bright, &dark)].map(|(from, to)| {
        let found = [4, 60, 120, 240].map(|rate| after(from, to, rate));
        for one in found {
            assert_near(one, found[0], 1.0, "with other pictures per second");
        }
        found[0]
    });
    assert!(darken > used[1] + 10.0, "it is still too bright: {darken} {used:?}");
    assert!(brighten < used[0] - 10.0, "it is still too dark: {brighten} {used:?}");
    // It ends where a picture alone is, and stays there.
    for tick in [2000, 2001, 2001] {
        assert_near(next(&renderer, &dark, tick), used[0], 1.0, "in the end");
    }
}

#[test]
fn the_first_picture_of_a_level_or_after_going_back_is_already_used_to_its_light() {
    let mut renderer = Renderer::new().unwrap();
    let (dark, bright) = (wall(0.05, None, auto()), wall(0.6, None, auto()));
    let used = alone(&renderer, &dark);
    next(&renderer, &bright, 100);
    assert!(next(&renderer, &dark, 101) < used - 10.0, "one that follows is not");
    next(&renderer, &bright, 102);
    assert_near(alone(&renderer, &dark), used, 0.0, "alone");
    next(&renderer, &bright, 103);
    assert_near(next(&renderer, &dark, 50), used, 0.0, "going back");
    next(&renderer, &bright, 104);
    renderer.load(&Art::default()).unwrap();
    assert_near(next(&renderer, &dark, 105), used, 0.0, "another level");
}

#[test]
fn it_works_with_pixel_art_a_steady_look_and_few_pixels() {
    let mut renderer = Renderer::new().unwrap();
    let near_grey = alone(&renderer, &wall(0.06, None, auto()));
    for change in [
        (|it| it.quality.steady = true) as fn(&mut Frame),
        |it| it.quality.resolution = 0.5,
        |it| it.look.as_mut().unwrap().glow = 0.1,
    ] {
        let mut frame = wall(0.06, None, auto());
        change(&mut frame);
        assert_near(alone(&renderer, &frame), near_grey, 1.0, &format!("{:?}", frame.look));
    }
    // Pixel art has vivid colours unless it asks for others.
    let mut vivid = wall(0.06, None, auto());
    vivid.look.as_mut().unwrap().colors = Some(Colors::Vivid);
    let near_grey = alone(&renderer, &vivid);
    let pixels = Some(Pixels { width: SIDE / 4, height: SIDE / 4, palette: Vec::new() });
    renderer.load(&Art { pixels, ..Art::default() }).unwrap();
    assert_near(alone(&renderer, &wall(0.06, None, auto())), near_grey, 1.0, "pixel art");
}
