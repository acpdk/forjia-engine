//! A person plays: the only commands that read the clock and the devices.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::collections::BTreeMap;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::{thread, time::Instant};

use clap::Args;
use forja_assets::Font;
use forja_audio::Volumes;
use forja_core::{Game, Input, Simulation};
#[cfg(target_arch = "wasm32")]
use forja_platform::Instant;
use forja_platform::{ControlMap, Platform, PlatformError, WindowOptions};
use forja_render::WindowRenderer;
use forja_schema::Forces;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::read_bindings;
use crate::levels::LevelFiles;
use crate::menu::{MenuArt, boxes_of, point};
use crate::pace::Pace;
use crate::report::{describe, frame_of, render_failure, status_name, warn_of_hidden_events};
use crate::save::SavedGame;
use crate::screen::{Picture, Screen};
use crate::sound::LiveSound;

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

/// Loads the art of a level and returns that of its menus.
type ShowLevel<'a> = dyn FnMut(Option<&str>) -> Result<MenuArt, Envelope> + 'a;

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
    /// Never tear the picture; it shows up to one screen refresh later
    #[arg(long)]
    vsync: bool,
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
    /// computer. 128 is 2.7 ms at 48 kHz
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(16..=8192))]
    sound_buffer: u32,
    /// Volume of the music in percent; 50 sounds about half as loud
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(..=100))]
    music_volume: u8,
    /// Volume of every other sound in percent
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(..=100))]
    effects_volume: u8,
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

    fn volumes(&self) -> Volumes {
        let [music, effects] =
            [self.music_volume, self.effects_volume].map(|percent| f32::from(percent) / 100.0);
        Volumes { music, effects }
    }
}

/// Opens a window and plays until the game ends or the player closes it.
pub(crate) async fn live<G: Game>(game: &G, options: &PlayOptions) -> Result<Envelope, Envelope> {
    let levels = LevelFiles::read(game, &options.scene)?;
    let mut simulation = options.from.simulation(game, &levels)?;
    let art = levels.load_art(simulation.world().level())?;
    let controls = read_bindings::<G>(&options.bindings, &art.fonts)?;
    let mut platform = Platform::new().map_err(platform_failure)?;
    let mut sound = match &options.sounds {
        Some(sounds) => {
            LiveSound::open(&platform, sounds, options.volumes(), options.sound_buffer)?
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
    let renderer = WindowRenderer::open(window.clone(), options.vsync).await;
    let mut renderer = renderer.map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    let mut menu_art = MenuArt { fonts: art.fonts, pixels: art.pixels };
    let screen = Screen::start(renderer, window);
    #[cfg(target_arch = "wasm32")]
    if let Some(picture) = picture_of(&platform, &simulation, &menu_art.fonts) {
        screen.warm_up(&picture).await;
    }
    platform.show_window().map_err(platform_failure)?;
    let mut show_level = |level: Option<&str>| {
        let art = levels.load_art(level)?;
        read_bindings::<G>(&options.bindings, &art.fonts)?;
        let menu_art = MenuArt { fonts: art.fonts.clone(), pixels: art.pixels.clone() };
        #[cfg(not(target_arch = "wasm32"))]
        screen.load(art);
        #[cfg(target_arch = "wasm32")]
        screen.load(&art);
        Ok(menu_art)
    };
    let pauses = run(
        &mut simulation,
        (&mut platform, &controls, &screen, &mut sound),
        (&mut menu_art, &mut show_level),
        options,
    )
    .await;
    platform.feel(&Forces::default());
    let drawn = screen.finish();

    let status = simulation.status();
    let mut data =
        describe(simulation.world(), status, &simulation.forces(), &simulation.sound_loops(), &[])?;
    let drawn = match drawn {
        Ok(drawn) => drawn,
        Err(error) => return Err(render_failure(error).with_data(data)),
    };
    let pauses = pauses?;
    if let Value::Object(fields) = &mut data {
        fields.insert("frames_shown".to_string(), json!(drawn));
        fields.insert("pauses".to_string(), json!(pauses));
        fields.insert("sound".to_string(), sound.describe());
    }
    let ticks = simulation.world().ticks_played();
    let summary = format!("{} after {ticks} ticks", status_name(status));
    let envelope = warn_of_hidden_events(Envelope::success(summary, data), simulation.world());
    Ok(sound.warnings().into_iter().fold(envelope, Envelope::with_warning))
}

/// Plays until the end and returns how many times the game was hidden, which pauses it.
async fn run<G: Game>(
    simulation: &mut Simulation<'_, G>,
    (platform, controls, screen, sound): (&mut Platform, &ControlMap, &Screen, &mut LiveSound),
    (menu_art, show_level): (&mut MenuArt, &mut ShowLevel<'_>),
    options: &PlayOptions,
) -> Result<u64, Envelope> {
    let mut pauses = 0_u64;
    let ticks = options.ticks.unwrap_or(u64::MAX).saturating_add(simulation.world().ticks_played());
    let start = Instant::now();
    let mut pace = Pace::new(G::TICKS_PER_SECOND);
    let mut ticks_after_the_end = G::TICKS_PER_SECOND.saturating_mul(SECONDS_AFTER_THE_END);
    while simulation.world().ticks_played() < ticks && ticks_after_the_end > 0 {
        wait_for_tick(platform, screen, || pace.left(start.elapsed())).await;
        if platform.is_hidden() {
            pauses = pauses.saturating_add(1);
            pause(platform, sound).await;
        }
        if platform.is_closing() || screen.has_failed() {
            break;
        }
        let mut input = controls.read(platform.controls());
        point::<G>(&mut input, simulation.world(), platform.take_pointed());
        let input = Input::from(&input);
        let level = simulation.world().level().map(str::to_string);
        if simulation.step(&input) {
            let now = simulation.world().level();
            if now != level.as_deref() {
                *menu_art = show_level(now)?;
            }
            sound.play_events(simulation.world());
        } else {
            ticks_after_the_end = ticks_after_the_end.saturating_sub(1);
        }
        sound.set_loops(&simulation.sound_loops(), simulation.world(), G::TICK_SECONDS);
        platform.feel(&options.limit(simulation.forces()));
        pace.played(start.elapsed());
        let boxes = boxes_of(simulation.world(), menu_art, platform.window_pixels());
        platform.use_choices(boxes);
        if let Some(picture) = picture_of(platform, simulation, &menu_art.fonts) {
            screen.show(picture);
        }
    }
    Ok(pauses)
}

/// The game as it is now. A phone has no place to draw since a moment before it says that the game is
/// hidden.
fn picture_of<G: Game>(
    platform: &Platform,
    simulation: &Simulation<'_, G>,
    fonts: &BTreeMap<String, Font>,
) -> Option<Picture> {
    Some(Picture {
        frame: frame_of::<G>(simulation.world(), fonts),
        marks: platform.touch_marks(),
        window: platform.surface().ok()?,
        size: platform.window_pixels(),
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
    platform.take_pointed();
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

fn platform_failure(error: PlatformError) -> Envelope {
    Envelope::tool_missing(
        format!("the window or the devices are not available: {error}"),
        "Run it on a computer with a screen. Without one, use `run` and `capture`.",
    )
}
