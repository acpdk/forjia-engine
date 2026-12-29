//! Saves what a server would send, and what the engine knows of it.

use std::fs::File;
use std::io::{BufWriter, Write};

use forja_core::{Input, Simulation};
use forja_render::Renderer;
use forja_schema::{InputFrame, Look, parse_scene};
use serde_json::json;

use crate::game::Walk;

pub fn record(path: &str, kind: &str, pictures: u32, (width, height): (u32, u32), folder: &str) {
    let mut scene = parse_scene(&std::fs::read_to_string(path).unwrap()).unwrap();
    scene.seed = ["still", "eyes", "behind"].iter().position(|it| *it == kind).unwrap() as u64;
    let look = scene.look.get_or_insert_with(Look::default);
    (look.steady, look.contact_shade) = (true, true);
    let art = forja_cli::experiment_art(path, &scene);
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    std::fs::create_dir_all(folder).unwrap();
    let file = |name: &str| BufWriter::new(File::create(format!("{folder}/{name}")).unwrap());
    let (mut colors, mut depths, mut moves) = (file("rgba"), file("depth"), file("moves"));
    let mut cameras = Vec::new();
    let mut play = Simulation::new(&Walk, &scene);
    // 20 pictures before, so that the first one is already steady.
    for picture in 0..pictures + 20 {
        if picture >= 20 {
            (0..2).for_each(|_| { play.step(&Input::from(&InputFrame::default())); });
        } else if picture == 0 {
            play.step(&Input::from(&InputFrame::default()));
        }
        let frame = forja_cli::experiment_frame::<Walk>(play.world());
        let image = renderer.render_next(&frame, width, height).unwrap();
        if picture < 20 {
            continue;
        }
        let seen = renderer.seen().unwrap().unwrap();
        colors.write_all(&image.rgba).unwrap();
        depths.write_all(&seen.depth).unwrap();
        let empty = || vec![0; (width * height * 8) as usize];
        moves.write_all(&seen.moves.unwrap_or_else(empty)).unwrap();
        cameras.push(json!({"position": frame.camera.position, "target": frame.camera.target}));
    }
    let about = json!({"width": width, "height": height, "fov": 60, "near": forja_schema::NEAR_METRES,
        "far": forja_schema::FAR_METRES, "cameras": cameras});
    std::fs::write(format!("{folder}/about.json"), about.to_string()).unwrap();
}
