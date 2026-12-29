//! Experiment, not for `main`: shares the time of a picture between its effects.
//! `table` draws the same pictures with every bid. `live` lets several ways of choosing draw one walk.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::print_stdout)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)]

use std::time::Duration;

use clap::Args;
use forja_core::Game;
use forja_render::{Frame, Image, Renderer};
use forja_schema::{Camera, parse_scene};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::ladder::{Ladder, PIXELS, STEPS};
use crate::report::{frame_of, render_failure};
use crate::resolution::{Resolution, ready_to_enlarge};
use crate::times::Clock;

/// Shares of the width, the contact shade, the shadows and the reflections, the best first.
const SHARES: [f32; 6] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5];
const CONTACT: [[f32; 2]; 2] = [[2.0, 5.0], [1.0, 2.0]];
const SHADOWS: [f32; 2] = [0.0, 1.0];
const MIRRORS: [f32; 3] = [48.0, 24.0, 12.0];
/// The shadows as they were before the four looks.
const AS_BEFORE: f32 = -1.0;
/// Share of its time that a picture should take.
const WANTED: f64 = 0.8;

#[derive(Args)]
pub(crate) struct Options {
    #[command(flatten)]
    files: Files,
    /// Scenes whose cameras the walk visits, with commas
    #[arg(long)]
    cameras: String,
    #[arg(long)]
    frames: u32,
    #[arg(long, default_value_t = 640)]
    width: u32,
    #[arg(long, default_value_t = 360)]
    height: u32,
    #[arg(long, default_value_t = 2)]
    rounds: u32,
    /// Tell how much more each bid shakes than the whole picture while the camera moves slowly
    #[arg(long)]
    shakes: bool,
    /// Save the first picture of the walk with a few bids in this folder
    #[arg(long)]
    pictures: Option<std::path::PathBuf>,
    /// The scene has reflections or not
    #[arg(long)]
    mirrors: bool,
    /// What `auction.py` learnt, to draw a walk live with each way
    #[arg(long)]
    live: Option<String>,
    /// Time of a picture in milliseconds, for `live`
    #[arg(long, default_value_t = 0.0)]
    budget: f64,
    /// Compare each n-th picture of `live` with the whole one
    #[arg(long, default_value_t = 8)]
    check_every: u32,
    /// Ways to choose, with commas
    #[arg(long, default_value = "whole,engine,pixels,ladder,auction")]
    ways: String,
}

type Bid = [usize; 4];

fn name(bid: Bid) -> String {
    bid.map(|it| it.to_string()).concat()
}

fn bid_of(name: &str) -> Bid {
    let digits: Vec<usize> = name.bytes().map(|it| usize::from(it - b'0')).collect();
    digits.try_into().unwrap()
}

fn effort(bid: Bid) -> [f32; 4] {
    let [directions, places] = CONTACT[bid[1]];
    [directions, places, SHADOWS[bid[2]], MIRRORS[bid[3]]]
}

fn set(renderer: &mut Renderer, bid: Bid) {
    renderer.limit_resolution(SHARES[bid[0]]);
    renderer.set_effort(effort(bid));
}

/// The camera at `part` of the walk, from 0 to 1.
fn walk(cameras: &[Camera], part: f32) -> Camera {
    let along = part * (cameras.len() - 1) as f32;
    let index = (along as usize).min(cameras.len() - 2);
    let t = along - index as f32;
    let t = t * t * (3.0 - 2.0 * t);
    let (a, b) = (&cameras[index], &cameras[index + 1]);
    let mix = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|axis| a[axis] + (b[axis] - a[axis]) * t);
    Camera {
        position: mix(a.position, b.position),
        target: mix(a.target, b.target),
        projection: a.projection.clone(),
    }
}

fn light(image: &Image) -> Vec<f32> {
    let pixels = image.rgba.as_chunks::<4>().0;
    pixels
        .iter()
        .map(|[r, g, b, _]| 0.299 * f32::from(*r) + 0.587 * f32::from(*g) + 0.114 * f32::from(*b))
        .collect()
}

/// One less the likeness (SSIM) of squares of 8 x 8, on average; the same of the worst twentieth of the
/// squares; and the middle difference in steps of 255.
fn mistake(a: &[f32], b: &[f32], width: usize) -> (f64, f64, f64) {
    let height = a.len() / width;
    let mut all = Vec::new();
    for top in (0..=height - 8).step_by(4) {
        for left in (0..=width - 8).step_by(4) {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for y in top..top + 8 {
                for x in left..left + 8 {
                    let (p, q) = (a[y * width + x], b[y * width + x]);
                    (sa, sb) = (sa + p, sb + q);
                    (saa, sbb, sab) = (saa + p * p, sbb + q * q, sab + p * q);
                }
            }
            let (ma, mb) = (sa / 64.0, sb / 64.0);
            let (va, vb, cov) = (saa / 64.0 - ma * ma, sbb / 64.0 - mb * mb, sab / 64.0 - ma * mb);
            let likeness = (2.0 * ma * mb + 6.5025) * (2.0 * cov + 58.5225)
                / ((ma * ma + mb * mb + 6.5025) * (va + vb + 58.5225));
            all.push(1.0 - f64::from(likeness));
        }
    }
    all.sort_by(|a, b| b.total_cmp(a));
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    let worst = all.len() / 20;
    let worst = all[..worst].iter().sum::<f64>() / worst as f64;
    let steps =
        a.iter().zip(b).map(|(p, q)| f64::from((p - q).abs())).sum::<f64>() / a.len() as f64;
    (mean, worst, steps)
}

struct Walk<'a, G: Game> {
    replay: forja_core::Replay<'a, G>,
    cameras: Vec<Camera>,
    frames: u32,
    /// Whether some of the pictures have many more particles.
    has_bursts: bool,
}

impl<G: Game> Walk<'_, G> {
    /// The picture `index`; those before must have been asked for.
    fn frame(&mut self, index: u32) -> Frame {
        // Every walk takes 600 ticks, and the effects need some to begin.
        let tick = 100 + u64::from(index) * 600 / u64::from(self.frames);
        while self.replay.world().ticks_played() < tick && self.replay.step() {}
        let mut frame = frame_of::<G>(self.replay.world());
        frame.camera = walk(&self.cameras, index as f32 / (self.frames - 1).max(1) as f32);
        let part = f64::from(index) / f64::from(self.frames);
        if self.has_bursts && [0.2, 0.5, 0.8].iter().any(|at| part >= *at && part < at + 0.06) {
            let more = frame.effects.clone();
            for _ in 0..5 {
                frame.effects.extend(more.iter().cloned());
            }
        }
        frame
    }
}

pub(crate) fn auction<G: Game>(game: &G, options: &Options) -> Result<Envelope, Envelope> {
    let (levels, inputs) = options.files.read(game)?;
    let replay = options.files.from.replay(game, &levels, &inputs)?;
    let cameras = options.cameras.split(',').map(|path| {
        let text = std::fs::read_to_string(path).expect("a scene");
        parse_scene(&text).expect("a scene").camera.clone()
    });
    let cameras = cameras.collect();
    let has_bursts = options.live.is_some();
    let world = replay.world();
    let art = levels.load_art(world.level(), world.look.as_ref())?;
    let mut walk = Walk { replay, cameras, frames: options.frames, has_bursts };
    let open = || -> Result<Renderer, Envelope> {
        let mut renderer = Renderer::new().map_err(render_failure)?;
        renderer.load(&ready_to_enlarge(art.clone())).map_err(render_failure)?;
        Ok(renderer)
    };
    if let Some(learnt) = &options.live {
        let ways: Vec<&str> = options.ways.split(',').collect();
        let renderers = ways.iter().map(|_| open()).collect::<Result<Vec<_>, _>>()?;
        let judge = open()?;
        let learnt: Value =
            serde_json::from_str(&std::fs::read_to_string(learnt).unwrap()).unwrap();
        live(&mut walk, options, (&ways, renderers, judge), &learnt);
    } else if let Some(folder) = &options.pictures {
        let (frame, mut renderer) = (walk.frame(0), open()?);
        for bid in ["0000", "0112", "2000"] {
            set(&mut renderer, bid_of(bid));
            let image = renderer.render(&frame, options.width, options.height).unwrap();
            crate::files::write_png(&folder.join(format!("{bid}.png")), &image)?;
        }
    } else if options.shakes {
        shakes(&mut walk, options, open()?);
    } else {
        table(&mut walk, options, open()?);
    }
    Ok(Envelope::success("done".to_string(), json!({})))
}

fn draw(renderer: &Renderer, frame: &Frame, options: &Options) -> f64 {
    let start = Clock::start();
    renderer.draw(frame, options.width, options.height).unwrap();
    start.now().as_secs_f64() * 1000.0
}

fn picture(renderer: &Renderer, frame: &Frame, options: &Options) -> Vec<f32> {
    light(&renderer.render_next(frame, options.width, options.height).unwrap())
}

fn table<G: Game>(walk: &mut Walk<'_, G>, options: &Options, mut renderer: Renderer) {
    let mirrors = if options.mirrors { MIRRORS.len() } else { 1 };
    let mut bids = Vec::new();
    for share in 0..SHARES.len() {
        for contact in 0..CONTACT.len() {
            for shadows in 0..SHADOWS.len() {
                bids.extend((0..mirrors).map(|it| [share, contact, shadows, it]));
            }
        }
    }
    // Two sizes are only drawn with all the effects and with the least, to finish sooner.
    bids.retain(|[share, contact, shadows, it]| {
        ![1, 4].contains(share)
            || [(0, 0, 0), (1, 1, mirrors - 1)].contains(&(*contact, *shadows, *it))
    });
    let width = options.width as usize;
    for index in 0..options.frames {
        let frame = walk.frame(index);
        let mut before = effort([0; 4]);
        before[2] = AS_BEFORE;
        set(&mut renderer, [0; 4]);
        draw(&renderer, &frame, options);
        renderer.set_effort(before);
        let old = picture(&renderer, &frame, options);
        set(&mut renderer, [0; 4]);
        let whole = picture(&renderer, &frame, options);
        let mut times = vec![f64::MAX; bids.len()];
        let mut old_time = f64::MAX;
        for _ in 0..options.rounds {
            set(&mut renderer, [0; 4]);
            renderer.set_effort(before);
            old_time = old_time.min(draw(&renderer, &frame, options));
            for (bid, time) in bids.iter().zip(&mut times) {
                set(&mut renderer, *bid);
                *time = time.min(draw(&renderer, &frame, options));
            }
        }
        let (likeness, worst, steps) = mistake(&whole, &old, width);
        println!(
            "{}",
            json!({"frame": index, "bid": "before", "ms": old_time, "err": likeness, "worst": worst, "steps": steps})
        );
        for (bid, time) in bids.iter().zip(times) {
            set(&mut renderer, *bid);
            let (err, worst, steps) = mistake(&whole, &picture(&renderer, &frame, options), width);
            println!(
                "{}",
                json!({"frame": index, "bid": name(*bid), "ms": time, "err": err, "worst": worst, "steps": steps})
            );
        }
    }
}

/// Chooses what to draw from a list of bids, each with the time that it should take, the best first.
struct Quick {
    last: Vec<f64>,
    now: usize,
}

struct Chooser {
    ladder: Ladder,
    four: crate::quick::Resolution,
    way: String,
    engine: Resolution,
    quick: Quick,
    share: f32,
    bid: Bid,
}

/// Draws six pictures in a row at each of five places. What a bid changes from one picture to the next, but
/// the whole picture does not, is seen as a shake.
fn shakes<G: Game>(walk: &mut Walk<'_, G>, options: &Options, mut renderer: Renderer) {
    let bids = ["0000", "0112", "1000", "2000", "3000", "5000", "2112", "5112"].map(bid_of);
    for place in 0..5 {
        let mut last: Option<Vec<Vec<f32>>> = None;
        for index in 0..6 {
            let frame = walk.frame((place * options.frames / 5 + index).min(options.frames - 1));
            let now: Vec<Vec<f32>> = bids
                .iter()
                .map(|bid| {
                    set(&mut renderer, *bid);
                    picture(&renderer, &frame, options)
                })
                .collect();
            for (at, bid) in bids.iter().enumerate() {
                let Some(last) = &last else { break };
                let pixels = now[0].len();
                let sum = (0..pixels).map(|it| {
                    let moved = |of: usize| now[of][it] - last[of][it];
                    f64::from((moved(at) - moved(0)).abs())
                });
                let natural = (0..pixels).map(|it| f64::from((now[0][it] - last[0][it]).abs()));
                println!(
                    "{}",
                    json!({
                        "place": place, "bid": name(*bid), "shake": sum.sum::<f64>() / pixels as f64,
                        "natural": natural.sum::<f64>() / pixels as f64,
                    })
                );
            }
            last = Some(now);
        }
    }
}

/// The lists of a way: one for all the walk or one for each of its places. Each is bids and their times.
fn list_of(learnt: &Value, way: &str, part: f64) -> Vec<(Bid, f64)> {
    let lists = learnt[way].as_array().unwrap();
    let index = (part * (lists.len() - 1) as f64).round() as usize;
    let list = lists[index].as_array().unwrap();
    list.iter().map(|it| (bid_of(it[0].as_str().unwrap()), it[1].as_f64().unwrap())).collect()
}

fn live<G: Game>(
    walk: &mut Walk<'_, G>,
    options: &Options,
    (ways, mut renderers, mut judge): (&[&str], Vec<Renderer>, Renderer),
    learnt: &Value,
) {
    let width = options.width as usize;
    let mut choosers: Vec<Chooser> = ways
        .iter()
        .map(|way| Chooser {
            four: if *way == "four-effects" {
                crate::quick::Resolution::sparing()
            } else {
                Default::default()
            },
            ladder: Ladder::new(if *way == "pixels" { &PIXELS } else { &STEPS }),
            way: (*way).to_string(),
            engine: Resolution::default(),
            quick: Quick { last: Vec::new(), now: 0 },
            share: 1.0,
            bid: [0; 4],
        })
        .collect();
    let mut last_whole: Option<Vec<f32>> = None;
    for index in 0..options.frames {
        let frame = walk.frame(index);
        let part = f64::from(index) / f64::from(options.frames);
        // The order turns, so that nobody always goes after the same one.
        for turn in 0..choosers.len() {
            let at = (turn + index as usize) % choosers.len();
            let (it, renderer) = (&mut choosers[at], &mut renderers[at]);
            let before = (it.share, it.bid);
            match it.way.as_str() {
                "whole" => {}
                "engine" => it.share = it.engine.share(1.0),
                way if way.starts_with("four") => {
                    let least = if options.mirrors { [0, 1, 1, 2] } else { [0, 1, 1, 0] };
                    it.share = it.four.share(1.0);
                    it.bid = if it.four.spares() { least } else { [0; 4] };
                }
                "pixels" | "ladder" => {
                    let step = it.ladder.step();
                    let mirrors = if options.mirrors { step.effects } else { 0 };
                    (it.share, it.bid) =
                        (step.share, [0, step.effects.min(1), step.effects.min(1), mirrors]);
                }
                way => {
                    let list = list_of(learnt, way.trim_end_matches("-quick"), part);
                    // What this computer takes for each millisecond of the list.
                    let slower = it.quick.last.iter().copied().fold(0.0, f64::max);
                    let slower = if it.quick.last.is_empty() { 1.0 } else { slower };
                    let fits = |time: f64| time * slower <= options.budget * WANTED;
                    let wanted =
                        list.iter().position(|(_, time)| fits(*time)).unwrap_or(list.len() - 1);
                    it.quick.now = wanted;
                    it.bid = list[wanted].0;
                    it.share = SHARES[it.bid[0]];
                }
            }
            renderer.limit_resolution(it.share);
            renderer.set_effort(effort(it.bid));
            let time = draw(renderer, &frame, options);
            if it.way == "engine" {
                let budget = Duration::from_secs_f64(options.budget / 1000.0);
                it.engine.note(Duration::from_secs_f64(time / 1000.0), budget, 1.0);
            } else if it.way.starts_with("four") {
                let budget = Duration::from_secs_f64(options.budget / 1000.0);
                it.four.note(Duration::from_secs_f64(time / 1000.0), budget, 1.0);
            } else if it.way == "pixels" || it.way == "ladder" {
                it.ladder.note(time, options.budget, u64::from(index));
            } else if it.way != "whole" {
                let list = list_of(learnt, it.way.trim_end_matches("-quick"), part);
                let ratio = time / list[it.quick.now].1;
                it.quick.last.push(ratio);
                if it.quick.last.len() > 4 {
                    it.quick.last.remove(0);
                }
            }
            let has_changed = before != (it.share, it.bid);
            let mut line = json!({"frame": index, "way": it.way, "ms": time, "share": it.share, "bid": name(it.bid), "changed": has_changed});
            if index % options.check_every == 0 || has_changed {
                let whole = {
                    set(&mut judge, [0; 4]);
                    picture(&judge, &frame, options)
                };
                let shown = |judge: &mut Renderer, (share, bid): (f32, Bid)| {
                    judge.limit_resolution(share);
                    judge.set_effort(effort(bid));
                    picture(judge, &frame, options)
                };
                let now = shown(&mut judge, (it.share, it.bid));
                if index % options.check_every == 0 {
                    let (err, worst, _) = mistake(&whole, &now, width);
                    (line["err"], line["worst"]) = (json!(err), json!(worst));
                }
                if has_changed {
                    // What jumps at once: the same picture before and after the change.
                    let (err, _, steps) = mistake(&shown(&mut judge, before), &now, width);
                    (line["jump"], line["jump_steps"]) = (json!(err), json!(steps));
                }
            }
            println!("{line}");
        }
        if index % options.check_every < 2 {
            set(&mut judge, [0; 4]);
            let whole = picture(&judge, &frame, options);
            if let (Some(last), 1) = (&last_whole, index % options.check_every) {
                let (err, _, steps) = mistake(last, &whole, width);
                println!(
                    "{}",
                    json!({"frame": index, "way": "walk", "jump": err, "jump_steps": steps})
                );
            }
            last_whole = Some(whole);
        }
    }
    for it in choosers.iter().filter(|it| it.way == "ladder") {
        println!("{}", json!({"way": "told", "told": it.ladder.describe()}));
    }
}
