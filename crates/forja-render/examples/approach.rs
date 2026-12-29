//! Goes little by little towards a thing and tells whether a picture jumps, how long pictures take,
//! and how near each one is to a picture with 16 times as many pixels.
#![allow(
    clippy::disallowed_types,
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    missing_docs
)]
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use forja_assets::Model;
use forja_render::{Art, Frame, Image, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Projection, Shape, Sun};
use glam::Vec3;

fn difference(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len() as f32
}

/// Mean of squares of `side` pixels, one number for each channel.
fn shrink(image: &Image, side: u32) -> Vec<f32> {
    let (width, height) = (image.width / side, image.height / side);
    let mut out = vec![0.0; (width * height * 3) as usize];
    for y in 0..height * side {
        for x in 0..width * side {
            for channel in 0..3 {
                let from = ((y * image.width + x) * 4 + channel) as usize;
                let to = ((y / side * width + x / side) * 3 + channel) as usize;
                out[to] += f32::from(image.rgba[from]) / (side * side) as f32;
            }
        }
    }
    out
}

/// The mean of each square of 30 pixels of a picture of 480 by 270, one after another.
fn squares(image: &[f32]) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); 16 * 9];
    for (index, pixel) in image.chunks(3).enumerate() {
        out[index / 480 / 30 * 16 + index % 480 / 30].extend(pixel);
    }
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().unwrap();
    let triangles = args.next().and_then(|it| it.parse().ok()).unwrap_or(500_000);
    // A folder for some of the pictures, and anything after it to skip them.
    let folder = args.next();
    let quick = args.next().is_some();
    let start = Instant::now();
    let model = if file.ends_with(".made") {
        let text = std::fs::read_to_string(&file).unwrap();
        forja_made::Made::read(&text, 0.0).unwrap().model(triangles).unwrap()
    } else {
        let path = Path::new(&file);
        let name = path.file_name().unwrap().to_str().unwrap();
        Model::load(path.parent().unwrap(), name).unwrap()
    };
    let read = start.elapsed().as_secs_f32();
    let size = model.bounds[1] - model.bounds[0];
    let longest = size.max_element();
    let (count, bytes) = (model.triangles(), model.graphics_bytes() as f32 / 1e6);
    let mut renderer = Renderer::new().unwrap();
    let mut art = Art { models: [("it".to_string(), model)].into(), ..Art::default() };
    let start = Instant::now();
    art.prepare();
    let parts = start.elapsed().as_secs_f32();
    let start = Instant::now();
    renderer.load(&art).unwrap();
    let loaded = start.elapsed().as_secs_f32();
    let frame = |far: f32| {
        let away = Vec3::new(0.45, 0.3, 0.84).normalize() * (longest * far);
        let camera = Camera {
            position: away.to_array(),
            target: [0.0; 3],
            projection: Projection::Perspective { fov_degrees: 45.0 },
        };
        let item = Item {
            id: 0,
            shape: Shape::Box,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: size.to_array(),
            color: [1.0; 3],
        };
        let place =
            PlacedModel { model: "it".into(), animation: None, expression: BTreeMap::new(), item };
        let sun = Sun {
            direction: [-0.5, 0.7, 0.5],
            color: [2.4; 3],
            ambient: [0.35; 3],
            ..Sun::default()
        };
        Frame { models: vec![place], sun, ..Frame::new(camera, [0.4, 0.5, 0.6]) }
    };
    println!(
        "{file}: {count} triangles, {bytes:.1} MB; made or read in {read:.2} s, cut in {parts:.2} s, to the card in {loaded:.2} s"
    );

    // As a game does: from afar, and then suddenly against it.
    let mut times = Vec::new();
    let mut images = Vec::new();
    for far in [vec![14.0; 3], vec![0.55; 40]].concat() {
        let start = Instant::now();
        let image = renderer.render_next(&frame(far), 960, 540).unwrap();
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        images.push(shrink(&image, 2));
    }
    let end = shrink(&renderer.render(&frame(0.55), 960, 540).unwrap(), 2);
    let at = [3, 4, 5, 7, 10, 15, 25, 42];
    let list = |it: &dyn Fn(usize) -> String| at.map(it).join(" ");
    println!(
        "  suddenly against it, pictures 1 2 3 5 8 13 23 40: {} ms, {} of 255 from the last one",
        list(&|it| format!("{:.0}", times[it])),
        list(&|it| format!("{:.1}", difference(&images[it], &end)))
    );
    for (name, far) in [("against it", 0.55), ("near", 1.3), ("far", 5.0), ("farther", 20.0)] {
        if quick {
            break;
        }
        let it = frame(far);
        let first = Instant::now();
        renderer.render(&it, 960, 540).unwrap();
        let first = first.elapsed().as_secs_f32() * 1000.0;
        let mut times: Vec<_> = (0..5)
            .map(|_| {
                let start = Instant::now();
                renderer.render(&it, 960, 540).unwrap();
                start.elapsed().as_secs_f32() * 1000.0
            })
            .collect();
        times.sort_by(f32::total_cmp);
        let small = shrink(&renderer.render(&it, 480, 270).unwrap(), 1);
        let large = shrink(&renderer.render(&it, 1920, 1080).unwrap(), 4);
        if let Some(folder) = &folder {
            for (kind, image) in [("small", &small), ("large", &large)] {
                let bytes: Vec<u8> = image.iter().map(|it| it.round() as u8).collect();
                let mut out = b"P6 480 270 255\n".to_vec();
                out.extend(bytes);
                std::fs::write(format!("{folder}/{}-{kind}.ppm", name.replace(' ', "-")), out)
                    .unwrap();
            }
        }
        println!(
            "  {name}: {:.0} ms a picture, {first:.0} the first; {:.2} of 255 from the true one",
            times[2],
            difference(&small, &large)
        );
    }
    // One percent nearer in each picture.
    let mut last: Option<Vec<f32>> = None;
    let mut changes = Vec::new();
    let mut local = Vec::new();
    let mut far = 14.0;
    while far > 0.6 {
        let image = shrink(&renderer.render_next(&frame(far), 480, 270).unwrap(), 1);
        if let Some(last) = last.replace(image.clone()) {
            changes.push((far, difference(&last, &image)));
            let (last, image) = (squares(&last), squares(&image));
            local.push(last.iter().zip(&image).map(|(a, b)| difference(a, b)).collect::<Vec<_>>());
        }
        far *= 0.99;
    }
    // A jump is a change much larger than those just before and after.
    let mut worst = (0.0, 0.0, 0.0);
    for index in 3..changes.len() - 3 {
        let mut around: Vec<_> =
            (index - 3..=index + 3).filter(|it| *it != index).map(|it| changes[it].1).collect();
        around.sort_by(f32::total_cmp);
        let usual = (around[2] + around[3]) / 2.0;
        let more = changes[index].1 / usual;
        if more > worst.0 {
            worst = (more, changes[index].0, changes[index].1);
        }
    }
    println!(
        "  {} pictures nearer and nearer: the largest jump is {:.2} times the change around it, at {:.1} times its size, where a picture changes {:.2} of 255",
        changes.len(),
        worst.0,
        worst.1,
        worst.2
    );
    // The same in each square: a part that jumps alone would be lost in the whole picture.
    let mut worst = (0.0, 0.0);
    for index in 3..local.len() - 3 {
        for square in 0..local[index].len() {
            let around = (index - 3..=index + 3)
                .filter(|it| *it != index)
                .map(|it| local[it][square])
                .fold(0.0, f32::max);
            let more = local[index][square] - around;
            if more > worst.0 {
                worst = (more, changes[index].0);
            }
        }
    }
    println!(
        "  in one square of 30 pixels: at most {:.1} of 255 over the change around it, at {:.1} times its size",
        worst.0, worst.1
    );
}
