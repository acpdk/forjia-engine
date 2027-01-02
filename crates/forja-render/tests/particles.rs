//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use std::collections::BTreeMap;

use forja_render::{Art, Frame, Item, PlacedEffect, PlacedLamp, RenderError, Renderer, SheetArt};
use forja_schema::{
    Animation, Camera, Effect, EffectImage, Emitter, Fog, Lamp, Look, Matter, Pixels, Projection,
    Shape, Sheet, Sun, parse_scene,
};

const SIDE: u32 = 64;
const GREY: [f32; 3] = [0.51; 3];

fn item(z: f32) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0, 0.0, z],
        rotation,
        size: [0.001; 3],
        color: [1.0; 3],
    }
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
        ragged: 0.0,
        stretch: 1.0,
        lit: false,
        drag: 0.0,
        swirl: 0.0,
        trail: false,
        image: None,
        spin: [0.0; 2],
        made_of: Matter::Puffs,
        wind: 0.0,
        with: Vec::new(),
        above: 0.0,
        within: 1.0,
        wait: 0.0,
        grows: false,
        begun: false,
    }
}

fn frame(places: &[(&str, f32)]) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let placed = |(name, z): &(&str, f32)| PlacedEffect {
        layer: 0,
        emitter: Emitter { effect: name.to_string(), start: 0 },
        item: item(*z),
        seed: 0,
        trail: Vec::new(),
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
fn the_highest_layer_is_on_top_of_what_is_nearer() {
    let effects = [("red", puff([1.0, 0.0, 0.0], false)), ("blue", puff([0.0, 0.0, 1.0], false))];
    let mut frame = frame(&[("red", -1.0), ("blue", 0.0)]);
    frame.effects[0].layer = 1;
    let red = draw(&effects, &frame).unwrap()[0];
    assert!(red[0] > 250 && red[2] < 30, "{red:?}");
    frame.items = vec![Item { size: [9.0, 9.0, 0.1], color: [0.0; 3], ..item(2.0) }];
    assert!(draw(&effects, &frame).unwrap()[0][0] > 250, "over what is solid");
    frame.effects[0].layer = -1;
    assert_eq!(draw(&effects, &frame).unwrap()[0], [0; 3], "behind what is solid");
    frame.items.clear();
    let blue = draw(&effects, &frame).unwrap()[0];
    assert!(blue[2] > 250 && blue[0] < 30, "{blue:?}");
}

/// The picture of one effect in the middle.
fn picture(effect: Effect, change: impl Fn(&mut Frame)) -> Vec<[u8; 3]> {
    let mut frame = frame(&[("a", 0.0)]);
    change(&mut frame);
    let mut renderer = Renderer::new().unwrap();
    let effects = [("a".to_string(), effect)].into();
    renderer.load(&Art { effects, ..Art::default() }).unwrap();
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    image.rgba.chunks(4).map(|it| [it[0], it[1], it[2]]).collect()
}

fn at(picture: &[[u8; 3]], x: u32, y: u32) -> [u8; 3] {
    picture[(y * SIDE + x) as usize]
}

#[test]
fn a_ragged_puff_loses_parts_that_change_with_time() {
    let red = puff([1.0, 0.2, 0.0], false);
    let reds = |picture: &[[u8; 3]]| picture.iter().filter(|it| it[0] > 200).count();
    let round = picture(red.clone(), |_| {});
    let ragged = Effect { ragged: 1.0, ..red };
    let young = picture(ragged.clone(), |_| {});
    let old = picture(ragged.clone(), |frame| frame.tick = 3_000);
    assert!(reds(&young) > 20 && reds(&young) < reds(&round), "{}", reds(&young));
    assert!(young != old);
    assert!(young == picture(ragged, |_| {}), "the same tick shows the same");
    // It is not the same to each side, as a round one is.
    let sides = |picture: &[[u8; 3]]| {
        let pairs = (0..SIDE).flat_map(|y| (0..SIDE / 2).map(move |x| (x, y)));
        let differs = |(x, y): &(u32, u32)| {
            at(picture, *x, *y)[0].abs_diff(at(picture, SIDE - 1 - x, *y)[0]) > 8
        };
        pairs.filter(differs).count()
    };
    assert_eq!(sides(&round), 0);
    assert!(sides(&young) > 50, "{}", sides(&young));
}

#[test]
fn a_long_puff_goes_along_its_way() {
    let going = Effect { stretch: 4.0, size: [0.5; 2], speed: [0.001; 2], ..puff([1.0; 3], false) };
    for (direction, across, up) in [([0.0, 1.0, 0.0], false, true), ([1.0, 0.0, 0.0], true, false)]
    {
        let shown = picture(Effect { direction, ..going.clone() }, |_| {});
        // Half a metre from the middle: the puff is 2 metres long and half wide.
        let is_there = |x, y| at(&shown, x, y)[0] > 200;
        assert_eq!([is_there(40, 32), is_there(32, 24)], [across, up], "{direction:?}");
    }
    // What goes towards the camera is seen from its end.
    let shown = picture(Effect { direction: [0.0, 0.0, 1.0], ..going }, |_| {});
    assert_eq!([at(&shown, 40, 32), at(&shown, 32, 24)], [[189; 3]; 2]);
}

#[test]
fn light_falls_on_a_lit_puff() {
    let smoke = Effect { lit: true, ..puff([0.5; 3], false) };
    let from = |direction: [f32; 3], color: f32| {
        let sun = Sun {
            direction,
            color: [color; 3],
            ambient: [0.0; 3],
            shadows: false,
            ..Sun::default()
        };
        picture(smoke.clone(), |frame| {
            frame.sun = sun.clone();
            frame.background = [0.0; 3];
        })
    };
    assert!(at(&from([1.0, 0.0, 0.0], 0.0), 32, 32)[0] < 10);
    let right = from([1.0, 0.0, 0.0], 1.0);
    let left = from([-1.0, 0.0, 0.0], 1.0);
    let [near, far] = [42, 21].map(|x| at(&right, x, 32)[0]);
    assert!(near > far + 12, "{near} {far}");
    assert!(at(&left, 21, 32)[0] > at(&left, 42, 32)[0] + 12);
    // A lamp too.
    let lamp = Lamp { color: [4.0; 3], reach: 9.0, ..Lamp::default() };
    let lit = picture(smoke, |frame| {
        frame.sun = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
        frame.lamps = vec![PlacedLamp { lamp: lamp.clone(), item: item(2.0) }];
    });
    assert!(at(&lit, 32, 32)[0] > 60, "{:?}", at(&lit, 32, 32));
}

#[test]
fn a_puff_ends_softly_where_it_meets_a_wall() {
    // The wall is black and the puff white, at these metres in front of it.
    let white = |away: f32| {
        let wall = Item { size: [9.0, 9.0, 1.0], color: [0.0; 3], ..item(-0.5 - away) };
        at(&picture(puff([1.0; 3], false), |frame| frame.items = vec![wall]), 32, 32)[0]
    };
    let [touching, near, far] = [0.01, 0.2, 1.0].map(white);
    assert!(touching < 50 && near > touching + 50 && far > near + 20, "{touching} {near} {far}");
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
        frame.fog = Some(Fog { visibility: 0.1, color: None, height: None, lit: false });
        assert_eq!(draw(&effects, &frame).unwrap()[0], [189; 3], "{name}");
    }
}

#[test]
fn a_picture_with_too_many_particles_is_refused() {
    let effects = [("many", Effect { count: 10_000, ..puff(GREY, false) })];
    let refused = draw(&effects, &frame(&[("many", 0.0); 21]));
    assert!(matches!(refused, Err(RenderError::TooManyParticles)));
}

#[test]
fn a_particle_shows_each_cell_of_its_image_in_its_life() {
    // Cells of 2 x 2: red over nothing, green over nothing, and blue ones that are not used.
    let [red, green, blue, clear] =
        [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 0]];
    let rows = [[blue, blue, red, red, green, green], [blue, blue, clear, clear, clear, clear]];
    let image = Texture { width: 6, height: 2, rgba: rows.as_flattened().concat() };
    let burn = Animation { cells: vec![1, 2, 2], ticks: 9, once: false };
    let animations = [("burn".to_string(), burn)].into();
    let sheet = Sheet {
        image: String::new(),
        relief: None,
        smooth: false,
        thick: false,
        volume: 0.0,
        lit: false,
        cell: [2, 2],
        animations,
    };
    let sheets = [("a".to_string(), SheetArt { sheet, image, relief: None })].into();
    let image = EffectImage { sheet: "a".to_string(), animation: "burn".to_string() };
    let shown = Effect { image: Some(image), once: true, life: 1.0, ..puff([1.0; 3], false) };
    let effects = [("image".to_string(), shown), ("plain".to_string(), puff([1.0; 3], false))];
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { effects: effects.into(), sheets, ..Art::default() }).unwrap();
    let picture = |names: &[(&str, f32)], tick| {
        let image = renderer.render(&Frame { tick, ..frame(names) }, SIDE, SIDE).unwrap();
        let pixels: Vec<_> = image.rgba.chunks(4).map(|it| [it[0], it[1], it[2]]).collect();
        // Half a metre over the middle and under it.
        [at(&pixels, 32, 22), at(&pixels, 32, 42)]
    };
    assert_eq!(picture(&[("image", 0.0)], 0), [[255, 0, 0], [189; 3]]);
    let [mixed, under] = picture(&[("image", 0.0)], 25);
    assert!(mixed[0].abs_diff(188) < 3 && mixed[1].abs_diff(188) < 3, "{mixed:?}");
    assert_eq!(under, [189; 3]);
    assert_eq!(picture(&[("image", 0.0)], 99), [[0, 255, 0], [189; 3]]);
    // Between others without image, each keeps what is its own.
    let mixed = picture(&[("plain", -1.0), ("image", 0.0), ("plain", -2.0)], 99);
    assert_eq!(mixed[0], [0, 255, 0]);
    assert!(mixed[1][0] > 220 && mixed[1][0] == mixed[1][2], "{mixed:?}");
}

/// A fire and an explosion, as a game describes them.
fn examples() -> BTreeMap<String, Effect> {
    let scene = include_str!("../../../scripts/pictures/flames.json");
    parse_scene(scene).unwrap().effects
}

/// Every pixel of a picture of `frame`, twice as wide and high.
fn large(art: &Art, frame: &Frame) -> Vec<[u8; 3]> {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    let image = renderer.render(frame, SIDE * 2, SIDE * 2).unwrap();
    image.rgba.chunks(4).map(|it| [it[0], it[1], it[2]]).collect()
}

#[test]
fn a_fire_is_yellow_and_orange_by_day_and_by_night() {
    let mut effects = examples();
    // Smoke is white in the plain light of this picture, and mixes with what is behind.
    effects.get_mut("fire").unwrap().with.retain(|it| it != "fire_smoke");
    let art = Art { effects, ..Art::default() };
    for (background, tick) in [([0.0; 3], 300), ([0.0; 3], 333), ([0.6, 0.7, 0.8], 300)] {
        let mut frame = Frame { background, tick, ..frame(&[("fire", 0.0)]) };
        frame.effects[0].item.position = [0.0, -1.0, 0.0];
        frame.effects[0].item.size = [1.0, 0.1, 1.0];
        frame.look = Some(Look::default());
        // All that is bright and warm is a flame.
        let pixels = large(&art, &frame);
        let flames: Vec<_> = pixels.iter().filter(|[r, _, b]| *r > 235 && r - b > 60).collect();
        // About 300, and some fewer or more where a processor rounds in another way.
        assert!(flames.len() > 200, "{}", flames.len());
        // Pink has as much blue as green, or nearly. Only an edge that melts into a bright sky may.
        let pink = flames.iter().filter(|[_, g, b]| g.saturating_sub(*b) < 30).count();
        assert!(pink * 12 < flames.len(), "{pink} of {} at {tick}", flames.len());
        assert!(pixels == large(&art, &frame), "the same tick shows the same");
    }
}

#[test]
fn an_effect_shows_others_with_it_and_grows_with_its_box() {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { effects: examples(), ..Art::default() }).unwrap();
    let alive = |name, tick, width| {
        let mut frame = Frame { tick, ..frame(&[(name, 0.0)]) };
        frame.effects[0].item.size = [width; 3];
        renderer.count_particles(&frame, SIDE, SIDE)[0].unwrap()
    };
    // The first picture has the whole fire, with its smoke and its embers.
    let count = |name: &str| examples()[name].count as usize;
    let all = ["fire", "low_flames", "fire_smoke", "embers"].map(count).iter().sum::<usize>();
    let (at_first, covers) = alive("fire", 0, 1.0);
    assert!((all * 3 / 4..=all).contains(&at_first), "{at_first} of {all}");
    let (_, small) = alive("fire", 0, 0.25);
    assert!(small * 6.0 < covers && covers < 1.0, "{small} {covers}");
    // What happens once ends, later if it is larger.
    let explosion = |tick, width| alive("explosion", tick, width).0;
    assert!(explosion(10, 1.0) > count("explosion"), "it has others");
    assert_eq!([1.0, 16.0].map(|width| explosion(300, width) > 0), [false, true]);
    assert_eq!(renderer.count_particles(&frame(&[("rain", 0.0)]), SIDE, SIDE), [None]);
}

#[test]
fn large_particles_look_the_same_with_fewer_pixels() {
    let cloud =
        Effect { ragged: 1.0, size: [3.0; 2], opacity: [0.4; 2], ..puff([0.9, 0.3, 0.1], false) };
    let effects = [("a".to_string(), cloud)].into();
    let mut art = Art { effects, ..Art::default() };
    let places: Vec<_> = (0..24).map(|it| ("a", it as f32 / 24.0)).collect();
    let mut frame = frame(&places);
    for (seed, placed) in (0..).zip(&mut frame.effects) {
        placed.seed = seed;
    }
    // It covers half of them, so that its edge is seen through them.
    frame.items = vec![Item {
        size: [4.0, 9.0, 0.1],
        position: [2.0, 0.0, 0.5],
        color: [0.0; 3],
        ..item(0.0)
    }];
    let fewer = large(&art, &frame);
    // Pixel art keeps every pixel.
    art.pixels = Some(Pixels { width: SIDE * 2, height: SIDE * 2, palette: Vec::new() });
    let all = large(&art, &frame);
    let differ = |(a, b): (&[u8; 3], &[u8; 3])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let mut changes: Vec<u8> = fewer.iter().zip(&all).filter_map(differ).collect();
    changes.sort_unstable();
    let [middle, most] = [changes.len() / 2, changes.len() * 98 / 100].map(|it| changes[it]);
    assert!(changes[changes.len() - 1] > 0, "it does not use fewer pixels");
    assert!(middle <= 3 && most <= 16, "{middle} {most}");
}
