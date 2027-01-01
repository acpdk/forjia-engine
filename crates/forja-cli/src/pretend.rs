//! A play without a window: a log goes at its real pace on a pretended screen, to tell how long a press
//! takes until it is seen. No rule sees it.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::thread;
use std::time::Duration;

use forja_core::{Game, World};
use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, Renderer};
use serde_json::json;

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::pace::{Pace, Rate};
use crate::quality::QualityMode;
use crate::report::{frame_of, render_failure};
use crate::screen::{Easel, Picture, Screen};
use crate::times::{Clock, Press, Spread};

/// Pictures of the first level that are drawn before the play, while the driver prepares its shaders.
const WARM_UP: u32 = 5;
/// From one pretended press to the next. No usual rate of pictures or ticks has a whole number of turns in
/// it, so the presses come at every moment between two of them, as those of a person.
const BETWEEN_PRESSES: Duration = Duration::from_micros(43_633);

/// Takes the last picture at each of its turns, as a real one that never tears.
struct PretendedScreen {
    renderer: Renderer,
    clock: Clock,
    turn: Duration,
    has_picture: bool,
}

impl Easel for PretendedScreen {
    fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        self.renderer.load(art)
    }

    fn move_to(&mut self, _: SurfaceHandle) {}

    fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.renderer.resolution(frame)
    }

    fn limit_resolution(&mut self, most: f32) {
        self.renderer.limit_resolution(most);
    }

    fn had_shared_work(&self) -> bool {
        self.renderer.had_shared_work()
    }

    fn draw(&mut self, picture: &Picture) -> Result<bool, RenderError> {
        self.renderer.draw(&picture.frame, picture.size.0, picture.size.1)?;
        self.has_picture = true;
        Ok(true)
    }

    fn present(&mut self) -> Result<(), RenderError> {
        Ok(())
    }

    fn begin(&mut self) -> Result<(), RenderError> {
        if std::mem::take(&mut self.has_picture) {
            thread::sleep(until_next_turn(self.clock.now(), self.turn));
        }
        Ok(())
    }
}

fn until_next_turn(now: Duration, turn: Duration) -> Duration {
    let turn = turn.as_nanos().max(1);
    let gone = now.as_nanos().checked_rem(turn).unwrap_or_default();
    Duration::from_nanos(u64::try_from(turn.saturating_sub(gone)).unwrap_or(u64::MAX))
}

/// Presses at even times, which the game reads as those of a person but which change nothing in it.
struct Presses {
    next: Duration,
}

impl Presses {
    /// Those until `now`, when the devices are read.
    fn until(&mut self, now: Duration) -> Vec<Press> {
        let mut presses = Vec::new();
        while self.next <= now {
            presses.push(Press { at: self.next, read_at: now });
            self.next = self.next.saturating_add(BETWEEN_PRESSES);
        }
        presses
    }
}

/// Plays the log on a screen that shows `screen_rate` pictures in a second, of which the player may ask for
/// `fps`.
pub(crate) fn measure_presses<G: Game>(
    game: &G,
    files: &Files,
    size: (u32, u32),
    (screen_rate, fps): (u32, Option<u32>),
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let mut replay = files.from.replay(game, &levels, &inputs)?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    let adapter = renderer.adapter_name().to_string();
    let world = replay.world();
    renderer.load(&art_of::<G>(&levels, world)?).map_err(render_failure)?;
    let frame = frame_of::<G>(world);
    for _ in 0..WARM_UP {
        renderer.draw(&frame, size.0, size.1).map_err(render_failure)?;
    }

    let clock = Clock::start();
    let turn = Duration::from_secs(1).checked_div(screen_rate).unwrap_or_default();
    let easel = PretendedScreen { renderer, clock, turn, has_picture: false };
    let screen = Screen::start(easel, None, clock, QualityMode::default());
    let wanted = fps.unwrap_or(G::PICTURES_PER_SECOND).min(G::TICKS_PER_SECOND);
    let rate = Rate { wanted, screen: Some(screen_rate.into()), tears: false };
    let mut pace = Pace::new(G::TICKS_PER_SECOND, clock.now());
    let mut presses = Presses { next: clock.now() };
    let mut rules = Spread::default();
    while !screen.has_failed() {
        thread::sleep(pace.left(clock.now()));
        let input_at = clock.now();
        let level = replay.world().level().map(str::to_string);
        if !replay.step() {
            break;
        }
        rules.note(clock.now().saturating_sub(input_at));
        let world = replay.world();
        if world.level() != level.as_deref() {
            screen.load(art_of::<G>(&levels, world)?);
        }
        screen.show(Picture {
            frame: frame_of::<G>(world),
            marks: Vec::new(),
            window: None,
            size,
            input_at,
            presses: presses.until(input_at),
            rate,
        });
        pace.played(clock.now());
        if let Some(begun) = screen.last_begun()
            && rate.fits_ticks(G::TICKS_PER_SECOND)
        {
            pace.follow(begun);
        }
    }
    let times = screen.finish().map_err(render_failure)?;
    let data = json!({
        "adapter": adapter, "tick": replay.world().ticks_played(),
        "width": size.0, "height": size.1, "screen_rate": screen_rate,
        "frames_shown": times.shown(), "pictures": times.describe(), "rules_ms": rules.describe(),
    });
    let summary = match times.press_to_screen() {
        Some(time) => format!(
            "A press takes {:.2} ms to be on a screen of {screen_rate} pictures per second",
            time.as_secs_f64() * 1000.0
        ),
        None => "The log ended before the picture of any press".to_string(),
    };
    Ok(Envelope::success(summary, data))
}

fn art_of<G: Game>(levels: &LevelFiles, world: &World<G::State>) -> Result<Art, Envelope> {
    let art = levels.load_art_to_play(world.level(), world.look.as_ref())?;
    Ok(Art { enlarges: true, ..art })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_pretended_screen_takes_pictures_at_even_times() {
        let left = [0, 1, 9, 10, 25].map(|now| until_next_turn(now * MS, 10 * MS));
        assert_eq!(left, [10, 9, 1, 10, 5].map(|left| left * MS));
    }

    #[test]
    fn pretended_presses_come_at_every_moment_between_two_pictures() {
        for rate in [60_u32, 72, 75, 120, 144, 165, 240] {
            let turn = 1.0 / f64::from(rate);
            let mut parts = [0_u32; 4];
            for press in (Presses { next: Duration::ZERO }).until(Duration::from_secs(10)) {
                let part = press.at.as_secs_f64() / turn;
                parts[(part.fract() * 4.0) as usize] += 1;
            }
            assert!(parts.iter().all(|count| (45..70).contains(count)), "{rate}: {parts:?}");
        }
    }

    #[test]
    fn each_press_is_read_once() {
        let mut presses = Presses { next: Duration::ZERO };
        let counts = [0, 10, 44, 45, 200].map(|now| presses.until(now * MS).len());
        assert_eq!(counts, [1, 0, 1, 0, 3]);
    }
}
