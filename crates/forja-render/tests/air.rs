//! Fog, exposure and glow.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Texture, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedModel, PlacedSprite, Renderer, SheetArt};
use forja_schema::{
    Animation, Camera, Colors, Fog, Look, Pixels, Projection, Shape, Sheet, Sprite, Sun,
};
use glam::{Quat, Vec3};

const SIDE: u32 = 64;
const RED: [f32; 3] = [1.0, 0.0, 0.0];

/// A flat thing that faces the camera at `position`, with sides of `side` metres.
fn wall(position: [f32; 3], side: f32) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item {
        id: 0,
        shape: Shape::Box,
        position,
        rotation,
        size: [side, side, 0.001],
        color: [1.0; 3],
    }
}

/// From 0, 0, 0 towards -z. Without a sun, what faces the camera has the light `ambient`.
fn ahead(items: Vec<Item>, ambient: [f32; 3]) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient, ..Sun::default() };
    Frame { items, sun, ..Frame::new(camera, [0.0; 3]) }
}

fn fog(visibility: f32, height: Option<f32>) -> Option<Fog> {
    Some(Fog { visibility, color: Some(RED), height, lit: false })
}

fn draw_with(art: &Art, frame: &Frame, side: u32) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, side, side).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

fn center(frame: &Frame) -> [u8; 3] {
    pixel(&draw_with(&Art::default(), frame, SIDE), SIDE / 2, SIDE / 2)
}

/// The byte of an amount of light.
fn byte(light: f32) -> u8 {
    let srgb =
        if light < 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (srgb * 255.0).round() as u8
}

/// The amount of light of a byte.
fn to_light(byte: u8) -> f32 {
    let srgb = f32::from(byte) / 255.0;
    if srgb < 0.040_45 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
}

fn assert_near(found: [u8; 3], expected: [f32; 3], what: &str) {
    let expected = expected.map(byte);
    let is_near = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
    assert!(is_near, "{what}: {found:?} is not {expected:?}");
}

/// White seen through a red fog of which `clear` is not seen.
fn faded(clear: f32) -> [f32; 3] {
    [1.0, clear, clear]
}

#[test]
fn fog_hides_what_is_far_and_nothing_without_it() {
    let mut frame = ahead(vec![wall([0.0, 0.0, -20.0], 9.0)], [1.0; 3]);
    assert_eq!(center(&frame), [255; 3]);
    for (visibility, clear) in [(20.0, 0.05), (40.0, 0.223), (200.0, 0.741)] {
        frame.fog = fog(visibility, None);
        assert_near(center(&frame), faded(clear), "flat");
        frame.camera.projection = Projection::Perspective { fov_degrees: 40.0 };
        assert_near(center(&frame), faded(clear), "with depth");
        frame.camera.projection = Projection::Orthographic { height: 4.0 };
    }
    // Without a colour it is the one behind everything.
    frame.background = [0.0, 1.0, 0.0];
    frame.fog = Some(Fog { visibility: 20.0, color: None, height: None, lit: false });
    assert_near(center(&frame), [0.05, 1.0, 0.05], "background");
}

#[test]
fn fog_with_a_height_is_thinner_upwards() {
    // Looks along the ground, from 5 metres high, and from 20 metres straight down.
    let mut frame = ahead(vec![wall([0.0, 0.0, -20.0], 60.0)], [1.0; 3]);
    frame.fog = fog(20.0, Some(5.0));
    assert_near(center(&frame), faded(0.05), "along the ground");
    (frame.camera.position[1], frame.camera.target[1]) = (5.0, 5.0);
    assert_near(center(&frame), faded(0.332), "higher");
    let mut floor = wall([0.0; 3], 60.0);
    floor.rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2).to_array();
    frame.items = vec![floor];
    (frame.camera.position, frame.camera.target) = ([0.0, 20.0, 0.01], [0.0; 3]);
    assert_near(center(&frame), faded(0.479), "from above");
}

#[test]
fn fog_covers_models_and_sprites_too() {
    let mut frame = ahead(Vec::new(), [1.0; 3]);
    frame.fog = fog(20.0, None);
    let item = wall([0.0, 0.0, -20.0], 3.0);

    let corner = |x, y| Vertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::Z,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [0; 4],
    };
    let vertices = vec![corner(0.0, 0.0), corner(2.0, 0.0), corner(2.0, 2.0), corner(0.0, 2.0)];
    let material = Material { unlit: true, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::ZERO, Vec3::new(2.0, 2.0, 0.0)];
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), bounds, rig: None, ignored: Vec::new() };

    let animation = Animation { cells: vec![0], ticks: 1, once: false };
    let sheet = Sheet {
        image: "a.png".to_string(),
        relief: None,
        smooth: false,
        lit: false,
        cell: [1, 1],
        animations: [("still".to_string(), animation)].into(),
    };
    let image = Texture { width: 1, height: 1, rgba: vec![255; 4] };
    let art = Art {
        models: [("a".to_string(), model)].into(),
        sheets: [("a".to_string(), SheetArt { sheet, image, relief: None })].into(),
        ..Art::default()
    };
    let sprite =
        Sprite { sheet: "a".to_string(), animation: "still".to_string(), start: 0, flipped: false };

    frame.models = vec![PlacedModel {
        model: "a".to_string(),
        coat: None,
        animation: None,
        expression: BTreeMap::new(),
        item,
    }];
    let middle = SIDE / 2;
    assert_near(pixel(&draw_with(&art, &frame, SIDE), middle, middle), faded(0.05), "model");
    frame.models.clear();
    frame.sprites =
        vec![PlacedSprite { sprite, item, paint: Default::default(), blocks_light: false }];
    assert_near(pixel(&draw_with(&art, &frame, SIDE), middle, middle), faded(0.05), "sprite");
}

#[test]
fn a_look_keeps_the_shape_of_what_is_brighter_than_white() {
    let shown = |light: f32, look: Option<Look>| {
        let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 9.0)], [light, light / 2.0, light / 4.0]);
        frame.look = look;
        center(&frame)
    };
    let look = |exposure| {
        Some(Look { exposure, smooth_edges: false, contact_shade: false, ..Look::default() })
    };
    assert_eq!(shown(4.0, None), [255; 3]);
    let (dim, bright) = (shown(1.0, look(1.0)), shown(4.0, look(1.0)));
    assert!(dim[0] < bright[0] && dim[2] < bright[2], "{dim:?} {bright:?}");
    assert!(bright[0] > bright[1] && bright[1] > bright[2], "it keeps its colour: {bright:?}");
    // The exposure is the same as more light.
    assert_eq!(shown(1.0, look(4.0)), bright);
    assert_eq!(shown(1.0, look(0.0)), [0; 3]);
}

#[test]
fn glow_spreads_the_light_evenly_around_bright_things() {
    let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 0.5)], [20.0; 3]);
    frame.look = Some(Look { smooth_edges: false, contact_shade: false, ..Look::default() });
    let middle = SIDE / 2;
    let sides = |image: &Image, far: u32| {
        [(far, 0), (0, far)].map(|(x, y)| {
            let after = pixel(image, middle + x, middle + y)[0];
            [after, pixel(image, middle - x.min(1) - x, middle - y.min(1) - y)[0]]
        })
    };
    let none = draw_with(&Art::default(), &frame, SIDE);
    assert_eq!(sides(&none, 8), [[0; 2]; 2]);
    frame.look =
        Some(Look { glow: 0.1, smooth_edges: false, contact_shade: false, ..Look::default() });
    let image = draw_with(&Art::default(), &frame, SIDE);
    let (near, far) = (sides(&image, 8), sides(&image, 20));
    let (first, second) = (near[0][0], far[0][0]);
    assert!(first > second && second > 0, "{near:?} {far:?}");
    for (found, expected) in [(near, first), (far, second)] {
        assert!(found.concat().iter().all(|it| it.abs_diff(expected) <= 3), "{found:?}");
    }
    // Pictures too small to be halved.
    for side in [1, 3, 5] {
        assert_eq!(draw_with(&Art::default(), &frame, side).width, side);
    }
}

#[test]
fn a_look_smooths_edges_and_keeps_the_rest() {
    let mut leaning = wall([0.0, 0.0, -2.0], 2.0);
    leaning.rotation = Quat::from_rotation_z(0.15).to_array();
    let mut frame = ahead(vec![leaning], [0.5; 3]);
    let mut shades = |smooth_edges, art: &Art| {
        frame.look = Some(Look { smooth_edges, contact_shade: false, ..Look::default() });
        let image = draw_with(art, &frame, SIDE);
        let inside = pixel(&image, SIDE / 2, SIDE / 2);
        let outside = pixel(&image, 2, 2);
        // One byte more or less is how a colour between two bytes is shown.
        let is_between = |it: &&[u8]| it[0].abs_diff(inside[0]) > 1 && it[0] != 0;
        let between = image.rgba.chunks(4).filter(is_between).count();
        (inside, outside, between)
    };
    let (inside, outside, between) = shades(false, &Art::default());
    assert_eq!((outside, between), ([0; 3], 0));
    let smooth = shades(true, &Art::default());
    assert_eq!((smooth.0, smooth.1), (inside, outside));
    // Its four sides are 32 pixels long, and one or two pixels wide where they are smoothed.
    assert!((60..260).contains(&smooth.2), "{}", smooth.2);
    let pixels = Pixels { width: SIDE, height: SIDE, palette: Vec::new() };
    assert_eq!(shades(true, &Art { pixels: Some(pixels), ..Art::default() }).2, 0, "pixel art");
}

#[test]
fn a_smooth_edge_covers_as_much_as_the_real_one() {
    // An edge that goes down one pixel every eight: each pixel of a step is a little darker.
    let mut leaning = wall([0.0, -10.0, -2.0], 20.0);
    leaning.rotation = Quat::from_rotation_z(-(0.125_f32).atan()).to_array();
    leaning.position = [-10.0 * 0.124, -10.0 * 0.992, -2.0];
    let mut frame = ahead(vec![leaning], [0.5; 3]);
    let mut column_sums = |smooth_edges| {
        frame.look = Some(Look { smooth_edges, contact_shade: false, ..Look::default() });
        let image = draw_with(&Art::default(), &frame, SIDE);
        let full = to_light(pixel(&image, SIDE / 2, SIDE - 4)[0]);
        let sum = |x| (0..SIDE).map(|y| to_light(pixel(&image, x, y)[0]) / full).sum::<f32>();
        (16..48).map(sum).collect::<Vec<f32>>()
    };
    // How far the height of the edge is from a straight line, at most.
    let error = |sums: Vec<f32>| {
        let mean = sums.iter().sum::<f32>() / sums.len() as f32;
        let line = |x: usize| mean - (x as f32 - 15.5) / 8.0;
        sums.iter().enumerate().map(|(x, sum)| (sum - line(x)).abs()).fold(0.0, f32::max)
    };
    let (rough, smooth) = (error(column_sums(false)), error(column_sums(true)));
    assert!(rough > 0.4 && smooth < 0.25, "{rough} {smooth}");
}

#[test]
fn a_look_shows_smooth_changes_of_colour_without_bands() {
    // A wall that goes away to one side, a little more covered by the fog in each column.
    let mut wall = wall([0.0, 0.0, -20.0], 9.0);
    wall.rotation = Quat::from_rotation_y(0.6).to_array();
    let mut frame = ahead(vec![wall], [0.3; 3]);
    frame.fog = Some(Fog { visibility: 100.0, color: Some([0.0; 3]), height: None, lit: false });
    // The largest step between the mean colours of a column and of the next.
    let largest_step = |frame: &Frame| {
        let image = draw_with(&Art::default(), frame, SIDE);
        let mean = |x| {
            let sum: u32 = (0..SIDE).map(|y| u32::from(pixel(&image, x, y)[1])).sum();
            sum as f32 / SIDE as f32
        };
        (1..SIDE).map(|x| (mean(x) - mean(x - 1)).abs()).fold(0.0, f32::max)
    };
    assert_eq!(largest_step(&frame), 1.0);
    frame.look = Some(Look { smooth_edges: false, contact_shade: false, ..Look::default() });
    let step = largest_step(&frame);
    assert!(step < 0.5, "{step}");
    frame.look.as_mut().unwrap().resolution = 0.5;
    let step = largest_step(&frame);
    assert!(step < 0.6, "enlarged: {step}");
}

/// What is seen of a surface that has `light`, with a look that `change` changes.
fn shown(light: [f32; 3], change: impl Fn(&mut Look)) -> [u8; 3] {
    let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 9.0)], light);
    change(frame.look.insert(Look { contact_shade: false, ..Look::default() }));
    center(&frame)
}

#[test]
fn a_look_changes_the_colour_of_the_picture() {
    let light = [0.4, 0.2, 0.1];
    for (colors, taken) in [(Colors::Natural, 0.0), (Colors::Vivid, 0.04)] {
        let shown = |change: fn(&mut Look)| {
            shown(light, |look| {
                look.colors = Some(colors);
                change(look);
            })
        };
        // The tone curve of vivid colours takes away 0.04 of what is not very dark.
        let as_written = shown(|_| ());
        assert_near(as_written, light.map(|it| it - taken), "as it is");
        let tinted = [0.2, 0.2, 0.1].map(|it| it - taken);
        assert_near(shown(|look| look.tint = [0.5, 1.0, 1.0]), tinted, "tint");
        let [red, green, blue] = shown(|look| look.saturation = 0.0);
        assert!(red == green && green == blue, "black and white: {red} {green} {blue}");
        let strong = shown(|look| look.saturation = 1.5);
        assert!(strong[0] > as_written[0] && strong[2] < as_written[2], "{strong:?}");
    }
    // What is lighter than a middle grey gets lighter, and what is darker, darker.
    let contrast = |colors, light, contrast| {
        shown(light, |look| (look.colors, look.contrast) = (Some(colors), contrast))
    };
    let vivid = |amount| contrast(Colors::Vivid, light, amount);
    let (as_written, apart, together) = (vivid(1.0), vivid(1.5), vivid(0.5));
    assert!(apart[0] > as_written[0] && apart[2] < as_written[2], "{apart:?}");
    assert!(together[0] < as_written[0] && together[2] > as_written[2], "{together:?}");
    // Natural colours keep how much there is of each one.
    let dark = [0.12, 0.06, 0.03];
    let grown: f32 = (0.2126 * 0.12 + 0.7152 * 0.06 + 0.0722 * 0.03) / 0.18;
    assert_near(contrast(Colors::Natural, dark, 1.5), dark.map(|it| it * grown.sqrt()), "natural");
}

/// The 24 colours of the chart that photographers use, as its maker publishes them for a screen: a dark
/// and a light skin, a sky, leaves and others of the real world, the pure ones, and six greys.
const CHART: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];

/// The lightness of a colour, and how green or red and how blue or yellow it is, in Oklab.
fn seen_as([red, green, blue]: [f32; 3]) -> Vec3 {
    let long = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let middle = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    Vec3::new(
        0.210_454_26 * long + 0.793_617_8 * middle - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * middle + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * middle - 0.808_675_77 * short,
    )
}

/// The mean difference between the chart in a `light` and how it is seen, in hundredths of the way from
/// black to white. An eye tells two colours from about 2.
fn chart_is_off(light: f32, colors: Colors) -> f32 {
    let off = CHART.map(|patch| {
        let light = patch.map(|byte| to_light(byte) * light);
        let seen = shown(light, |look| look.colors = Some(colors)).map(to_light);
        seen_as(seen).distance(seen_as(light)) * 100.0
    });
    off.iter().sum::<f32>() / 24.0
}

#[test]
fn natural_colours_are_the_ones_of_a_chart_in_the_light_and_in_the_shadow() {
    for light in [1.0, 0.5, 0.2] {
        let natural = chart_is_off(light, Colors::Natural);
        let vivid = chart_is_off(light, Colors::Vivid);
        println!("light {light}: natural {natural}, vivid {vivid}");
        assert!(natural < 1.0 && natural < vivid / 3.0, "{light}: {natural} and {vivid}");
    }
}

#[test]
fn strong_natural_light_gets_white_little_by_little_and_the_sky_stays_blue() {
    let natural = |color: [f32; 3], strength: f32| {
        shown(color.map(|it| it * strength), |look| look.colors = Some(Colors::Natural))
    };
    for color in [[1.0, 0.24, 0.012], [0.35, 0.6, 1.0], [1.0, 0.68, 0.5], [1.0; 3]] {
        let steps = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 32.0].map(|it| natural(color, it));
        let light =
            |[red, green, blue]: [u8; 3]| [red, green, blue].map(u32::from).iter().sum::<u32>();
        assert!(steps.windows(2).all(|it| light(it[0]) < light(it[1])), "{color:?}: {steps:?}");
        assert!(steps[6].iter().all(|it| *it > 200), "{color:?} is not white: {steps:?}");
    }
    // Fire is orange and then yellow, not pink: it always has more green than blue.
    for strength in [1.0, 2.0, 4.0] {
        let [red, green, blue] = natural([1.0, 0.24, 0.012], strength);
        assert!(red > green && green > blue + 60, "fire: {red} {green} {blue}");
    }
    let [red, green, blue] = natural([0.35, 0.6, 1.0], 1.5);
    assert!(blue > green + 15 && green > red + 25, "sky: {red} {green} {blue}");
}

#[test]
fn pixel_art_and_drawings_have_vivid_colours_and_the_rest_natural_ones() {
    let light = [0.5, 0.2, 0.06];
    let art = Art {
        pixels: Some(Pixels { width: SIDE, height: SIDE, palette: Vec::new() }),
        ..Art::default()
    };
    let draw = |art: &Art, drawn: bool, colors: Option<Colors>| {
        let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 9.0)], light);
        frame.look = Some(Look { drawn, colors, contact_shade: false, ..Look::default() });
        pixel(&draw_with(art, &frame, SIDE), SIDE / 2, SIDE / 2)
    };
    let (natural, vivid) = (Some(Colors::Natural), Some(Colors::Vivid));
    let plain = Art::default();
    for (art, drawn, usual, other) in [
        (&plain, false, natural, vivid),
        (&plain, true, vivid, natural),
        (&art, false, vivid, natural),
    ] {
        assert_eq!(draw(art, drawn, None), draw(art, drawn, usual));
        assert_ne!(draw(art, drawn, None), draw(art, drawn, other));
    }
}
