//! A person plays: the only commands that read the clock and the devices.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::{thread, time::Instant};

use clap::Args;
use forja_audio::Volumes;
use forja_core::{Game, Input, MAX_TICKS_PER_SECOND, Simulation};
use forja_platform::{ControlMap, Platform, PlatformError, WindowOptions};
use forja_render::{Art, WindowRenderer};
use forja_schema::{Forces, Look};
use serde_json::{Value, json};

#[cfg(not(target_arch = "wasm32"))]
use crate::ahead::Ahead;
use crate::envelope::Envelope;
use crate::files::read_bindings;
use crate::levels::LevelFiles;
use crate::pace::Pace;
#[cfg(not(target_arch = "wasm32"))]
use crate::pace::Rate;
use crate::quality::QualityMode;
use crate::report::{describe, frame_of, render_failure, status_name, with_warnings};
#[cfg(not(target_arch = "wasm32"))]
use crate::resolution::ready_to_enlarge;
use crate::save::SavedGame;
use crate::screen::{Picture, Screen};
use crate::sound::LiveSound;
use crate::times::{Clock, Press, Spread};

/// How long the last picture stays after the game ends.
const SECONDS_AFTER_THE_END: u32 = 2;
/// The system may wake the program up to this much late, so the last stretch is slept in steps.
#[cfg(not(target_arch = "wasm32"))]
const WAKE_UP_ERROR: Duration = Duration::from_millis(2);
/// A hidden game looks this often whether it is visible again, if no event wakes it up before.
const HIDDEN_WAIT: Duration = Duration::from_millis(250);
/// SDL waits whole milliseconds and does not wait at all for less.
#[cfg(not(target_arch = "wasm32"))]
const SHORTEST_WAIT: Duration = Duration::from_millis(1);
#[cfg(not(target_arch = "wasm32"))]
const SHORT_STEP: Duration = Duration::from_micros(200);

/// Loads what a level draws, which has a look now.
type ShowLevel<'a> = dyn FnMut(Option<&str>, Option<&Look>) -> Result<(), Envelope> + 'a;

#[derive(Args)]
pub(crate) struct PlayOptions {
    scene: String,
    /// File that says which keys, buttons, sticks and wheels do what
    #[arg(long)]
    bindings: String,
    #[command(flatten)]
    from: SavedGame,
    /// Stop after this many ticks
    #[arg(long)]
    ticks: Option<u64>,
    /// Give each picture to the screen at once: sooner by up to one refresh, but it may be cut in two
    #[arg(long, conflicts_with = "vsync")]
    tear: bool,
    /// Never cut a picture, which is what happens without it too
    #[arg(long, hide = true)]
    vsync: bool,
    /// What to prefer. The game decides the rest while it is played, for this computer and this screen
    #[arg(long, value_enum, default_value_t)]
    quality_mode: QualityMode,
    /// Pictures to show in a second instead of those that the game asks for, up to its ticks. A slower
    /// screen shows fewer
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_TICKS_PER_SECOND)))]
    fps: Option<u32>,
    /// Always draw every pixel, also when the computer cannot show enough pictures per second with them
    #[arg(long)]
    keep_resolution: bool,
    #[arg(long)]
    fullscreen: bool,
    /// Most force of the wheel, and rumble of a gamepad, in percent; start low with a strong wheel
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u8).range(..=100))]
    force: u8,
    /// Turn the wheel to the other side, for one that pushes the wrong way
    #[arg(long)]
    reverse_force: bool,
    /// File that says which events are heard, and the music; silent without it
    #[arg(long)]
    sounds: Option<String>,
    /// Sound prepared at a time, in frames: less is heard sooner, more avoids cuts on a slow
    /// computer. 128, or 2.7 ms at 48 kHz, unless said otherwise; a browser chooses its own
    #[arg(long, value_parser = clap::value_parser!(u32).range(16..=8192))]
    sound_buffer: Option<u32>,
    /// Volume of the music in percent; 50 sounds about half as loud
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(..=100))]
    music_volume: u8,
    /// Volume of every other sound in percent
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(..=100))]
    effects_volume: u8,
    /// Each sound comes from its side as around a head; only for headphones
    #[arg(long)]
    headphones: bool,
    #[arg(long, default_value_t = 1280, value_parser = clap::value_parser!(u32).range(1..=16384))]
    width: u32,
    #[arg(long, default_value_t = 720, value_parser = clap::value_parser!(u32).range(1..=16384))]
    height: u32,
}

impl PlayOptions {
    /// The forces as this player wants them.
    fn limit(&self, forces: Forces) -> Forces {
        let mut forces = forces.scaled(f32::from(self.force) / 100.0);
        if self.reverse_force {
            forces.push = -forces.push;
        }
        forces
    }

    /// How often pictures of a game `G` should come.
    #[cfg(not(target_arch = "wasm32"))]
    fn rate<G: Game>(&self, platform: &Platform) -> Rate {
        let wanted = self.fps.unwrap_or(G::PICTURES_PER_SECOND).min(G::TICKS_PER_SECOND);
        let asked = Rate { wanted, screen: platform.screen_rate(), tears: self.tear };
        if self.fps.is_none() && self.quality_mode == QualityMode::Performance {
            asked.fastest(G::TICKS_PER_SECOND)
        } else {
            asked
        }
    }

    fn volumes(&self) -> Volumes {
        let [music, effects] =
            [self.music_volume, self.effects_volume].map(|percent| f32::from(percent) / 100.0);
        Volumes { music, effects }
    }
}

/// Opens a window and plays until the game ends or the player closes it.
pub(crate) async fn live<G: Game>(game: &G, options: &PlayOptions) -> Result<Envelope, Envelope> {
    let levels = Arc::new(LevelFiles::read(game, &options.scene)?);
    let mut simulation = options.from.simulation(game, &levels)?;
    let art = {
        let world = simulation.world();
        art_of(&levels, None, (world.level(), world.look.as_ref()), options)?
    };
    let controls = read_bindings::<G>(&options.bindings, &art.fonts)?;
    let mut platform = Platform::new().map_err(platform_failure)?;
    let mut sound = match &options.sounds {
        Some(sounds) => {
            let volumes = options.volumes();
            LiveSound::open(&platform, sounds, volumes, options.headphones, options.sound_buffer)?
        }
        None => LiveSound::silent(),
    };
    let window = platform
        .open_window(&WindowOptions {
            title: program_name(),
            size: (options.width, options.height),
            fullscreen: options.fullscreen,
            capture_mouse: controls.uses_mouse_motion(),
            close_on_escape: !controls.uses_escape(),
        })
        .map_err(platform_failure)?;
    platform.use_touch(controls.touch_pad());
    let renderer = WindowRenderer::open(window.clone(), !options.tear).await;
    let mut renderer = renderer.map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    drop(art);
    let clock = Clock::start();
    let screen = Screen::start(
        renderer,
        Some(window),
        clock,
        (options.quality_mode, options.keep_resolution),
    );
    #[cfg(target_arch = "wasm32")]
    if let Some(picture) = picture_of(&platform, &simulation, (options, clock.now(), None)) {
        screen.warm_up(&picture).await;
    }
    platform.show_window().map_err(platform_failure)?;
    #[cfg(not(target_arch = "wasm32"))]
    let ahead = {
        let levels = Arc::clone(&levels);
        Ahead::start(move |level| levels.prepare_art(level).ok())
    };
    #[cfg(not(target_arch = "wasm32"))]
    ahead.prepare(&levels.scene(simulation.world().level()).levels);
    let mut show_level = |level: Option<&str>, look: Option<&Look>| {
        #[cfg(not(target_arch = "wasm32"))]
        let ready = level.and_then(|level| ahead.take(level));
        #[cfg(target_arch = "wasm32")]
        let ready = None;
        let art = art_of(&levels, ready, (level, look), options)?;
        read_bindings::<G>(&options.bindings, &art.fonts)?;
        #[cfg(not(target_arch = "wasm32"))]
        screen.load(art);
        #[cfg(not(target_arch = "wasm32"))]
        ahead.prepare(&levels.scene(level).levels);
        #[cfg(target_arch = "wasm32")]
        screen.load(&art);
        Ok(())
    };
    let ended = run(
        &mut simulation,
        (&mut platform, &controls, &screen, &mut sound),
        &mut show_level,
        (options, clock),
    )
    .await;
    platform.feel(&Forces::default());
    let times = screen.finish();

    let status = simulation.status();
    let mut data =
        describe(simulation.world(), status, &simulation.forces(), &simulation.sound_loops(), &[])?;
    let times = match times {
        Ok(times) => times,
        Err(error) => return Err(render_failure(error).with_data(data)),
    };
    let (pauses, rules) = ended?;
    if let Value::Object(fields) = &mut data {
        fields.insert("frames_shown".to_string(), json!(times.shown()));
        fields.insert("pictures".to_string(), times.describe());
        fields.insert("rules_ms".to_string(), rules.describe());
        fields.insert("pauses".to_string(), json!(pauses));
        fields.insert("sound".to_string(), sound.describe());
    }
    let ticks = simulation.world().ticks_played();
    let summary = format!("{} after {ticks} ticks", status_name(status));
    let mut envelope = with_warnings(Envelope::success(summary, data), simulation.world());
    if options.fps.is_some_and(|fps| fps > G::TICKS_PER_SECOND) {
        envelope = envelope.with_warning(format!(
            "`--fps` was {0}, because the game has {0} ticks per second and more pictures would show the same",
            G::TICKS_PER_SECOND
        ));
    }
    Ok(sound.warnings().into_iter().fold(envelope, Envelope::with_warning))
}

/// Plays until the end. Returns how many times the game was hidden, which pauses it, and what each
/// tick took.
async fn run<G: Game>(
    simulation: &mut Simulation<'_, G>,
    (platform, controls, screen, sound): (&mut Platform, &ControlMap, &Screen, &mut LiveSound),
    show_level: &mut ShowLevel<'_>,
    (options, clock): (&PlayOptions, Clock),
) -> Result<(u64, Spread), Envelope> {
    let (mut pauses, mut rules) = (0_u64, Spread::default());
    let ticks = options.ticks.unwrap_or(u64::MAX).saturating_add(simulation.world().ticks_played());
    let mut pace = Pace::new(G::TICKS_PER_SECOND, clock.now());
    let mut ticks_after_the_end = G::TICKS_PER_SECOND.saturating_mul(SECONDS_AFTER_THE_END);
    while simulation.world().ticks_played() < ticks && ticks_after_the_end > 0 {
        wait_for_tick(platform, screen, || pace.left(clock.now())).await;
        if platform.is_hidden() {
            pauses = pauses.saturating_add(1);
            pause(platform, sound).await;
            screen.note_hidden();
        }
        if platform.is_closing() || screen.has_failed() {
            break;
        }
        let input_at = clock.now();
        let press = platform.take_press();
        let press = press.map(|ago| Press { at: input_at.saturating_sub(ago), read_at: input_at });
        let input = Input::from(&controls.read(platform.controls()));
        let level = simulation.world().level().map(str::to_string);
        let goes_on = simulation.step(&input);
        rules.note(clock.now().saturating_sub(input_at));
        if goes_on {
            let now = simulation.world().level();
            if now != level.as_deref() {
                show_level(now, simulation.world().look.as_ref())?;
            }
            sound.play_events(simulation.world());
        } else {
            ticks_after_the_end = ticks_after_the_end.saturating_sub(1);
        }
        sound.set_music(&simulation.music());
        sound.set_loops(&simulation.sound_loops(), simulation.world(), G::TICK_SECONDS);
        platform.feel(&options.limit(simulation.forces()));
        if let Some(picture) = picture_of(platform, simulation, (options, input_at, press)) {
            screen.show(picture);
        }
        pace.played(clock.now());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(begun) = screen.last_begun()
            && options.rate::<G>(platform).fits_ticks(G::TICKS_PER_SECOND)
        {
            pace.follow(begun);
        }
    }
    Ok((pauses, rules))
}

/// What `level` draws with, which `ready` has if it was loaded before.
#[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "a page has no such option"))]
fn art_of(
    levels: &LevelFiles,
    ready: Option<Art>,
    (level, look): (Option<&str>, Option<&Look>),
    options: &PlayOptions,
) -> Result<Art, Envelope> {
    let art = match ready {
        Some(mut art) => {
            art.looks.extend(look.cloned());
            art
        }
        None => levels.load_art(level, look)?,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let art = if options.keep_resolution { art } else { ready_to_enlarge(art) };
    Ok(art)
}

/// The game as it is now. A phone has no place to draw since a moment before it says that the game is
/// hidden.
#[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "a page has no such option"))]
fn picture_of<G: Game>(
    platform: &Platform,
    simulation: &Simulation<'_, G>,
    (options, input_at, press): (&PlayOptions, Duration, Option<Press>),
) -> Option<Picture> {
    Some(Picture {
        frame: frame_of::<G>(simulation.world()),
        marks: platform.touch_marks(),
        window: Some(platform.surface().ok()?),
        size: platform.window_pixels(),
        input_at,
        presses: press.into_iter().collect(),
        #[cfg(not(target_arch = "wasm32"))]
        rate: options.rate::<G>(platform),
    })
}

/// Waits until the player can see the game again. What they did meanwhile does not count.
async fn pause(platform: &mut Platform, sound: &LiveSound) {
    platform.feel(&Forces::default());
    sound.set_paused(true);
    while platform.is_hidden() && !platform.is_closing() {
        platform.wait(HIDDEN_WAIT).await;
    }
    platform.controls().begin_tick();
    platform.take_press();
    sound.set_paused(false);
}

/// Sleeps until the tick is due and reads the devices last, so the tick sees the newest input.
#[cfg(not(target_arch = "wasm32"))]
async fn wait_for_tick(platform: &mut Platform, _: &Screen, left: impl Fn() -> Duration) {
    while !platform.is_closing() {
        let left = left();
        if left.is_zero() {
            break;
        } else if left >= WAKE_UP_ERROR.saturating_add(SHORTEST_WAIT) {
            platform.wait(left.saturating_sub(WAKE_UP_ERROR)).await;
        } else {
            thread::sleep(left.min(SHORT_STEP));
        }
    }
    platform.poll();
}

/// Shows the newest picture when no tick is due, and gives the thread back to the page until its next
/// picture. The ticks that are due by then are played together, each with what was pressed until it.
#[cfg(target_arch = "wasm32")]
async fn wait_for_tick(platform: &mut Platform, screen: &Screen, left: impl Fn() -> Duration) {
    platform.poll();
    while !left().is_zero() {
        screen.draw();
        platform.wait(left()).await;
        if platform.is_hidden() {
            break;
        }
    }
}

/// Lists the devices and, for `seconds`, the lowest and highest value of each control that moves.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn watch_devices(seconds: u32) -> Result<Envelope, Envelope> {
    let mut platform = Platform::new().map_err(platform_failure)?;
    let (start, length) = (Instant::now(), Duration::from_secs(seconds.into()));
    while start.elapsed() < length && !platform.is_closing() {
        platform.wait(length.saturating_sub(start.elapsed()).max(SHORTEST_WAIT)).await;
    }
    let devices = platform.devices();
    let summary = format!("{} device(s) connected", devices.len());
    let data = json!({ "devices": devices, "moved": platform.controls().moved() });
    Ok(Envelope::success(summary, data))
}

pub(crate) fn program_name() -> String {
    if cfg!(target_arch = "wasm32") {
        return "game".to_string();
    }
    let path = std::env::current_exe().unwrap_or_default();
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub(crate) fn platform_failure(error: PlatformError) -> Envelope {
    Envelope::tool_missing(
        format!("the window or the devices are not available: {error}"),
        "Run it on a computer with a screen. Without one, use `run` and `capture`.",
    )
}
