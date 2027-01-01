//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod ball;

use std::collections::BTreeMap;
use std::sync::Arc;

use ball::ball;
use forja_assets::{Alpha, Material, Mesh, Model, Texture, TextureUse, Vertex, Wrap};
use forja_render::{
    Art, Frame, Image, Item, PlacedLamp, PlacedModel, Quality, RenderError, Renderer,
};
use forja_schema::{Camera, Lamp, Look, Projection, Shape, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 100;
const BLUE: [u8; 3] = [0, 0, 255];
const NOT_TURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A sheet 2 wide and 2 high that looks at +z, away from the origin of its file.
fn sheet(material: Material, textures: Vec<Texture>) -> Model {
    let corner = |x: f32, y: f32| Vertex {
        position: Vec3::new(50.0 + x, y, 0.0),
        normal: Vec3::Z,
        uv: [x / 2.0, 1.0 - y / 2.0],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = vec![corner(0.0, 0.0), corner(2.0, 0.0), corner(2.0, 2.0), corner(0.0, 2.0)];
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::new(50.0, 0.0, 0.0), Vec3::new(52.0, 2.0, 0.0)];
    Model {
        meshes: vec![mesh],
        textures: textures.into_iter().map(Arc::new).collect(),
        rig: None,
        bounds,
        ignored: Vec::new(),
    }
}

fn unlit(color: [f32; 4]) -> Material {
    Material { base_color: color, unlit: true, ..Material::default() }
}

fn texture(width: u32, pixels: &[[u8; 4]]) -> Texture {
    let height = pixels.len() as u32 / width;
    Texture { width, height, rgba: pixels.concat() }
}

fn first_texture() -> Option<TextureUse> {
    let wrap = Wrap::Repeat;
    Some(TextureUse { index: 0, wrap_u: wrap, wrap_v: wrap, is_pixelated: true })
}

/// A sheet named `sheet` that fills the middle half of the picture.
fn placed() -> PlacedModel {
    PlacedModel {
        model: "sheet".to_string(),
        coat: None,
        animation: None,
        expression: BTreeMap::new(),
        item: cube([0.0; 3], 2.0, [1.0; 3]),
    }
}

fn cube(position: [f32; 3], side: f32, color: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position, rotation: NOT_TURNED, size: [side; 3], color }
}

fn load(renderer: &mut Renderer, sheet: Model) {
    let models = [("sheet".to_string(), sheet)].into();
    renderer.load(&Art { models, ..Art::default() }).unwrap();
}

fn draw(model: &Model, models: Vec<PlacedModel>, items: Vec<Item>) -> Image {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let mut renderer = Renderer::new().unwrap();
    load(&mut renderer, model.clone());
    let frame = Frame { items, models, ..Frame::new(camera, [0.0, 0.0, 1.0]) };
    renderer.render(&frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_texture_is_not_turned_and_keeps_its_exact_colours() {
    let (red, green) = ([200, 0, 0, 255], [0, 100, 0, 255]);
    let (grey, white) = ([90, 90, 90, 255], [255; 4]);
    let material = Material { base_texture: first_texture(), ..unlit([1.0; 4]) };
    let model = sheet(material, vec![texture(2, &[red, green, grey, white])]);
    let image = draw(&model, vec![placed()], Vec::new());
    for (x, y, expected) in [(35, 35, red), (65, 35, green), (35, 65, grey), (65, 65, white)] {
        assert_eq!(pixel(&image, x, y), expected[..3], "{x} {y}");
    }
    assert_eq!(pixel(&image, 20, 50), BLUE);
}

#[test]
fn models_that_share_a_texture_keep_each_its_own_look() {
    // Large enough for the graphics card to compress it where it is not pixel art.
    let colours: Vec<_> = (0..512 * 512).map(|it| [(it % 251) as u8, 90, 20, 255]).collect();
    let image = Arc::new(texture(512, &colours));
    let with = |is_pixelated, wrap_u| {
        let used = first_texture().map(|it| TextureUse { is_pixelated, wrap_u, ..it });
        let model = sheet(Material { base_texture: used, ..unlit([1.0; 4]) }, Vec::new());
        Model { textures: vec![Arc::clone(&image)], ..model }
    };
    let names = ["exact", "smooth", "again"];
    let models = [with(true, Wrap::Clamp), with(false, Wrap::Repeat), with(true, Wrap::Clamp)];
    let draw_from = |models: &[(&str, &Model)], name: &str| {
        let mut renderer = Renderer::new().unwrap();
        let all = models.iter().map(|(name, it)| (name.to_string(), (*it).clone())).collect();
        renderer.load(&Art { models: all, ..Art::default() }).unwrap();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let placed = PlacedModel { model: name.into(), ..placed() };
        let frame = Frame { models: vec![placed], ..Frame::new(camera, [0.0, 0.0, 1.0]) };
        renderer.render(&frame, SIDE, SIDE).unwrap().rgba
    };
    let together: Vec<_> = names.into_iter().zip(&models).collect();
    for (name, model) in &together {
        assert!(draw_from(&together, name) == draw_from(&[(name, model)], name), "{name}");
    }
}

#[test]
fn a_model_fits_centred_in_its_box_without_changing_its_proportions() {
    let mut place = placed();
    place.item.size = [3.0, 1.0, 1.0];
    place.item.position = [0.5, 0.0, 0.0];
    let image = draw(&sheet(unlit([1.0; 4]), Vec::new()), vec![place.clone()], Vec::new());
    // 25 pixels a metre: from 0 to 1 metre across, half a metre up and down.
    for (x, y, is_inside) in
        [(52, 50, true), (73, 50, true), (47, 50, false), (78, 50, false), (62, 35, false)]
    {
        assert_eq!(pixel(&image, x, y) == [255; 3], is_inside, "{x} {y}");
    }
    // Seen from its edge, a sheet has no width.
    place.item.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array();
    let image = draw(&sheet(unlit([1.0; 4]), Vec::new()), vec![place], Vec::new());
    assert_eq!(pixel(&image, 55, 50), BLUE);
}

#[test]
fn the_colour_of_the_entity_tints_the_model() {
    let mut place = placed();
    place.item.color = [1.0, 0.0, 0.0];
    let image = draw(&sheet(unlit([1.0; 4]), Vec::new()), vec![place], Vec::new());
    assert_eq!(pixel(&image, 50, 50), [255, 0, 0]);
}

#[test]
fn a_model_that_is_not_loaded_is_drawn_as_its_box() {
    let mut place = placed();
    place.model = "other".to_string();
    let image = draw(&sheet(unlit([1.0; 4]), Vec::new()), vec![place], Vec::new());
    let [r, g, b] = pixel(&image, 50, 50);
    assert!(r > 100 && r == g && g == b);
}

#[test]
fn only_a_double_sided_surface_is_seen_from_behind() {
    let mut place = placed();
    place.item.rotation = Quat::from_rotation_y(std::f32::consts::PI).to_array();
    for double_sided in [false, true] {
        let model = sheet(Material { double_sided, ..unlit([1.0; 4]) }, Vec::new());
        let image = draw(&model, vec![place.clone()], Vec::new());
        assert_eq!(pixel(&image, 50, 50) == [255; 3], double_sided);
    }
}

#[test]
fn transparency_is_ignored_cut_or_mixed_as_the_material_says() {
    let red = cube([0.0, 0.0, -2.0], 1.0, [1.0, 0.0, 0.0]);
    let center = |alpha, opacity| {
        let model = sheet(Material { alpha, ..unlit([0.0, 1.0, 0.0, opacity]) }, Vec::new());
        pixel(&draw(&model, vec![placed()], vec![red]), 50, 50)
    };
    assert_eq!(center(Alpha::Opaque, 0.3), [0, 255, 0]);
    assert_eq!(center(Alpha::Mask(0.5), 0.6), [0, 255, 0]);
    assert_eq!(center(Alpha::Mask(0.5), 0.4)[1], 0);
    let [r, g, _] = center(Alpha::Blend, 0.5);
    assert!(r > 50 && (180..200).contains(&g), "{r} {g}");
}

#[test]
fn see_through_models_are_mixed_from_far_to_near() {
    let model = sheet(Material { alpha: Alpha::Blend, ..unlit([1.0, 1.0, 1.0, 0.5]) }, Vec::new());
    let at = |z, color| {
        let mut place = placed();
        (place.item.position, place.item.color) = ([0.0, 0.0, z], color);
        place
    };
    let (red, green) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let first = draw(&model, vec![at(1.0, red), at(-1.0, green)], Vec::new());
    let second = draw(&model, vec![at(-1.0, green), at(1.0, red)], Vec::new());
    assert_eq!(first, second);
    let [r, g, _] = pixel(&first, 50, 50);
    assert!(r > g && g > 0);
}

#[test]
fn light_goes_through_a_see_through_surface_and_no_other() {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let mut renderer = Renderer::new().unwrap();
    let mut center = |alpha, lamp_z: Option<f32>, sun_z: f32, sun: f32| {
        load(&mut renderer, sheet(Material { alpha, ..Material::default() }, Vec::new()));
        let direction = [0.0, 0.0, sun_z];
        let sun =
            Sun { direction, color: [sun; 3], ambient: [0.0; 3], shadows: false, ..Sun::default() };
        let lamp = Lamp { color: [0.5, 0.0, 0.0], reach: 10.0, ..Lamp::default() };
        let at = |z| PlacedLamp { lamp: lamp.clone(), item: cube([0.0, 0.0, z], 0.1, [1.0; 3]) };
        let (lamps, models) = (lamp_z.map(at).into_iter().collect(), vec![placed()]);
        let frame = Frame { sun, lamps, models, ..Frame::new(camera.clone(), [0.0; 3]) };
        pixel(&renderer.render(&frame, SIDE, SIDE).unwrap(), 50, 50)
    };
    let (front, behind) = (Some(1.0), Some(-1.0));
    let (lit, through) =
        (center(Alpha::Blend, front, 1.0, 0.0), center(Alpha::Blend, behind, 1.0, 0.0));
    assert!(through[0] > 60 && through[0] < lit[0], "{through:?} {lit:?}");
    assert_eq!(through[1..], [0, 0]);
    assert_eq!(center(Alpha::Opaque, behind, 1.0, 0.0), [0; 3]);
    let (lit, through) =
        (center(Alpha::Blend, None, 1.0, 0.5), center(Alpha::Blend, None, -1.0, 0.5));
    assert!(through[0] > 60 && through[0] < lit[0], "{through:?} {lit:?}");
    assert_eq!(center(Alpha::Opaque, None, -1.0, 0.5), [0; 3]);
}

#[test]
fn a_rough_model_has_the_light_of_a_box() {
    let white = cube([0.0; 3], 2.0, [0.5; 3]);
    let empty =
        sheet(Material { base_color: [0.5, 0.5, 0.5, 1.0], ..Material::default() }, Vec::new());
    let boxed = pixel(&draw(&empty, Vec::new(), vec![white]), 50, 50);
    let model = pixel(&draw(&empty, vec![placed()], Vec::new()), 50, 50);
    assert!(boxed[0].abs_diff(model[0]) < 8, "{boxed:?} {model:?}");
}

#[test]
fn the_highlight_of_a_lamp_in_the_direction_of_the_camera_is_a_number() {
    // Rounded, the cosine between two directions that are almost the same may be more than 1.
    let mut renderer = Renderer::new().unwrap();
    load(&mut renderer, sheet(Material { roughness: 0.5, ..Material::default() }, Vec::new()));
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.3, 0.4, 1.5], target: [0.0; 3], projection };
    let lamp = Lamp { color: [1.0; 3], reach: 9.0, ..Lamp::default() };
    let lamps = vec![PlacedLamp { lamp, item: cube([0.3001, 0.4, 1.5], 0.1, [1.0; 3]) }];
    let frame = Frame { models: vec![placed()], lamps, ..Frame::new(camera, [0.0; 3]) };
    for many_lamps in [false, true] {
        let quality = Quality { steady: many_lamps, many_lamps, ..Quality::default() };
        let look = Some(Look::default());
        let light = renderer.light(&Frame { look, quality, ..frame.clone() }, SIDE, SIDE).unwrap();
        let wrong = light.iter().flatten().filter(|part| !part.is_finite()).count();
        assert_eq!(wrong, 0, "many lamps: {many_lamps}");
    }
}

/// The colour in the centre of a lit sheet of half grey, turned by `rotation`.
fn center(material: Material, textures: Vec<Texture>, normal: Vec3, rotation: Quat) -> [u8; 3] {
    let mut model = sheet(material, textures);
    model.meshes[0].vertices.iter_mut().for_each(|vertex| vertex.normal = normal);
    let mut place = placed();
    (place.item.color, place.item.rotation) = ([0.5; 3], rotation.to_array());
    pixel(&draw(&model, vec![place], Vec::new()), 50, 50)
}

#[test]
fn relief_is_the_same_as_a_leaning_surface_on_both_sides() {
    use std::f32::consts::PI;
    let turns = [Quat::IDENTITY, Quat::from_rotation_z(2.0), Quat::from_rotation_y(PI + 0.3)];
    let as_byte = |number: f32| ((number + 1.0) / 2.0 * 255.0).round() as u8;
    for lean in [Vec3::new(0.6, 0.0, 0.8), Vec3::new(0.0, 0.6, 0.8), Vec3::new(-0.36, -0.48, 0.8)] {
        for turn in turns {
            let plain = Material { double_sided: true, ..Material::default() };
            let bumped = Material { normal_texture: first_texture(), ..plain.clone() };
            let image = texture(1, &[[as_byte(lean.x), as_byte(lean.y), as_byte(lean.z), 255]]);
            let leaning = center(plain, Vec::new(), lean, turn);
            let relief = center(bumped, vec![image], Vec3::Z, turn);
            assert!(leaning[0].abs_diff(relief[0]) <= 2, "{lean} {turn}: {leaning:?} {relief:?}");
        }
    }
    // Half a turn later the other side looks at the same place, so it has the same light.
    let look = |turn| {
        let material = Material { double_sided: true, ..Material::default() };
        center(material, Vec::new(), Vec3::Z, Quat::from_rotation_x(turn))[0]
    };
    assert!(look(-1.0).abs_diff(look(PI - 1.0)) <= 1 && look(-1.0) > look(0.8));
}

#[test]
fn every_texture_and_number_of_a_material_counts() {
    let image = |pixel| vec![texture(1, &[pixel])];
    // Half way between the camera and the light, where the highlight is.
    let shiny = (Vec3::new(0.36, 0.8, 0.48).normalize() + Vec3::Z).normalize();
    let look = |material, textures| center(material, textures, shiny, Quat::IDENTITY)[0];
    let rough = look(Material::default(), Vec::new());
    let smooth = look(Material { roughness: 0.4, ..Material::default() }, Vec::new());
    assert!(smooth > rough + 20, "highlight: {smooth} {rough}");

    let mapped =
        Material { metal_rough_texture: first_texture(), metallic: 1.0, ..Material::default() };
    let from_green = look(mapped.clone(), image([255, 102, 0, 255]));
    assert!(from_green.abs_diff(smooth) <= 2, "roughness is the green: {from_green} {smooth}");
    let from_blue = look(mapped, image([0, 255, 255, 255]));
    let metal = look(Material { metallic: 1.0, ..Material::default() }, Vec::new());
    assert!(from_blue.abs_diff(metal) <= 2 && metal != rough, "metal is the blue");

    let shaded = Material { occlusion_texture: first_texture(), ..Material::default() };
    let half = Material { occlusion_strength: 0.5, ..shaded.clone() };
    let (dark, half) = (look(shaded, image([0, 255, 255, 255])), look(half, image([0; 4])));
    assert!(dark < half && half < rough, "occlusion: {dark} {half} {rough}");

    let glowing =
        Material { emissive: [1.0; 3], emissive_texture: first_texture(), ..Material::default() };
    let black = Material { base_color: [0.0, 0.0, 0.0, 1.0], ..glowing };
    let glow = center(black, image([255, 0, 0, 255]), Vec3::NEG_Z, Quat::IDENTITY);
    assert!(glow[0] > 180 && glow[1] < 80, "{glow:?}");
}

#[test]
fn the_colours_of_the_corners_multiply_the_material() {
    let mut model = sheet(unlit([1.0, 0.5, 1.0, 1.0]), Vec::new());
    model.meshes[0].vertices.iter_mut().for_each(|it| it.color = [100, u16::MAX, 0, u16::MAX]);
    let [r, g, b] = pixel(&draw(&model, vec![placed()], Vec::new()), 50, 50);
    // 100 of 65535 is too dark for a byte, but not for the eye.
    assert!(r == 5 && g.abs_diff(188) <= 1 && b == 0, "{r} {g} {b}");
}

#[test]
fn textures_repeat_mirror_or_stop_at_their_edges() {
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    for (wrap, expected) in [(Wrap::Repeat, red), (Wrap::Mirror, green), (Wrap::Clamp, green)] {
        let wrapped = first_texture().map(|it| TextureUse { wrap_u: wrap, ..it });
        let material = Material { base_texture: wrapped, ..unlit([1.0; 4]) };
        let mut model = sheet(material, vec![texture(2, &[red, green])]);
        model.meshes[0].vertices.iter_mut().for_each(|vertex| vertex.uv[0] *= 2.0);
        let image = draw(&model, vec![placed()], Vec::new());
        assert_eq!(pixel(&image, 55, 50), expected[..3], "{wrap:?}");
        let last = if wrap == Wrap::Mirror { red } else { green };
        assert_eq!(pixel(&image, 72, 50), last[..3], "{wrap:?}");
    }
}

#[test]
fn a_surface_that_gives_light_does_not_need_any() {
    let dark = Material { base_color: [0.0, 0.0, 0.0, 1.0], ..Material::default() };
    let glowing = Material { emissive: [0.0, 1.0, 0.0], ..dark.clone() };
    let center =
        |material| pixel(&draw(&sheet(material, Vec::new()), vec![placed()], Vec::new()), 50, 50);
    assert!(center(dark)[1] < 60);
    assert_eq!(center(glowing)[1], 255);
}

/// The colour of a texture `side` pixels wide seen from so far that it is one or two pixels.
fn far(side: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> [u8; 3] {
    let pixels: Vec<_> = (0..side * side).map(|it| at(it % side, it / side)).collect();
    let material = Material { base_texture: first_texture(), ..unlit([1.0; 4]) };
    let mut place = placed();
    place.item.size = [0.12; 3];
    let model = sheet(material, vec![texture(side, &pixels)]);
    pixel(&draw(&model, vec![place], Vec::new()), 50, 50)
}

#[test]
fn a_far_texture_shows_the_average_of_its_colours() {
    let stripes = |x: u32, _| if x.is_multiple_of(2) { [0, 0, 0, 255] } else { [255; 4] };
    // Half the light is 188 in sRGB.
    for side in [64, 63, 127, 255] {
        let [r, ..] = far(side, stripes);
        assert!((178..198).contains(&r), "{side}: {r}");
    }
}

#[test]
fn hidden_colours_do_not_darken_the_edges() {
    for (leaf, side) in [(1, 64), (3, 63), (20, 128)] {
        let is_leaf = |it: u32| it / leaf % 2 == 1;
        let pixels: Vec<_> =
            (0..side * side).map(|it| if is_leaf(it % side) { [255; 4] } else { [0; 4] }).collect();
        for size in [0.3, 0.8, 2.0] {
            let (base_texture, alpha) = (first_texture(), Alpha::Mask(0.4));
            let material = Material { base_texture, alpha, ..unlit([1.0; 4]) };
            let mut place = placed();
            place.item.size = [size; 3];
            let image =
                draw(&sheet(material, vec![texture(side, &pixels)]), vec![place], Vec::new());
            let colors: Vec<_> = image.rgba.as_chunks::<4>().0.iter().map(|it| it[0]).collect();
            assert!(colors.contains(&255), "{leaf} {size}");
            // Either all of a leaf or nothing of it.
            assert!(colors.iter().all(|it| [0, 255].contains(it)), "{leaf} {size}: {colors:?}");
        }
    }
}

#[test]
fn small_leaves_of_a_texture_are_still_there_from_far() {
    // Thin leaves, each of its own width and slope, that cover a quarter of the texture.
    let is_leaf = |x: u32, y: u32| {
        let leaf = (x / 16 + y / 64 * 16) * 7 % 11;
        let middle = 4.0 + leaf as f32 * 0.7;
        let from_middle = (x % 16) as f32 + 0.5 - middle;
        from_middle.abs() < 1.0 + leaf as f32 * 0.2 && (4..60).contains(&(y % 64))
    };
    let pixels: Vec<_> = (0..256 * 256).map(|it| (it % 256, it / 256)).collect();
    let share = pixels.iter().filter(|(x, y)| is_leaf(*x, *y)).count() as f32 / 65_536.0;
    let pixels: Vec<_> =
        pixels.iter().map(|(x, y)| if is_leaf(*x, *y) { [255; 4] } else { [0; 4] }).collect();
    let covered = |size: f32| {
        // Four of them, each in another place inside its pixels, as when pictures are joined.
        let places = [[-1.0, -0.99], [1.02, -1.01], [-1.01, 1.02], [1.01, 1.0]].map(|[x, y]| {
            let mut place = placed();
            place.item.size = [size; 3];
            place.item.position = [x, y, 0.0];
            place
        });
        let (base_texture, alpha) = (first_texture(), Alpha::Mask(0.5));
        let material = Material { base_texture, alpha, ..unlit([1.0; 4]) };
        let leaves = sheet(material, vec![texture(256, &pixels)]);
        let image = draw(&leaves, places.to_vec(), Vec::new());
        let light: u32 = image.rgba.as_chunks::<4>().0.iter().map(|it| u32::from(it[0])).sum();
        let side = SIDE as f32 * size / 4.0;
        light as f32 / (255.0 * side * side * 4.0)
    };
    for size in [1.9, 1.0, 0.7, 0.5] {
        let covered = covered(size);
        assert!((0.85..1.15).contains(&(covered / share)), "{size}: {covered} of {share}");
    }
}

#[test]
fn a_model_with_many_triangles_looks_the_same_however_large_it_is_seen() {
    let whole = ball(160);
    // So few in each mesh that they stay as they are.
    let mut apart = whole.clone();
    let mesh = &whole.meshes[0];
    let meshes = mesh.indices.chunks(200 * 3).map(|indices| Mesh {
        vertices: indices.iter().map(|index| mesh.vertices[*index as usize]).collect(),
        indices: (0..indices.len() as u32).collect(),
        ..Mesh { vertices: Vec::new(), ..mesh.clone() }
    });
    apart.meshes = meshes.collect();
    assert!(apart.patches().iter().all(|it| it.steps.is_empty()));
    assert!(whole.patches()[0].steps.len() > 4);
    for size in [2.0, 0.5, 0.2] {
        let mut place = placed();
        place.item.size = [size; 3];
        let [whole, apart] =
            [&whole, &apart].map(|model| draw(model, vec![place.clone()], Vec::new()));
        for (index, (a, b)) in whole.rgba.iter().zip(&apart.rgba).enumerate() {
            // At its edge a pixel may be of the ball or not.
            let (x, y) = ((index / 4) as u32 % SIDE, (index / 4) as u32 / SIDE);
            let far = Vec3::new(x as f32 - 49.5, y as f32 - 49.5, 0.0).length() / 25.0;
            let is_edge = (far - size / 2.0).abs() < 0.05;
            assert!(is_edge || a.abs_diff(*b) <= 6, "{size} {x} {y}: {a} {b}");
        }
    }
}

#[test]
fn thin_leaves_are_as_bright_together_from_far() {
    let material = || Material { double_sided: true, ..unlit([1.0; 4]) };
    let mut whole = sheet(material(), Vec::new());
    let corner = whole.meshes[0].vertices[0];
    let leaves = (0..6_000_u32).flat_map(|leaf| {
        // Numbers from 0 to 1 without order.
        let chance = |salt: u32| {
            let mixed = (leaf * 4 + salt + 1).wrapping_mul(2_654_435_769);
            (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519) as f32 / u32::MAX as f32
        };
        let turn = Quat::from_rotation_z(chance(0) * std::f32::consts::TAU);
        let (place, half) =
            (Vec3::new(chance(1) - 0.5, chance(2) - 0.5, 0.0), 0.002 + chance(3) * 0.001);
        let shape = [Vec3::X * -half, Vec3::X * half, Vec3::Y * 0.05];
        shape.map(|it| Vertex { position: place + turn * it, ..corner })
    });
    whole.meshes[0].vertices = leaves.collect();
    whole.meshes[0].indices = (0..18_000).collect();
    whole.bounds = [Vec3::new(-0.55, -0.55, 0.0), Vec3::new(0.55, 0.55, 0.0)];
    // So few in each mesh that they stay as they are.
    let mut apart = whole.clone();
    apart.meshes = whole.meshes[0]
        .vertices
        .chunks(300)
        .map(|vertices| Mesh {
            vertices: vertices.to_vec(),
            indices: (0..vertices.len() as u32).collect(),
            material: material(),
            shifts: Vec::new(),
        })
        .collect();
    assert!(apart.patches().iter().all(|it| it.steps.is_empty()));
    for size in [2.0, 1.0] {
        let mut place = placed();
        place.item.size = [size; 3];
        let [whole, apart] = [&whole, &apart].map(|model| {
            let image = draw(model, vec![place.clone()], Vec::new());
            // About linear.
            let light = image.rgba.chunks(4).map(|it| u64::from(it[0]) * u64::from(it[0]));
            light.sum::<u64>() as f64
        });
        assert!((0.85..1.15).contains(&(whole / apart)), "{size}: {whole} {apart}");
    }
}

#[test]
fn a_crowd_counts_only_the_triangles_that_it_needs() {
    // Together they have 51 million, and none is larger than a few pixels.
    let ball = ball(160);
    let count = 1_000;
    assert!(ball.triangles() * count > 50_000_000);
    let models = (0..count as u16).map(|index| {
        let (x, y) = (f32::from(index % 50), f32::from(index / 50));
        let mut place = placed();
        place.item.position = [(x - 24.5) * 0.08, (y - 9.5) * 0.08, 0.0];
        place.item.size = [0.08; 3];
        place
    });
    let image = draw(&ball, models.collect(), Vec::new());
    assert_ne!(pixel(&image, 50, 50), pixel(&image, 50, 2));
}

#[test]
fn a_picture_with_too_many_triangles_is_refused() {
    let mut model = sheet(unlit([1.0; 4]), Vec::new());
    model.meshes[0].indices = [0, 1, 2].repeat(1_000);
    let mut renderer = Renderer::new().unwrap();
    load(&mut renderer, model);
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let models = vec![placed(); 50_001];
    let frame = Frame { models, ..Frame::new(camera, [0.0; 3]) };
    assert!(matches!(renderer.render(&frame, 8, 8), Err(RenderError::TooMuch)));
}
