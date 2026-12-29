//! An experiment, not used by `play`: chooses the pixels of each picture from what it is expected to take,
//! before it is late. `Resolution` waits for three late pictures instead. The test compares both.
//!
//! Two ideas from outside of graphics. A model of two numbers that learns while it runs, as the controls
//! of a machine do, says what a picture takes. The mistakes of that model are counted, whatever they
//! look like, to leave as much room as makes one picture in fifty late (adaptive conformal prediction).

use std::time::Duration;

const LEAST: f32 = 0.5;
const STEP: f32 = 0.05;
/// Pictures that take longer than expected plus the room, as a share of all.
const LATE: f64 = 0.02;
/// How fast the room changes, in budgets.
const ROOM_STEP: f64 = 0.02;
/// How fast the model follows what a picture takes, up and down.
const RISE: f64 = 0.5;
const FALL: f64 = 0.1;
/// Pictures with time to spare before more pixels are drawn, and how much must be spare.
const CALM: u32 = 40;
const SPARE: f64 = 0.03;
/// The fixed part until something is known, and the pictures that tell it after a change.
const FIXED: f64 = 0.2;
const TRIAL: usize = 6;

pub(crate) struct Forecast {
    share: f32,
    /// What a picture with every pixel takes, in budgets, and the part of it that pixels do not change.
    whole: f64,
    fixed: f64,
    room: f64,
    calm: u32,
    work: f64,
    /// The share before the last change, and what a picture took then.
    trial: Option<(f32, f64)>,
    /// What each picture took since then, and what the last two would take with every pixel.
    times: Vec<f64>,
    seen: [f64; 2],
}

impl Default for Forecast {
    fn default() -> Self {
        Self {
            share: 1.0,
            whole: 0.0,
            fixed: FIXED,
            room: 0.05,
            calm: 0,
            work: 0.0,
            trial: None,
            times: Vec::new(),
            seen: [0.0; 2],
        }
    }
}

impl Forecast {
    pub(crate) fn share(&self) -> f32 {
        self.share
    }

    /// Before a picture is drawn: how much work it seems to have, in any unit, from what the engine already
    /// knows of it, such as its lamps, particles and triangles. Only how it changes counts.
    pub(crate) fn about_to_draw(&mut self, work: f64) {
        if self.work > 0.0 && (work / self.work - 1.0).abs() > 0.05 {
            let more = work / self.work;
            self.whole *= more;
            self.seen = self.seen.map(|it| it * more);
            // What was measured before was of other work.
            (self.trial, self.work) = (None, work);
            self.times.clear();
            self.choose();
        } else if self.work == 0.0 {
            self.work = work;
        }
    }

    /// What a picture takes at `share`, in budgets.
    fn expected(&self, share: f32) -> f64 {
        self.whole * self.part(share)
    }

    fn part(&self, share: f32) -> f64 {
        self.fixed + (1.0 - self.fixed) * f64::from(share * share)
    }

    pub(crate) fn note(&mut self, time: Duration, budget: Duration) {
        let time = time.as_secs_f64() / budget.as_secs_f64();
        if self.whole == 0.0 {
            self.whole = time / self.part(self.share);
        }
        let is_over = time > self.expected(self.share) + self.room;
        let step = if is_over { 1.0 - LATE } else { -LATE };
        self.room = (self.room + ROOM_STEP * step).clamp(0.02, 0.3);
        // A change of share tells which part of the time is of the pixels, once a few pictures show it.
        self.times.push(time);
        if let Some((share, before)) = self.trial
            && self.times.len() >= TRIAL
        {
            let (old, new) = (f64::from(share * share), f64::from(self.share * self.share));
            // now / before = part(new) / part(old), solved for the fixed part.
            let ratio = middle_of(&self.times) / before;
            let below = 1.0 - new - ratio * (1.0 - old);
            if below.abs() > 0.05 {
                let found = ((ratio * old - new) / below).clamp(0.0, 0.98);
                self.fixed += (found - self.fixed) * ((old - new).abs() * 3.0).min(1.0);
                self.whole = middle_of(&self.times) / self.part(self.share);
                self.seen = [self.whole; 2];
            }
            self.trial = None;
        }
        if self.times.len() > TRIAL {
            self.times.remove(0);
        }
        // What was learned may be of another place.
        self.fixed += (FIXED - self.fixed) * 0.0001;
        // One long picture alone has another cause: the middle one of the last three counts.
        let now = time / self.part(self.share);
        let [one, two] = self.seen;
        let whole = if one == 0.0 { now } else { one.min(two).max(one.max(two).min(now)) };
        self.seen = [two, now];
        self.whole += (whole - self.whole) * if whole > self.whole { RISE } else { FALL };
        let before = self.share;
        self.choose();
        if self.share != before {
            if self.trial.is_none() {
                self.trial = Some((before, middle_of(&self.times)));
            }
            self.times.clear();
        }
    }

    fn fits(&self, share: f32, spare: f64) -> bool {
        self.expected(share) + self.room + spare <= 1.0
    }

    fn choose(&mut self) {
        if !self.fits(self.share, 0.0) {
            self.calm = 0;
            // When pixels are hardly what takes the time, fewer of them are for nothing.
            if self.fixed > 0.85 {
                self.share = 1.0;
                return;
            }
            while self.share > LEAST + 0.001 && !self.fits(self.share, 0.0) {
                self.share = (self.share - STEP).max(LEAST);
            }
        } else if self.share < 1.0 && self.fits((self.share + STEP).min(1.0), SPARE) {
            self.calm = self.calm.saturating_add(1);
            if self.calm >= CALM {
                self.calm = 0;
                self.share = (self.share + STEP).min(1.0);
            }
        } else {
            self.calm = 0;
        }
    }
}

fn middle_of(times: &[f64]) -> f64 {
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::print_stderr)]

    use super::*;
    use crate::resolution::Resolution;

    const BUDGET: Duration = Duration::from_micros(16_667);
    const PICTURES: u32 = 18_000;

    /// Numbers from 0 to 1 that are always the same.
    struct Chance(u64);

    impl Chance {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 40) as f64 / (1_u64 << 24) as f64
        }
    }

    fn wave(at: f64) -> f64 {
        // From -1 to 1 and back, smoothly.
        let part = (at / std::f64::consts::TAU).rem_euclid(1.0) * 2.0 - 1.0;
        4.0 * part * (part.abs() - 1.0)
    }

    /// Milliseconds of a picture that pixels do not change, and those of all its pixels.
    type Load = fn(f64) -> (f64, f64);

    /// Loads in seconds of play: a camera that walks to a heavy place and back, fights that come at once,
    /// both, rules that take all the time, and a computer with time to spare.
    const LOADS: [(&str, Load); 5] = [
        ("walk", |at| (3.0, 11.0 + 6.0 * wave(at * 0.3))),
        ("fights", |at| (3.0, if at % 10.0 < 3.0 { 20.0 } else { 9.0 })),
        ("both", |at| (4.0, 10.0 + 4.0 * wave(at * 0.2) + if at % 7.0 < 2.0 { 7.0 } else { 0.0 })),
        ("rules", |at| (18.0 + wave(at * 0.5), 0.5)),
        ("spare", |at| (2.0, 8.0 + wave(at * 0.4))),
    ];

    /// Late pictures in percent, the pixels drawn in percent, and changes in a minute. Pictures differ by
    /// some 3 percent, and one in 200 takes much longer whatever its pixels are.
    fn play(
        load: Load,
        seed: u64,
        mut share: impl FnMut(Option<Duration>, f64) -> f32,
    ) -> [f64; 3] {
        let mut chance = Chance(seed);
        let (mut late, mut pixels, mut changes, mut before) = (0, 0.0, 0, 1.0);
        let mut time = None;
        for picture in 0..PICTURES {
            let (fixed, whole) = load(f64::from(picture) / 60.0);
            // What the engine counts misses a third of what changes.
            let now = share(time, 12.0 + (fixed + whole - 12.0) * 0.67);
            changes += u32::from(now != before);
            before = now;
            let noise = 1.0 + 0.03 * ((0..4).map(|_| chance.next()).sum::<f64>() - 2.0) * 1.7;
            let stop = if chance.next() < 0.005 { 10.0 } else { 0.0 };
            let ms = (fixed + whole * f64::from(now * now)) * noise + stop;
            let took = Duration::from_secs_f64(ms / 1000.0);
            late += u32::from(took > BUDGET);
            pixels += f64::from(now * now);
            time = Some(took);
        }
        let count = f64::from(PICTURES);
        [
            f64::from(late) * 100.0 / count,
            pixels * 100.0 / count,
            f64::from(changes) * 3600.0 / count,
        ]
    }

    #[test]
    fn knowing_the_work_before_it_is_drawn_keeps_more_pixels() {
        for (name, load) in LOADS {
            let mean = |all: [[f64; 3]; 3]| {
                [0, 1, 2].map(|column| all.iter().map(|one| one[column]).sum::<f64>() / 3.0)
            };
            let waits = mean([1, 2, 3].map(|seed| {
                let mut it = Resolution::default();
                play(load, seed, |time, _| {
                    if let Some(time) = time {
                        it.note(time, BUDGET, 1.0);
                    }
                    it.share(1.0)
                })
            }));
            let expects = mean([1, 2, 3].map(|seed| {
                let mut it = Forecast::default();
                play(load, seed, |time, _| {
                    if let Some(time) = time {
                        it.note(time, BUDGET);
                    }
                    it.share()
                })
            }));
            let knows = mean([1, 2, 3].map(|seed| {
                let mut it = Forecast::default();
                play(load, seed, |time, work| {
                    if let Some(time) = time {
                        it.note(time, BUDGET);
                    }
                    it.about_to_draw(work);
                    it.share()
                })
            }));
            eprintln!("{name}: late %, pixels %, changes a minute");
            eprintln!("  now {waits:.1?}, forecast {expects:.1?}, knowing the work {knows:.1?}");
            // Late pictures for another cause are half of one percent, and no way avoids them.
            assert!(knows[0] <= waits[0] + 1.0 && knows[1] >= waits[1], "{name}");
        }
    }

    /// A picture that was really drawn: its time at the whole size, and the part of it at 0.5 and 0.75.
    struct Shot {
        full: f64,
        small: [f64; 2],
    }

    impl Shot {
        fn time(&self, share: f32) -> f64 {
            let (x, [half, most]) = (f64::from(share * share), self.small);
            self.full
                * if x < 0.5625 {
                    half + (most - half) * (x - 0.25) / 0.3125
                } else {
                    most + (1.0 - most) * (x - 0.5625) / 0.4375
                }
        }
    }

    /// The times that `trace` of the branch claude/project-thread-8hqdbg wrote, read as its `contest` does.
    fn shots_of(path: &std::path::Path) -> Vec<Shot> {
        let read = |path: &std::path::Path| -> Vec<Vec<f64>> {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines()
                .map(|it| it.split(',').filter_map(|it| it.parse().ok()).collect())
                .collect()
        };
        let name = path.to_str().unwrap().replace(".txt", "-ratio.txt");
        let ratios = read(name.as_ref());
        let shot = |row: Vec<f64>| {
            let next = ratios.partition_point(|it| it[0] < row[0]);
            let from = next.saturating_sub(2).min(ratios.len() - 5);
            let part = |column: usize| {
                middle_of(
                    &ratios[from..from + 5].iter().map(|it| it[column] / it[4]).collect::<Vec<_>>(),
                )
            };
            let half = part(6).clamp(0.25, 1.0);
            Shot { full: row[4], small: [half, part(5).clamp(half, 1.0)] }
        };
        read(path).into_iter().map(shot).collect()
    }

    type Choose<'a> = &'a mut dyn FnMut(Option<Duration>, f64) -> f32;

    /// Avoidable late pictures and pictures over 1.5 budgets in percent, middle share, changes in 1,000.
    fn replay(shots: &[Shot], budget: f64, share: Choose<'_>) -> [f64; 4] {
        let (mut sums, mut before, mut time) = ([0.0; 4], 1.0, None);
        for (index, shot) in shots.iter().enumerate() {
            let now = share(time, shot.full);
            let took = shot.time(now);
            time = Some(Duration::from_secs_f64(took / budget * BUDGET.as_secs_f64()));
            if index >= 30 {
                let is_avoidable = shot.time(LEAST) <= budget;
                sums[0] += f64::from(u8::from(took > budget && is_avoidable)) * 100.0;
                sums[1] += f64::from(u8::from(took > budget * 1.5)) * 100.0;
                sums[2] += f64::from(now);
                sums[3] += f64::from(u8::from(now != before)) * 1000.0;
            }
            before = now;
        }
        sums.map(|it| it / (shots.len() - 30) as f64)
    }

    /// FORJA_TIMES=FOLDER cargo test -p forja-cli --lib real_pictures -- --ignored --nocapture
    #[test]
    #[ignore = "it needs the times that another branch measured"]
    fn on_real_pictures_against_the_last_four() {
        use crate::resolution_last::Resolution as LastFour;
        let folder = std::path::PathBuf::from(std::env::var("FORJA_TIMES").unwrap());
        for kind in ["lava-test-2", "lava-test-c", "swift-test-c"] {
            let mut files: Vec<_> =
                std::fs::read_dir(&folder).unwrap().map(|it| it.unwrap().path()).collect();
            files.retain(|it| {
                let name = it.file_name().unwrap().to_str().unwrap();
                name.starts_with(kind) && !name.contains("ratio")
            });
            let plays: Vec<_> = files.iter().map(|it| shots_of(it)).collect();
            let usual = middle_of(&plays.iter().flatten().map(|it| it.full).collect::<Vec<_>>());
            for budget in [1.25, 1.6, 2.2] {
                eprintln!(
                    "{kind} x{} budget {budget}: avoidable late %, very late %, share, changes in 1000",
                    plays.len()
                );
                for way in [
                    "main",
                    "last four",
                    "last four, 7 % less time",
                    "last four, 14 % less time",
                    "forecast",
                    "forecast, work less a third",
                    "forecast, exact work",
                ] {
                    let mut sum = [0.0; 4];
                    for shots in &plays {
                        let (mut old, mut four, mut it) =
                            (Resolution::default(), LastFour::default(), Forecast::default());
                        let mut choose = |time: Option<Duration>, full: f64| {
                            if let Some(time) = time {
                                match way {
                                    "main" => old.note(time, BUDGET, 1.0),
                                    "last four" => four.note(time, BUDGET, 1.0),
                                    // As sharp as the forecast, or less.
                                    "last four, 7 % less time" => {
                                        four.note(time, BUDGET.mul_f64(0.93), 1.0);
                                    }
                                    "last four, 14 % less time" => {
                                        four.note(time, BUDGET.mul_f64(0.86), 1.0);
                                    }
                                    _ => it.note(time, BUDGET),
                                }
                            }
                            match way {
                                "main" => return old.share(1.0),
                                "last four"
                                | "last four, 7 % less time"
                                | "last four, 14 % less time" => {
                                    return four.share(1.0);
                                }
                                "forecast, exact work" => it.about_to_draw(full),
                                "forecast, work less a third" => {
                                    it.about_to_draw(usual + (full - usual) * 0.67);
                                }
                                _ => {}
                            }
                            it.share()
                        };
                        let one = replay(shots, usual * budget, &mut choose);
                        sum = std::array::from_fn(|at| sum[at] + one[at] / plays.len() as f64);
                    }
                    eprintln!("  {way:30} {sum:.2?}");
                }
            }
        }
    }
}
