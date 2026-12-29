//! Experiment: plays the measured pictures of `trace` again with several ways to choose the resolution.
//! All of them see the same pictures, so only the choice differs. The one of the engine is its own code.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::resolution::Resolution;

/// Side of a place, in metres, and directions of view that are told apart.
const SIDE: f64 = 3.0;
const TURNS: f64 = 8.0;
const LEAST: f64 = 0.5;
/// Most that the share goes up in one picture. Down it goes at once.
const UP: f64 = 0.01;
const WARM_UP: usize = 30;

#[derive(clap::Args)]
pub(crate) struct ContestOptions {
    /// Traces of the rehearsals, at the whole size
    #[arg(long, value_delimiter = ',', required = true)]
    train: Vec<PathBuf>,
    /// Traces of other plays. `NAME-ratio.txt` beside each one has some pictures at 1, 0.75 and 0.5
    #[arg(long, value_delimiter = ',', required = true)]
    test: Vec<PathBuf>,
    /// Time that a picture has, in middle times of the tests at the whole size
    #[arg(long, value_delimiter = ',', default_value = "0.8,1,1.25,1.6,2.2")]
    budgets: Vec<f64>,
    #[arg(long, value_delimiter = ',', default_value = "0.6,0.7,0.8,0.9,1")]
    targets: Vec<f64>,
    /// Rehearse with every test but the one that is played, instead of with `train`
    #[arg(long)]
    leave_one_out: bool,
    /// Learn from this many of the nearest pictures instead of squares of the map
    #[arg(long, default_value_t = 0)]
    nearest: usize,
    /// Divide by this the time that does not depend on the pixels, as in a computer that is better at it
    #[arg(long, default_value_t = 1.0)]
    less_fixed: f64,
}

struct Shot {
    place: [f64; 3],
    full: f64,
    /// Share of `full` that a picture takes with a share of 0.5 and 0.75.
    small: [f64; 2],
}

impl Shot {
    fn time(&self, share: f64) -> f64 {
        let (x, [half, most]) = (share * share, self.small);
        let of = if x < 0.5625 {
            half + (most - half) * (x - 0.25) / 0.3125
        } else {
            most + (1.0 - most) * (x - 0.5625) / 0.4375
        };
        self.full * of
    }
}

#[derive(Default)]
struct Map {
    fine: BTreeMap<[i64; 3], Vec<f64>>,
    coarse: BTreeMap<[i64; 2], Vec<f64>>,
    all: Vec<f64>,
    /// Every picture, for those nearest to a place.
    each: Vec<([f64; 3], f64)>,
    nearest: usize,
}

impl Map {
    fn learn(shots: &[(&[f64; 3], f64)], nearest: usize) -> Self {
        let mut it = Self { nearest, ..Self::default() };
        it.each = shots.iter().map(|(place, time)| (**place, *time)).collect();
        for (place, time) in shots {
            let [x, z, turn] = key(place);
            it.fine.entry([x, z, turn]).or_default().push(*time);
            it.coarse.entry([x, z]).or_default().push(*time);
            it.all.push(*time);
        }
        it.fine.values_mut().chain(it.coarse.values_mut()).chain([&mut it.all]).for_each(|times| {
            times.sort_by(f64::total_cmp);
        });
        it
    }

    /// What a picture took here: a high value of those seen, or of those near.
    fn at(&self, place: &[f64; 3]) -> (f64, bool) {
        if self.nearest > 0 {
            // To look 45 degrees to one side is as other as to be 3 metres away.
            let far = |other: &[f64; 3]| {
                let turn = (place[2] - other[2]).sin().atan2((place[2] - other[2]).cos());
                (place[0] - other[0]).hypot(place[1] - other[1]).hypot(turn * 3.8)
            };
            let mut near: Vec<_> = self.each.iter().map(|(at, time)| (far(at), *time)).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            near.truncate(self.nearest);
            let is_known = near.first().is_some_and(|(far, _)| *far < 3.0);
            return (middle(&near.iter().map(|(_, time)| *time).collect::<Vec<_>>()), is_known);
        }
        let [x, z, turn] = key(place);
        if let Some(times) = self.fine.get(&[x, z, turn]) {
            return (rank(times, 0.7), true);
        }
        let mut near = Vec::new();
        for by in [[0, 0, 1], [0, 0, -1], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]] {
            let turn = (turn + by[2]).rem_euclid(TURNS as i64);
            near.extend(self.fine.get(&[x + by[0], z + by[1], turn]).into_iter().flatten());
        }
        near.sort_by(f64::total_cmp);
        if !near.is_empty() {
            return (rank(&near, 0.7), true);
        }
        let times = self.coarse.get(&[x, z]).unwrap_or(&self.all);
        (rank(times, 0.7), false)
    }
}

fn key([x, z, yaw]: &[f64; 3]) -> [i64; 3] {
    let turn = (yaw / std::f64::consts::TAU * TURNS).round() as i64;
    [(x / SIDE).floor() as i64, (z / SIDE).floor() as i64, turn.rem_euclid(TURNS as i64)]
}

/// Of sorted values.
fn rank(values: &[f64], share: f64) -> f64 {
    let last = values.len().saturating_sub(1);
    values.get((last as f64 * share).round() as usize).copied().unwrap_or(1.0)
}

fn middle(values: &[f64]) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    rank(&values, 0.5)
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Every pixel.
    Whole,
    /// What the engine does now.
    Engine,
    /// What the last pictures took, for each picture.
    Quick,
    /// What was learnt of the place, as it is.
    Learnt,
    /// The same, times how much slower this computer is lately than what was learnt.
    Adjusted,
    /// The longest of `Quick` and `Adjusted`.
    Both,
    /// What this picture will take, which nobody can know.
    Perfect,
}

const WAYS: [(&str, Way); 7] = [
    ("whole", Way::Whole),
    ("engine", Way::Engine),
    ("quick", Way::Quick),
    ("learnt", Way::Learnt),
    ("adjusted", Way::Adjusted),
    ("both", Way::Both),
    ("perfect", Way::Perfect),
];

#[derive(Default)]
struct Score {
    pictures: u64,
    late: u64,
    very_late: u64,
    /// Too long even with the fewest pixels.
    hopeless: u64,
    worst: f64,
    share: f64,
    /// Sum of how much the share moved.
    moved: f64,
}

impl Score {
    fn describe(&self, way: &str, budget: f64, target: f64) -> Value {
        let of = |count: u64| (1e4 * count as f64 / self.pictures as f64).round() / 100.0;
        json!({ "way": way, "budget": budget, "target": target, "late": of(self.late),
            "very_late": of(self.very_late), "hopeless": of(self.hopeless),
            "worst": (self.worst * 100.0).round() / 100.0,
            "share": (self.share / self.pictures as f64 * 1e3).round() / 1e3,
            "moved": (self.moved / self.pictures as f64 * 1e4).round() / 1e4 })
    }
}

struct Setting<'a> {
    /// What was learnt of the place of each picture.
    learnt: &'a [f64],
    /// Share of the time that does not depend on the pixels, as this computer has it.
    fixed: f64,
    budget: f64,
    target: f64,
}

fn play(way: Way, shots: &[Shot], it: &Setting<'_>, score: &mut Score) {
    let mut engine = Resolution::default();
    let (mut last, mut scales): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut share = 1.0_f64;
    let of = |share: f64| it.fixed + (1.0 - it.fixed) * share * share;
    for (index, shot) in shots.iter().enumerate() {
        let learnt = it.learnt[index];
        let quick = last.iter().rev().take(4).copied().fold(0.0, f64::max);
        let recent = &scales[scales.len().saturating_sub(60)..];
        let adjusted = learnt * if recent.is_empty() { 1.0 } else { middle(recent) };
        let expected = match way {
            Way::Whole | Way::Engine => 0.0,
            Way::Quick => quick,
            Way::Learnt => learnt,
            Way::Adjusted => adjusted,
            Way::Both => quick.max(adjusted),
            Way::Perfect => shot.full,
        };
        let before = share;
        share = match way {
            Way::Whole => 1.0,
            Way::Engine => f64::from(engine.share(1.0)),
            Way::Perfect => (0..=50)
                .map(|step| 1.0 - f64::from(step) * 0.01)
                .find(|share| shot.time(*share) <= it.budget * it.target)
                .unwrap_or(LEAST),
            _ => {
                let fits =
                    (it.budget * it.target / expected.max(1e-6) - it.fixed) / (1.0 - it.fixed);
                fits.max(0.0).sqrt().clamp(LEAST, 1.0).min(share + UP)
            }
        };
        let time = shot.time(share);
        engine.note(
            Duration::from_secs_f64(time / 1e3),
            Duration::from_secs_f64(it.budget / 1e3),
            1.0,
        );
        let full = time / of(share);
        last.push(full);
        scales.push(full / learnt);
        if index < WARM_UP {
            continue;
        }
        score.pictures += 1;
        score.late += u64::from(time > it.budget);
        score.very_late += u64::from(time > it.budget * 1.5);
        score.hopeless += u64::from(shot.time(LEAST) > it.budget);
        score.worst = score.worst.max(time / it.budget);
        score.share += share;
        score.moved += (share - before).abs();
    }
}

pub(crate) fn contest(options: &ContestOptions) -> Result<Envelope, Envelope> {
    let train: Vec<_> = read_all(&options.train)?.into_iter().flatten().collect();
    let train: Vec<_> = train.iter().map(|row| ([row[1], row[2], row[3]], row[4])).collect();
    let mut plays = Vec::new();
    for (path, rows) in options.test.iter().zip(read_all(&options.test)?) {
        let ratio = PathBuf::from(path.display().to_string().replace(".txt", "-ratio.txt"));
        let ratios: Vec<_> =
            read(&ratio)?.iter().map(|row| (row[0], [row[6] / row[4], row[5] / row[4]])).collect();
        plays.push(shots(&rows, &ratios, options.less_fixed));
    }
    let all: Vec<f64> = plays.iter().flatten().map(|shot| shot.full).collect();
    let halves: Vec<f64> = plays.iter().flatten().map(|shot| shot.small[0]).collect();
    // As if a picture took fixed + pixels x share x share.
    let (usual, fixed) = (middle(&all), ((4.0 * middle(&halves) - 1.0) / 3.0).clamp(0.0, 0.9));
    let learn_from = |play: usize| -> Map {
        if !options.leave_one_out {
            let shots: Vec<_> = train.iter().map(|(place, time)| (place, *time)).collect();
            return Map::learn(&shots, options.nearest);
        }
        let others = plays.iter().enumerate().filter(|(other, _)| *other != play);
        Map::learn(
            &others
                .flat_map(|(_, it)| it.iter().map(|it| (&it.place, it.full)))
                .collect::<Vec<_>>(),
            options.nearest,
        )
    };
    let maps: Vec<Map> = (0..plays.len()).map(learn_from).collect();
    let known: Vec<Vec<(f64, bool)>> = (plays.iter().zip(&maps))
        .map(|(shots, map)| shots.iter().map(|shot| map.at(&shot.place)).collect())
        .collect();
    let learnt: Vec<Vec<f64>> =
        known.iter().map(|it| it.iter().map(|(time, _)| *time).collect()).collect();
    let mut rows = Vec::new();
    for share in &options.budgets {
        for (name, way) in WAYS {
            let targets =
                if matches!(way, Way::Whole | Way::Engine) { &[0.8][..] } else { &options.targets };
            for target in targets {
                let mut score = Score::default();
                for (shots, learnt) in plays.iter().zip(&learnt) {
                    let budget = usual * share;
                    play(
                        way,
                        shots,
                        &Setting { learnt, fixed, budget, target: *target },
                        &mut score,
                    );
                }
                rows.push(score.describe(name, *share, *target));
            }
        }
    }
    // How well the place says what a picture takes, and how well the picture before does.
    let (mut place, mut before, mut flat) = (Vec::new(), Vec::new(), Vec::new());
    for (shots, learnt) in plays.iter().zip(&learnt) {
        let scales: Vec<_> = shots.iter().zip(learnt).map(|(it, time)| it.full / time).collect();
        let scale = middle(&scales);
        for (pair, learnt) in shots.windows(2).zip(learnt.iter().skip(1)) {
            place.push((pair[1].full / (learnt * scale) - 1.0).abs());
            before.push((pair[1].full / pair[0].full - 1.0).abs());
            flat.push((pair[1].full / usual - 1.0).abs());
        }
    }
    let known: Vec<bool> = known.iter().flatten().map(|(_, is_known)| *is_known).collect();
    let share_known = known.iter().filter(|it| **it).count() as f64 / known.len() as f64;
    let data = json!({ "usual_ms": usual, "fixed": fixed, "error_place": middle(&place),
        "error_before": middle(&before), "error_constant": middle(&flat), "known": share_known, "rows": rows });
    Ok(Envelope::success("compared".to_owned(), data))
}

fn shots(rows: &[Vec<f64>], ratios: &[(f64, [f64; 2])], less_fixed: f64) -> Vec<Shot> {
    let mut found = Vec::new();
    for row in rows {
        // The middle of the five nearest, because single ones have noise.
        let next = ratios.partition_point(|(tick, _)| *tick < row[0]);
        let from = next.saturating_sub(2).min(ratios.len().saturating_sub(5));
        let near = &ratios[from..(from + 5).min(ratios.len())];
        let half = middle(&near.iter().map(|(_, it)| it[0]).collect::<Vec<_>>()).clamp(0.25, 1.0);
        let most = middle(&near.iter().map(|(_, it)| it[1]).collect::<Vec<_>>()).clamp(half, 1.0);
        let fixed = ((4.0 * half - 1.0) / 3.0).max(0.0);
        let gone = fixed * (1.0 - 1.0 / less_fixed);
        let small = [half, most].map(|it| (it - gone) / (1.0 - gone));
        found.push(Shot { place: [row[1], row[2], row[3]], full: row[4] * (1.0 - gone), small });
    }
    found
}

fn read_all(paths: &[PathBuf]) -> Result<Vec<Vec<Vec<f64>>>, Envelope> {
    paths.iter().map(read).collect()
}

fn read(path: &PathBuf) -> Result<Vec<Vec<f64>>, Envelope> {
    let text = fs::read_to_string(path).map_err(|error| {
        Envelope::bad_input(format!("{}: {error}", path.display()), Value::Null)
    })?;
    let row = |line: &str| line.split(',').filter_map(|it| it.parse().ok()).collect();
    Ok(text.lines().map(row).collect())
}
