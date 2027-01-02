//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use forja_assets::{Alpha, Material, Mesh, Model, Texture, TextureUse, Vertex, Wrap};
use forja_render::{Art, Frame, Image, Item, PlacedCloth, PlacedGroup, PlacedModel, Renderer};
use forja_schema::{Camera, Cloth, Colors, Look, Pixels, Projection, Shape, Sun};
use glam::{Quat, Vec3, camera};

const SIDE: u32 = 200;
/// The box over the floor, of a metre.
const THING: Vec3 = Vec3::new(0.0, 1.0, -1.0);
const EYE: Vec3 = Vec3::new(0.3, 1.6, 4.0);

fn floor(roughness: f32) -> Model {
    let corner = |x: f32, z: f32| Vertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = vec![corner(0.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0), corner(1.0, 0.0)];
    let material = Material { metallic: 1.0, roughness, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0)];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

/// A floor with a fine relief, another in each of 128 squares to a side of its 6 metres.
fn bumpy() -> Model {
    let mut model = floor(0.2);
    let mesh = &mut model.meshes[0];
    let places = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
    for (vertex, uv) in mesh.vertices.iter_mut().zip(places) {
        vertex.uv = uv;
    }
    let chance = |at: u32| (at.wrapping_mul(2_654_435_761) >> 16) as u8 % 61;
    let rgba = (0..128 * 128).flat_map(|at| [98 + chance(at), 98 + chance(at + 77_777), 250, 255]);
    model.textures = vec![Arc::new(Texture { width: 128, height: 128, rgba: rgba.collect() })];
    let (wrap_u, wrap_v) = (Wrap::Repeat, Wrap::Repeat);
    mesh.material.normal_texture =
        Some(TextureUse { index: 0, wrap_u, wrap_v, is_pixelated: false });
    model
}

/// A floor whose red comes only from its corners.
fn painted() -> Model {
    let mut model = floor(1.0);
    let mesh = &mut model.meshes[0];
    mesh.material.metallic = 0.0;
    mesh.material.double_sided = true;
    for vertex in &mut mesh.vertices {
        vertex.color = [u16::MAX, 0, 0, u16::MAX];
    }
    model
}

fn renderer(pixels: Option<Pixels>) -> Renderer {
    let models = [("polished", 0.0), ("satin", 0.3), ("wet", 0.2), ("matt", 1.0)];
    let mut models: BTreeMap<_, _> =
        models.map(|(name, rough)| (name.to_string(), floor(rough))).into();
    let mut glass = floor(0.0);
    glass.meshes[0].material.alpha = Alpha::Blend;
    models.insert("glass".to_string(), glass);
    models.insert("bumpy".to_string(), bumpy());
    models.insert("painted".to_string(), painted());
    let mut renderer = Renderer::new().unwrap();
    let looks = vec![Look { bounced_light: true, mirrors: true, ..Look::default() }];
    renderer.load(&Art { models, pixels, looks, ..Art::default() }).unwrap();
    renderer
}

fn item(position: Vec3, size: f32, color: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position: position.into(), rotation, size: [size; 3], color }
}

/// A red box over a floor, under a grey sky that gives the only light.
fn frame(floor: &str, mirrors: bool) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: EYE.into(), target: [0.0; 3], projection };
    // Vivid colours take away what every surface reflects, so that a mirror has only what it shows.
    let colors = Some(Colors::Vivid);
    let look =
        Look { mirrors, colors, contact_shade: false, smooth_edges: false, ..Look::default() };
    Frame {
        items: vec![item(THING, 1.0, [0.5, 0.0, 0.0])],
        models: vec![PlacedModel {
            model: floor.to_string(),
            coat: None,
            animation: None,
            expression: BTreeMap::new(),
            item: item(Vec3::ZERO, 6.0, [1.0; 3]),
        }],
        sun: Sun { color: [0.0; 3], ambient: [0.5; 3], ..Sun::default() },
        look: Some(look),
        ..Frame::new(camera, [0.5; 3])
    }
}

/// The colour where a point of the scene is seen.
fn seen_at(image: &Image, point: Vec3) -> [u8; 3] {
    let view = camera::rh::view::look_at_mat4(EYE, Vec3::ZERO, Vec3::Y);
    let lens = camera::rh::proj::directx::perspective(50_f32.to_radians(), 1.0, 0.1, 1_000.0);
    let place = lens.mul_mat4(&view).project_point3(point);
    let pixel = |part: f32| ((part * 0.5 + 0.5) * SIDE as f32) as usize;
    let start = (pixel(-place.y) * SIDE as usize + pixel(place.x)) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// The middle of the front of the box, and the same as far under the floor.
fn front_and_its_reflection(image: &Image) -> [[u8; 3]; 2] {
    let front = THING + Vec3::Z * 0.5;
    [front, front * Vec3::new(1.0, -1.0, 1.0)].map(|point| seen_at(image, point))
}

#[test]
fn a_polished_floor_shows_what_is_over_it_where_it_should() {
    let renderer = renderer(None);
    let room = item(Vec3::ZERO, 12.0, [1.0; 3]);
    for rooms in [Vec::new(), vec![room]] {
        let look = |mirrors| {
            let frame = Frame { rooms: rooms.clone(), ..frame("polished", mirrors) };
            renderer.render(&frame, SIDE, SIDE).unwrap()
        };
        let [front, reflection] = front_and_its_reflection(&look(true));
        let near = front.iter().zip(reflection).all(|(a, b)| a.abs_diff(b) < 12);
        assert!(near, "{front:?} {reflection:?}");
        let [_, without] = front_and_its_reflection(&look(false));
        if rooms.is_empty() {
            assert!(without[1] > 40, "only the picture knows it: {without:?}");
        }
        // Beside the reflection of the box the floor is as it was.
        let beside = Vec3::new(2.0, 0.0, 1.0);
        let [with, without] = [true, false].map(|mirrors| seen_at(&look(mirrors), beside));
        // A room only knows more or less what is seen from its middle, and the ray knows it.
        let near = with.iter().zip(without).all(|(a, b)| a.abs_diff(b) < 6);
        assert!(near && (with == without || !rooms.is_empty()), "{with:?} {without:?}");
    }
}

#[test]
fn a_polished_floor_shows_what_is_over_it_where_things_leave_out_the_sky() {
    let renderer = renderer(None);
    let mut frame = frame("polished", true);
    // A roof over everything, with the camera under it.
    frame.items.push(item(Vec3::Y * 8.4, 12.0, [0.1; 3]));
    frame.look = frame.look.map(|look| Look { bounced_light: true, exposure: 2.0, ..look });
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    let [front, reflection] = front_and_its_reflection(&image);
    let near = front.iter().zip(reflection).all(|(a, b)| a.abs_diff(b) < 12);
    assert!(near, "{front:?} {reflection:?}");
}

#[test]
fn a_rougher_floor_blurs_what_it_shows_and_a_matt_one_shows_nothing() {
    let renderer = renderer(None);
    let look = |floor, mirrors| renderer.render(&frame(floor, mirrors), SIDE, SIDE).unwrap();
    // How fast the colour changes at the edge of the reflection.
    let sharpest = |floor| {
        let image = look(floor, true);
        let greens = |y: u32| {
            let row = &image.rgba[(y * SIDE * 4) as usize..][..SIDE as usize * 4];
            row.chunks(4).map(|pixel| pixel[1]).collect::<Vec<_>>()
        };
        let step = |row: &[u8]| row.windows(2).map(|it| it[0].abs_diff(it[1])).max().unwrap();
        // Rows of the reflection of the front of the box, far from the box.
        step(&greens(SIDE * 7 / 10))
    };
    let (polished, satin) = (sharpest("polished"), sharpest("satin"));
    assert!(satin > 0 && u32::from(satin) * 2 < u32::from(polished), "{satin} {polished}");
    assert!(look("matt", true) == look("matt", false));
}

#[test]
fn what_is_see_through_reflects_the_sky_as_without_mirrors() {
    let renderer = renderer(None);
    let look = |mirrors| renderer.render(&frame("glass", mirrors), SIDE, SIDE).unwrap();
    assert!(look(true) == look(false));
}

#[test]
fn pixel_art_has_no_reflections_of_the_picture() {
    let pixels = Pixels { width: 100, height: 100, palette: Vec::new() };
    let renderer = renderer(Some(pixels));
    let look = |mirrors| renderer.render(&frame("polished", mirrors), SIDE, SIDE).unwrap();
    assert!(look(true) == look(false));
}

/// A mirror that stands in front of the camera, under the same sky.
fn standing_mirror() -> Frame {
    let mut frame = frame("polished", true);
    frame.items.clear();
    frame.models[0].item.rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).to_array();
    frame
}

/// Whether what the middle of the mirror shows is red.
fn is_red(renderer: &Renderer, frame: &Frame) -> bool {
    let image = renderer.render(frame, SIDE, SIDE).unwrap();
    let [red, green, _] = seen_at(&image, Vec3::ZERO);
    red > 60 && u32::from(green) * 2 < u32::from(red)
}

/// Where the ray that the middle of the mirror reflects goes, behind the camera.
const BEHIND: Vec3 = Vec3::new(-0.6, -3.2, 8.0);

#[test]
fn a_mirror_shows_what_is_behind_the_camera() {
    let renderer = renderer(None);
    let red = item(BEHIND, 3.0, [0.8, 0.0, 0.0]);
    let empty = standing_mirror();
    assert!(!is_red(&renderer, &empty));

    let shape = Frame { items: vec![red], ..standing_mirror() };
    assert!(is_red(&renderer, &shape));

    let mut painted = standing_mirror();
    let turned = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).to_array();
    let white = Item { rotation: turned, color: [1.0; 3], ..red };
    let model =
        PlacedModel { model: "painted".to_string(), item: white, ..painted.models[0].clone() };
    painted.models.push(model.clone());
    assert!(is_red(&renderer, &painted));

    let corner = |x: f32, y: f32| (BEHIND + Vec3::new(x, y, 0.0)).to_array();
    let points = vec![corner(-1.5, 1.5), corner(1.5, 1.5), corner(-1.5, -1.5), corner(1.5, -1.5)];
    let cloth =
        PlacedCloth { cloth: Cloth::default(), coat: None, item: red, points, row: 2, on: None };
    let cloth = Frame { cloths: vec![cloth], ..standing_mirror() };
    assert!(is_red(&renderer, &cloth));

    // Copies are kept from one picture to the next, until they or the camera change.
    let group = |far: f32| {
        let item = Item { position: (BEHIND + Vec3::X * far).to_array(), ..white };
        let model = PlacedModel { item, ..model.clone() };
        let copies = vec![[0.0, -1.5, 0.0, 0.0, 1.0]].into();
        Frame { groups: vec![PlacedGroup { model, copies }], ..standing_mirror() }
    };
    let (near, far) = (group(0.0), group(20.0));
    let seen = [&near, &near, &far, &near].map(|it| is_red(&renderer, it));
    assert_eq!(seen, [true, true, false, true]);
}

/// A camera that walks over a floor with boxes of two colours.
fn walk(floor: &str, step: u16, resolution: f32) -> Frame {
    let mut frame = frame(floor, true);
    let along = f32::from(step) * 0.03;
    frame.camera.position[2] -= along;
    frame.camera.target[2] -= along;
    frame.items = (0..9)
        .map(|place: u8| {
            let side = f32::from(place) * 0.5 - 2.0;
            let color = if place.is_multiple_of(2) { [0.9, 0.1, 0.0] } else { [0.0, 0.1, 0.9] };
            item(Vec3::new(side, 1.0, -1.5), 0.3, color)
        })
        .collect();
    (frame.quality.steady, frame.quality.resolution) = (true, resolution);
    frame
}

/// How much each pixel of the floor before the boxes differs in another way than those beside it.
fn grain(one: &Image, other: &Image) -> f64 {
    let change = |x: usize, y: usize| {
        let place = (y * SIDE as usize + x) * 4;
        f64::from(one.rgba[place]) - f64::from(other.rgba[place])
    };
    let pixels = (110..190).flat_map(|y| (20..180).map(move |x| (x, y)));
    let beside = |x, y| (change(x - 1, y) + change(x + 1, y)) / 2.0;
    let all: Vec<_> = pixels.map(|(x, y)| (change(x, y) - beside(x, y)).abs()).collect();
    all.iter().sum::<f64>() / all.len() as f64
}

#[test]
fn what_a_rough_floor_shows_has_no_grain_while_the_camera_walks() {
    let renderer = renderer(None);
    // Each floor with what it may flicker and be wrong, and what a clean picture may, whose edges are not those of
    // the joined ones that say what is right.
    for (floor, clean, most_flicker, most_wrong) in [
        ("wet", false, 0.6, 1.25),
        ("bumpy", false, 1.3, 2.1),
        ("wet", true, 0.6, 1.4),
        ("bumpy", true, 1.3, 2.1),
    ] {
        let at = |step| walk(floor, step, 1.0);
        let next = |step| {
            let mut frame = at(step);
            (frame.quality.clean, frame.quality.steady) = (clean, !clean);
            renderer.render_next(&frame, SIDE, SIDE).unwrap()
        };
        let before = (0..20).map(next).last().unwrap();
        let (walking, still) = (next(20), renderer.render(&at(20), SIDE, SIDE).unwrap());
        let (flicker, wrong) = (grain(&walking, &before), grain(&walking, &still));
        assert!(flicker < most_flicker, "{floor}, clean: {clean}: {flicker}");
        assert!(wrong < most_wrong, "{floor}, clean: {clean}: {wrong}");
        renderer.forget();
    }
}

#[test]
fn what_moves_leaves_nothing_of_it_in_a_rough_floor() {
    let renderer = renderer(None);
    let at = |step: u16| {
        let mut frame = frame("wet", true);
        frame.items =
            vec![item(Vec3::new(f32::from(step) * 0.06 - 1.2, 1.0, -1.0), 0.6, [0.9, 0.0, 0.0])];
        frame.quality.steady = true;
        frame
    };
    let last = (0..30).map(|step| renderer.render_next(&at(step), SIDE, SIDE).unwrap()).last();
    let (last, still) = (last.unwrap(), renderer.render(&at(29), SIDE, SIDE).unwrap());
    let change = last.rgba.iter().zip(&still.rgba).map(|(a, b)| f64::from(a.abs_diff(*b)));
    let change = change.skip(110 * SIDE as usize * 4).sum::<f64>() / (90.0 * f64::from(SIDE) * 4.0);
    assert!(change < 1.8, "{change}");
}

#[test]
fn reflections_get_no_grain_when_the_resolution_changes() {
    let renderer = renderer(None);
    let last_of = |first: f32| {
        renderer.forget();
        let next = |step| {
            let resolution = if step < 20 { first } else { 0.9 };
            renderer.render_next(&walk("wet", step, resolution), SIDE, SIDE).unwrap()
        };
        (0..21).map(next).last().unwrap()
    };
    let (changed, same) = (last_of(1.0), last_of(0.9));
    let grain = grain(&changed, &same);
    assert!(grain < 0.6, "{grain}");
}
