use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Args;
use forja_core::Game;
use forja_judge::{Fault, FaultKind, Judge, Moment, motion as judge_motion};
use forja_render::{Art, Frame, Image, LEAST_RESOLUTION, MOST_SPREAD, Renderer};
use glam::{Quat, Vec3};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::{check_output_path, write_png};
use crate::report::{frame_of, number_of, render_failure};

/// Pictures drawn before the first one that is judged, so that it has as many before it as in a game.
const WARM_UP: u32 = 20;
/// Fewer pictures cannot tell a jump from what always flickers.
const FEWEST: usize = 10;
/// Faults in the answer.
const MOST: usize = 12;
/// Ticks of a fault in the answer.
const MOST_TICKS: usize = 8;

#[derive(Args)]
pub(crate) struct MotionOptions {
    #[command(flatten)]
    files: Files,
    /// Tick of the first picture that is judged
    #[arg(long)]
    tick: u64,
    /// How many pictures that follow each other are judged
    #[arg(long, default_value_t = 24, value_parser = clap::value_parser!(u32).range(10..=240))]
    pictures: u32,
    #[arg(long, default_value_t = 480, value_parser = clap::value_parser!(u32).range(64..=3840))]
    width: u32,
    #[arg(long, default_value_t = 270, value_parser = clap::value_parser!(u32).range(64..=2160))]
    height: u32,
    /// Metres per second that the camera also goes to its right, or to its left below 0
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    aside: f32,
    /// Metres per second that the camera also goes to where it looks, or back below 0
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    ahead: f32,
    /// Degrees per second that the camera also turns to its right, or to its left below 0
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    turn: f32,
    /// Share of the width and height that is drawn, from 0.5 to 1, as `play` does on a slow computer
    #[arg(long, default_value_t = 1.0, value_parser = resolution)]
    resolution: f32,
    /// Pictures among which work is shared out, from 1 to 4, as `play` does on a slow computer
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=i64::from(MOST_SPREAD)))]
    spread: u32,
    /// Picture to write, ending in .png, of the moment of the worst fault: as it is seen on top, then as it
    /// has to be, and what differs four times stronger
    #[arg(long)]
    out: Option<PathBuf>,
}

fn resolution(text: &str) -> Result<f32, String> {
    let share: f32 = text.parse().map_err(|_| "it is not a number".to_string())?;
    let is_in = (LEAST_RESOLUTION..=1.0).contains(&share);
    is_in.then_some(share).ok_or(format!("it goes from {LEAST_RESOLUTION} to 1"))
}

/// Draws pictures that follow each other as a player sees them, and each one again alone, and says what
/// flickers, jumps or leaves a trail only in the first ones.
pub(crate) fn motion<G: Game>(game: &G, options: &MotionOptions) -> Result<Envelope, Envelope> {
    if let Some(out) = &options.out {
        check_output_path(out, "png")?;
    }
    let (width, height) = (options.width, options.height);
    let (levels, inputs) = options.files.read(game)?;
    let tick_of = |picture: u64| {
        let ticks = picture.saturating_mul(G::TICKS_PER_SECOND.into());
        ticks.checked_div(G::PICTURES_PER_SECOND.into()).unwrap_or(0)
    };
    let first = options.tick.saturating_sub(tick_of(WARM_UP.into()));
    let mut replay = options.files.from.replay_until(game, &levels, &inputs, first)?;
    let first = replay.world().ticks_played();
    let level = replay.world().level().map(str::to_string);
    let art = levels.load_art(level.as_deref(), replay.world().look.as_ref())?;
    let (mut fast, mut alone) =
        (Renderer::new().map_err(render_failure)?, Renderer::new().map_err(render_failure)?);
    fast.load(&art).map_err(render_failure)?;
    alone.load(&art).map_err(render_failure)?;
    let mut seen = Seen::default();
    let mut ended = false;
    for picture in 0..WARM_UP.saturating_add(options.pictures) {
        let tick = first.saturating_add(tick_of(picture.into()));
        while replay.world().ticks_played() < tick && !ended {
            ended = !replay.step();
        }
        if ended || replay.world().level() != level.as_deref() {
            break;
        }
        let mut frame = frame_of::<G>(replay.world());
        let pictures = f64::from(picture) - f64::from(WARM_UP);
        go_on(&mut frame, options, (pictures / f64::from(G::PICTURES_PER_SECOND)) as f32);
        let mut played = without_slow_changes(frame);
        let mut right = played.clone();
        right.quality.fine_models = true;
        // Many pictures of the same moment say better than four samples how it is.
        right.quality.steady = played.quality.clean;
        right.quality.clean = false;
        played.quality.resolution = options.resolution;
        played.quality.spread = options.spread;
        if picture < WARM_UP {
            fast.draw(&played, width, height).map_err(render_failure)?;
            continue;
        }
        let played = fast.render_next(&played, width, height).map_err(render_failure)?;
        // Neither its shadows may be those of the picture before.
        alone.forget();
        let shown = alone.render(&right, width, height).map_err(render_failure)?;
        seen.add(&right, &art, (played, shown), replay.world().ticks_played());
    }
    if seen.moments.len() < FEWEST {
        let summary = format!(
            "the level or the inputs end after {} pictures, and at least {FEWEST} are needed",
            seen.moments.len()
        );
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("Give an earlier --tick, or an input log with more ticks."));
    }
    let names: BTreeMap<u64, &str> =
        replay.world().bodies.keys().map(|name| (number_of(name), &**name)).collect();
    seen.answer(&names, options)
}

/// The pictures so far.
#[derive(Default)]
struct Seen {
    moments: Vec<Moment>,
    /// As it is seen and as it has to be.
    pictures: Vec<(Image, Image)>,
    ticks: Vec<u64>,
    left_out: Vec<String>,
}

impl Seen {
    fn add(&mut self, frame: &Frame, art: &Art, (played, right): (Image, Image), tick: u64) {
        self.moments.push(Moment::new(frame, art, &played, &right));
        self.pictures.push((played, right));
        self.ticks.push(tick);
        let left_out = Judge::leaves_out(frame, art).into_iter();
        // What cannot be told apart here has another name on its place, but it is judged as the rest.
        let is_there =
            |it: &String| it.starts_with("the material ") || ["films", "texts"].contains(&&**it);
        let new = left_out.filter(|it| !is_there(it));
        self.left_out.extend(new);
        self.left_out.sort_unstable();
        self.left_out.dedup();
    }

    fn answer(
        &self,
        names: &BTreeMap<u64, &str>,
        options: &MotionOptions,
    ) -> Result<Envelope, Envelope> {
        let found = judge_motion(&self.moments);
        let worst = found.faults.first();
        if let Some(out) = &options.out {
            let at = worst.and_then(|it| it.pictures.first()).copied().unwrap_or_default();
            if let Some((played, right)) = self.pictures.get(at) {
                write_png(out, &three_pictures(played, right))?;
            }
        }
        let faults: Vec<Value> =
            found.faults.iter().take(MOST).map(|it| self.describe(it, names)).collect();
        let summary = match worst {
            None => "Nothing flickers, jumps or leaves a trail".to_string(),
            Some(worst) => format!(
                "{} place(s) flicker, jump or leave a trail; the worst is a {} of {:.0} levels of 255 on {}",
                found.faults.len(),
                name_of(worst.kind),
                worst.levels,
                worst
                    .thing
                    .and_then(|it| names.get(&it))
                    .map_or("the background".into(), |it| format!("`{it}`")),
            ),
        };
        let levels: BTreeMap<&str, f64> =
            found.levels.iter().map(|(kind, levels)| (name_of(*kind), round(*levels))).collect();
        let data = json!({
            "ticks": [self.ticks.first(), self.ticks.last()], "pictures": self.moments.len(),
            "width": options.width, "height": options.height,
            "file": options.out.as_ref().map(|it| it.display().to_string()),
            "levels_off": levels, "faults": faults, "faults_total": found.faults.len(),
            "what_it_means": "levels go from 0 to 255. Each picture is compared with the same one drawn \
                alone, so what moves by itself is no fault. `flicker` changes all the time, `jump` at once \
                in `at_ticks`, and `trail` still shows what was there before. `levels_off` are the numbers \
                to make smaller. `entity` is where it is seen, and `moving` what passed by or its shadow",
        });
        let envelope = Envelope::success(summary, data);
        if self.left_out.is_empty() {
            return Ok(envelope);
        }
        Ok(envelope.with_warning(format!(
            "these are judged, but a fault on them has the name of what is behind: {}",
            self.left_out.join(", ")
        )))
    }

    fn describe(&self, fault: &Fault, names: &BTreeMap<u64, &str>) -> Value {
        let ticks = fault.pictures.iter().filter_map(|it| self.ticks.get(*it));
        let mut value = json!({
            "kind": name_of(fault.kind),
            "entity": fault.thing.and_then(|it| names.get(&it)),
            "moving": fault.mover.and_then(|it| names.get(&it)),
            "levels": round(fault.levels),
            "zones": fault.zones,
            "pixels": fault.pixels,
            "around": fault.place.map(|it| it.to_array().map(round)),
        });
        if let Some(fields) = value.as_object_mut().filter(|_| fault.kind != FaultKind::Flicker) {
            fields.insert("at_ticks".into(), ticks.take(MOST_TICKS).copied().collect());
        }
        value
    }
}

fn name_of(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::Flicker => "flicker",
        FaultKind::Jump => "jump",
        FaultKind::Trail => "trail",
    }
}

fn round(it: f32) -> f64 {
    (f64::from(it) * 100.0).round() / 100.0
}

/// Moves the camera as the options ask, `seconds` after the first picture that is judged.
fn go_on(frame: &mut Frame, options: &MotionOptions, seconds: f32) {
    let camera = &mut frame.camera;
    let eye = Vec3::from(camera.position);
    let way = Vec3::from(camera.target) - eye;
    let right = way.cross(Vec3::Y).normalize_or_zero();
    let step = right * options.aside + way.normalize_or_zero() * options.ahead;
    let way = Quat::from_rotation_y(-(options.turn * seconds).to_radians()).mul_vec3(way);
    let eye = eye + step * seconds;
    (camera.position, camera.target) = (eye.into(), (eye + way).into());
}

/// Without what follows the light for seconds on purpose, which a picture alone has at once.
fn without_slow_changes(mut frame: Frame) -> Frame {
    if let Some(look) = &mut frame.look {
        look.auto_exposure = None;
        look.used_to_light = Some(0.0);
    }
    frame
}

fn three_pictures(played: &Image, right: &Image) -> Image {
    let off = played
        .rgba
        .iter()
        .zip(&right.rgba)
        .enumerate()
        .map(|(at, (a, b))| if at % 4 == 3 { 255 } else { a.abs_diff(*b).saturating_mul(4) });
    let rgba = played.rgba.iter().chain(&right.rgba).copied().chain(off).collect();
    Image { width: played.width, height: played.height.saturating_mul(3), rgba }
}
