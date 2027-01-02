use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Args;
use forja_core::{Game, Vec3};
use forja_judge::{Difference, Judge, Reference, Seen, Tile, compare, engine_light, shown};
use forja_render::{Image, Renderer, used_to_light_of};
use forja_schema::Colors;
use serde_json::{Value, json};

use crate::commands::{Files, warn_of_early_end};
use crate::envelope::Envelope;
use crate::files::{check_output_path, write_bytes, write_png};
use crate::report::{frame_of, number_of, render_failure};

/// Pixels of a side of each zone.
const ZONE: u32 = 24;
/// Things and zones in the answer.
const MOST: usize = 8;
/// Fewer pixels of a thing say little.
const FEWEST_PIXELS: u32 = 40;
/// Levels that the eye hardly sees.
const UNSEEN: f32 = 2.0;
/// How many times brighter the picture of the mistakes is.
const STRONGER: f32 = 4.0;

#[derive(Args)]
pub(crate) struct JudgeOptions {
    #[command(flatten)]
    files: Files,
    #[arg(long)]
    tick: u64,
    #[arg(long, default_value_t = 480, value_parser = clap::value_parser!(u32).range(1..=3840))]
    width: u32,
    #[arg(long, default_value_t = 270, value_parser = clap::value_parser!(u32).range(1..=2160))]
    height: u32,
    /// Paths of light from each pixel. Four times as many take four times as long and halve the noise
    #[arg(long, default_value_t = 64, value_parser = clap::value_parser!(u32).range(2..=65536))]
    paths: u32,
    /// Most times that the right light bounces, to find out what an engine that stops there loses.
    /// Without it, all of them
    #[arg(long)]
    bounces: Option<u32>,
    /// Picture to write, ending in .png: the right one on top, then the one of the engine, and what
    /// differs four times stronger
    #[arg(long)]
    out: Option<PathBuf>,
    /// File, ending in .ref, that keeps the right light: it is read when it is of the same moment, things
    /// and size, whatever the `look`, and written when not. With it, the next answer takes a second
    #[arg(long)]
    reference: Option<PathBuf>,
}

/// Compares the picture of a tick with the right one, and says which things are wrong, how much and
/// because of which light.
pub(crate) fn judge<G: Game>(game: &G, options: &JudgeOptions) -> Result<Envelope, Envelope> {
    let JudgeOptions { files, tick, width, height, paths, bounces, out, reference } = options;
    let size = (*width, *height);
    for (path, extension) in [(out, "png"), (reference, "ref")] {
        path.as_ref().map_or(Ok(()), |it| check_output_path(it, extension))?;
    }
    let (levels, inputs) = files.read(game)?;
    let replay = files.from.replay_until(game, &levels, &inputs, *tick)?;
    let world = replay.world();
    let art = levels.load_art(world.level(), world.look.as_ref())?;
    let whole = frame_of::<G>(world);
    let left_out = Judge::leaves_out(&whole, &art);
    let mut frame = Judge::seen_part(&whole, &art);
    if let Some(look) = frame.look.as_mut().filter(|_| art.pixels.is_some()) {
        look.colors.get_or_insert(Colors::Vivid);
    }

    let judge = Judge::of_art(&frame, &art).with_bounces(bounces.unwrap_or(u32::MAX));
    let kept = reference.as_ref().and_then(|path| kept_reference(&judge, path, size));
    let is_kept = kept.is_some();
    let right = kept.unwrap_or_else(|| judge.picture(*width, *height, *paths));
    if let Some(path) = reference.as_ref().filter(|_| !is_kept) {
        write_bytes(path, &judge.to_bytes(&right))?;
    }

    let mut renderer = Renderer::new().map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    let fast = engine_light(&renderer, &frame, size).map_err(render_failure)?;
    let look = frame.look.as_ref();
    let seen = look.map(|look| (look, used_to_light_of(&frame)));
    let mut found = compare(&right, [&fast[0], &fast[1]], seen, ZONE);
    // The frame is measured from near its camera, and the answer from the origin of the level.
    let origin = Vec3::from(world.camera.position) - Vec3::from(frame.camera.position);
    for tile in found.things.values_mut().chain(&mut found.worst) {
        tile.place = tile.place.map(|place| place + origin);
    }
    if let Some(out) = out {
        write_png(out, &three_pictures(&right, &fast[0], seen))?;
    }
    let names: BTreeMap<u64, &str> =
        world.bodies.keys().map(|name| (number_of(name), &**name)).collect();
    let data = json!({
        "tick": world.ticks_played(), "width": width, "height": height,
        "file": out.as_ref().map(|it| it.display().to_string()),
        "reference_was_kept": is_kept,
        "triangles": judge.triangles(), "left_out": left_out,
        "levels_off": found.tiles, "levels_of_noise": found.noise,
        "levels_off_by_pixel": found.pixels, "brightness": found.brightness,
        "things": worst_things(&found, &names), "zones": worst_zones(&found, &names),
        "what_it_means": "levels go from 0 to 255 and about 2 begin to be seen; `levels_off` is the \
            number to make smaller, and below `levels_of_noise` it says nothing. `brightness` is the \
            light of the engine divided by the right one",
    });
    let summary = format!(
        "The picture is {:.1} levels of 255 away from the right one, with {:.1} of noise",
        found.tiles, found.noise
    );
    let mut envelope = Envelope::success(summary, data);
    if !left_out.is_empty() {
        envelope = envelope.with_warning(format!(
            "both pictures are without what the judge does not see: {}",
            left_out.join(", ")
        ));
    }
    let off = [("auto_exposure", look.is_some_and(|it| it.auto_exposure.is_some()))];
    for (name, _) in off.into_iter().filter(|(_, is_on)| *is_on) {
        envelope =
            envelope.with_warning(format!("the engine is judged without `{name}` of `look`"));
    }
    if found.noise > found.tiles / 3.0 {
        envelope = envelope
            .with_warning("much of the difference is noise; use more `--paths`".to_string());
    }
    Ok(warn_of_early_end(envelope, world.ticks_played(), *tick))
}

fn kept_reference(judge: &Judge<'_>, path: &Path, size: (u32, u32)) -> Option<Reference> {
    let found = judge.from_bytes(&std::fs::read(path).ok()?)?;
    ((found.width, found.height) == size).then_some(found)
}

fn worst_things(found: &Difference, names: &BTreeMap<u64, &str>) -> Vec<Value> {
    let many = |it: &&Tile| it.count >= FEWEST_PIXELS && it.levels >= UNSEEN;
    let mut things: Vec<&Tile> = found.things.values().filter(many).collect();
    // What is large and wrong goes before what is small and a little more wrong.
    let weight = |it: &Tile| it.levels * (it.count as f32).sqrt();
    things.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    things.into_iter().take(MOST).map(|it| describe(it, names)).collect()
}

fn worst_zones(found: &Difference, names: &BTreeMap<u64, &str>) -> Vec<Value> {
    let seen = found.worst.iter().take_while(|it| it.levels >= UNSEEN);
    seen.take(MOST).map(|it| describe(it, names)).collect()
}

fn describe(tile: &Tile, names: &BTreeMap<u64, &str>) -> Value {
    let round = |it: f32| (f64::from(it) * 100.0).round() / 100.0;
    let because = if tile.is_direct() {
        "light straight from the sun and the lamps, or their shadows"
    } else {
        "light from all sides: the sky, bounces and reflections"
    };
    json!({
        "entity": tile.thing.and_then(|it| names.get(&it)),
        "levels_off": round(tile.levels),
        "brightness": round(tile.ratio()),
        "because_of": because,
        "right_light": (tile.right[0] + tile.right[1]).to_array().map(round),
        "engine_light": (tile.fast[0] + tile.fast[1]).to_array().map(round),
        "pixels": tile.pixels,
        "around": tile.place.map(|it| it.to_array().map(round)),
    })
}

/// The right picture, the fast one, and how they differ.
fn three_pictures(right: &Reference, fast: &[glam::Vec3], look: Seen<'_>) -> Image {
    let shown = |light: &glam::Vec3| shown(*light, look);
    let difference = |(a, b): (&glam::Vec3, &glam::Vec3)| (shown(a) - shown(b)).abs() * STRONGER;
    let pictures = right.light.iter().map(shown).chain(fast.iter().map(shown));
    let pixels = pictures.chain(right.light.iter().zip(fast).map(difference));
    let bytes = pixels.flat_map(|it| {
        let [r, g, b] = it.to_array().map(|it| it.round() as u8);
        [r, g, b, 255]
    });
    Image { width: right.width, height: right.height.saturating_mul(3), rgba: bytes.collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::{Overflowing, answer};
    use forja_render::Frame;
    use forja_schema::{Camera, Projection, Shape};

    #[test]
    fn the_answer_says_where_things_are_in_the_level_however_far() {
        let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [20_000, 2, 4], "target": [20_000, 0, 0],
                       "projection": {"kind": "perspective", "fov_degrees": 50}},
            "sun": {"direction": [0.6, 0.7, 0.3], "color": [2, 2, 2], "ambient": [0.5, 0.5, 0.5]},
            "entities": [
                {"id": "floor", "position": [20_000, -0.5, 0], "size": [9, 1, 9], "color": [1, 1, 1]},
                {"id": "box", "position": [20_000, 0.5, 0], "size": [1, 1, 1], "color": [1, 0.1, 0.1]}]});
        let options = ["judge", "--width", "64", "--height", "64", "--tick", "1", "--paths", "2"];
        let found = answer(&Overflowing, &scene.to_string(), &[], &options).json;
        let zones = found["data"]["zones"].as_array().unwrap();
        let east = |zone: &Value| zone["around"][0].as_f64();
        assert!(zones.iter().filter_map(east).count() > 0, "{found}");
        assert!(zones.iter().filter_map(east).all(|x| (x - 20_000.0).abs() < 9.0), "{found}");
    }

    #[test]
    fn the_answer_names_the_thing_that_is_wrong_and_the_light_that_it_lacks() {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 3.0, 6.0], target: [0.0, 0.5, 0.0], projection };
        let mut frame = Frame::new(camera, [0.0; 3]);
        frame.sun.ambient = [0.5; 3];
        let item = |id, position, size| forja_render::Item {
            id,
            shape: Shape::Box,
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            size,
            color: [0.6; 3],
        };
        let floor = item(number_of("floor"), [0.0, -0.5, 0.0], [20.0, 1.0, 20.0]);
        frame.items = vec![floor, item(number_of("block"), [0.0, 0.5, 0.0], [1.0; 3])];
        let models = BTreeMap::new();
        let right = Judge::new(&frame, &models).picture(64, 48, 16);
        // As if the engine left the block without any light from all sides.
        let mut fast = right.light.clone();
        for (index, light) in fast.iter_mut().enumerate() {
            let point = right.points.get(index).copied().flatten();
            if point.is_some_and(|it| it.id == number_of("block")) {
                *light = right.direct.get(index).copied().unwrap_or_default();
            }
        }
        let found = compare(&right, [&fast, &right.direct], None, ZONE);
        let names = [(number_of("floor"), "floor"), (number_of("block"), "block")].into();
        let things = worst_things(&found, &names);
        assert_eq!(things.len(), 1, "{things:?}");
        assert_eq!(things[0]["entity"], "block");
        assert!(things[0]["because_of"].as_str().is_some_and(|it| it.contains("all sides")));
        assert!(things[0]["brightness"].as_f64().is_some_and(|it| it < 0.8), "{things:?}");
        assert!(found.worst.iter().any(|it| it.levels == 0.0));
    }
}
