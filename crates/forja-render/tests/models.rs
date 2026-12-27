//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::{Alpha, Material, Mesh, Model, Texture, TextureUse, Vertex, Wrap};
use forja_render::{Frame, Image, Item, PlacedModel, RenderError, Renderer};
use forja_schema::{Camera, Projection, Shape};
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
        color: [255; 4],
    };
    let vertices = vec![corner(0.0, 0.0), corner(2.0, 0.0), corner(2.0, 2.0), corner(0.0, 2.0)];
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material };
    let bounds = [Vec3::new(50.0, 0.0, 0.0), Vec3::new(52.0, 2.0, 0.0)];
    Model { meshes: vec![mesh], textures, bounds, ignored: Vec::new() }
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
    PlacedModel { model: "sheet".to_string(), item: cube([0.0; 3], 2.0, [1.0; 3]) }
}

fn cube(position: [f32; 3], side: f32, color: [f32; 3]) -> Item {
    Item { shape: Shape::Box, position, rotation: NOT_TURNED, size: [side; 3], color }
}

fn draw(model: &Model, models: Vec<PlacedModel>, items: Vec<Item>) -> Image {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let mut renderer = Renderer::new().unwrap();
    renderer.load_models(&[("sheet".to_string(), model.clone())].into()).unwrap();
    let frame = Frame { background: [0.0, 0.0, 1.0], camera, items, models };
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
fn a_rough_model_has_the_light_of_a_box() {
    let white = cube([0.0; 3], 2.0, [0.5; 3]);
    let empty =
        sheet(Material { base_color: [0.5, 0.5, 0.5, 1.0], ..Material::default() }, Vec::new());
    let boxed = pixel(&draw(&empty, Vec::new(), vec![white]), 50, 50);
    let model = pixel(&draw(&empty, vec![placed()], Vec::new()), 50, 50);
    assert!(boxed[0].abs_diff(model[0]) < 8, "{boxed:?} {model:?}");
}

#[test]
fn relief_that_leans_towards_the_light_is_brighter() {
    let brightness = |red: u8, green: u8, rotation| {
        let material = Material { normal_texture: first_texture(), ..Material::default() };
        let model = sheet(material, vec![texture(1, &[[red, green, 230, 255]])]);
        let mut place = placed();
        place.item.color = [0.5; 3];
        place.item.rotation = rotation;
        pixel(&draw(&model, vec![place], Vec::new()), 50, 50)[0]
    };
    // The light comes from above and from the right.
    assert!(brightness(128, 200, NOT_TURNED) > brightness(128, 128, NOT_TURNED));
    assert!(brightness(128, 128, NOT_TURNED) > brightness(128, 56, NOT_TURNED));
    assert!(brightness(200, 128, NOT_TURNED) > brightness(56, 128, NOT_TURNED));
    // Turned half a turn in its plane, what leaned up leans down.
    let turned = Quat::from_rotation_z(std::f32::consts::PI).to_array();
    assert!(brightness(128, 56, turned) > brightness(128, 200, turned));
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

#[test]
fn a_far_texture_shows_the_average_of_its_colours() {
    let (black, white) = ([0, 0, 0, 255], [255; 4]);
    let pixels: Vec<_> =
        (0..64 * 64).map(|at| if (at + at / 64) % 2 == 0 { black } else { white }).collect();
    let material = Material { base_texture: first_texture(), ..unlit([1.0; 4]) };
    let model = sheet(material, vec![texture(64, &pixels)]);
    let mut place = placed();
    place.item.size = [0.4; 3];
    let [r, ..] = pixel(&draw(&model, vec![place], Vec::new()), 50, 50);
    // Half the light is 188 in sRGB.
    assert!((180..196).contains(&r), "{r}");
}

#[test]
fn a_picture_with_too_many_triangles_is_refused() {
    let mut model = sheet(unlit([1.0; 4]), Vec::new());
    model.meshes[0].indices = [0, 1, 2].repeat(1_000);
    let mut renderer = Renderer::new().unwrap();
    renderer.load_models(&[("sheet".to_string(), model)].into()).unwrap();
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let models = vec![placed(); 50_001];
    let frame = Frame { background: [0.0; 3], camera, items: Vec::new(), models };
    assert!(matches!(renderer.render(&frame, 8, 8), Err(RenderError::TooMuch)));
}
