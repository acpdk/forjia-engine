//! A person plays: the only commands that read the clock and the devices.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::path::Path;
#[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::{thread, time::Instant};

use clap::Args;
use forja_audio::Volumes;
use forja_core::{Game, MAX_TICKS_PER_SECOND, Simulation, Status};
use forja_platform::{ControlMap, Platform, PlatformError, WindowOptions};
use forja_render::{Art, WindowRenderer};
use forja_schema::{Forces, InputFrame, Look};
use serde_json::{Value, json};

#[cfg(not(target_arch = "wasm32"))]
use crate::ahead::Ahead;
use crate::envelope::Envelope;
use crate::files::{check_output_path, read_bindings};
use crate::levels::LevelFiles;
use crate::orders::Orders;
#[cfg(not(target_arch = "wasm32"))]
use crate::pace::Rate;
#[cfg(not(target_arch = "wasm32"))]
use crate::pointed::pointed_at;
use crate::quality::QualityMode;
use crate::recorder::Recorder;
use crate::report::{frame_of, render_failure};
use crate::save::{SavedGame, refuse_to_replace};
use crate::screen::{Picture, Screen};
use crate::sound::LiveSound;
use crate::table::{Alone, Step, Table};
use crate::times::{Clock, Press, Spread};

/// How long the last picture stays after the game ends.
const SECONDS_AFTER_THE_END: u32 = 2;
/// The system may wake the program up to this much late, so the last stretch is slept in steps.
#[cfg(not(target_arch = "wasm32"))]
const WAKE_UP_ERROR: Duration = Duration::from_millis(2);
/// A hidden game looks this often whether it is visible again, if no event wakes it up before.
const HIDDEN_WAIT: Duration = Duration::from_millis(250);
/// The same for a game that another program directs, which asks for orders this often meanwhile.
const ORDERS_WAIT: Duration = Duration::from_millis(10);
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
    /// Play in the game that `serve` serves at this address, such as `203.0.113.7:4433`
    #[cfg(feature = "online")]
    #[arg(long, conflicts_with = "from")]
    #[cfg_attr(
        not(any(target_arch = "wasm32", feature = "for_players")),
        arg(conflicts_with_all = ["save_inputs", "orders"])
    )]
    join: Option<String>,
    /// The fingerprint that `serve` wrote. Without it, this computer has to trust the certificate of the server
    #[cfg(feature = "online")]
    #[arg(long, requires = "join")]
    fingerprint: Option<String>,
    /// Save what the player did as an input log, for `run`, `capture` and tests; replaced when it exists
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    #[arg(long)]
    save_inputs: Option<PathBuf>,
    /// Let the program that started this one pause it, play it tick by tick and close it, with a JSON
    /// object in each line of the standard input
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    #[arg(long)]
    orders: bool,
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

    /// Where to save what the player does.
    fn saved_inputs(&self) -> Option<&Path> {
        #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
        return self.save_inputs.as_deref();
        #[cfg(any(target_arch = "wasm32", feature = "for_players"))]
        None
    }

    fn listen_to_orders(&self) -> Orders {
        #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
        if self.orders {
            return Orders::listen();
        }
        Orders::default()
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
    #[cfg(feature = "online")]
    if let Some(address) = options.join.clone() {
        let server = crate::online::ServerPlace::new(address, options.fingerprint.clone());
        let clock = Clock::start();
        let away = crate::online::Away::enter(game, &levels, server, clock).await?;
        return show(&levels, away, (options, clock)).await;
    }
    let simulation = options.from.simulation(game, &levels)?;
    let clock = Clock::start();
    show(&levels, Alone::new(simulation), (options, clock)).await
}

/// Opens a window for the game of `table`.
async fn show<'a, G: Game>(
    levels: &'a Arc<LevelFiles>,
    mut table: impl Table<'a, G>,
    (options, clock): (&PlayOptions, Clock),
) -> Result<Envelope, Envelope> {
    if let Some(path) = options.saved_inputs() {
        check_output_path(path, "json")?;
        refuse_to_replace([&options.bindings].into_iter().chain(&options.sounds), levels, path)?;
    }
    let mut recorder = options.saved_inputs().map(|_| Recorder::default());
    let art = table.look(|seen| {
        let world = seen.world();
        art_of(levels, None, (world.level(), world.look.as_ref()))
    })?;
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
            hide_mouse: controls.hides_mouse(),
            close_on_escape: !controls.uses_escape(),
        })
        .map_err(platform_failure)?;
    platform.use_touch(controls.touch_pad());
    let renderer = WindowRenderer::open(window.clone(), !options.tear).await;
    let mut renderer = renderer.map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    drop(art);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(picture) =
        table.look(|seen| picture_of(&platform, seen, (options, clock.now(), None)))
    {
        renderer.get_ready(&picture.frame, picture.size).map_err(render_failure)?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    forja_platform::give_back_memory();
    let screen = Screen::start(renderer, Some(window), clock, options.quality_mode);
    #[cfg(target_arch = "wasm32")]
    if let Some(picture) =
        table.look(|seen| picture_of(&platform, seen, (options, clock.now(), None)))
    {
        screen.warm_up(&picture).await;
    }
    platform.show_window().map_err(platform_failure)?;
    #[cfg(not(target_arch = "wasm32"))]
    let ahead = {
        let levels = Arc::clone(levels);
        Ahead::start(move |level| levels.prepare_art(level).ok())
    };
    #[cfg(not(target_arch = "wasm32"))]
    table.look(|seen| ahead.prepare(&levels.scene(seen.world().level()).levels));
    let mut show_level = |level: Option<&str>, look: Option<&Look>| {
        #[cfg(not(target_arch = "wasm32"))]
        let ready = level.and_then(|level| ahead.take(level));
        #[cfg(target_arch = "wasm32")]
        let ready = None;
        let art = art_of(levels, ready, (level, look))?;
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
        &mut table,
        (&mut platform, &controls, &screen, &mut sound),
        &mut show_level,
        &mut recorder,
        (options, clock, levels),
    )
    .await;
    platform.feel(&Forces::default());
    let times = screen.finish();

    let (pauses, rules) = match (ended, &times) {
        (Ok(ended), _) => ended,
        // Why the pictures stopped says more.
        (Err(_), Err(_)) => Default::default(),
        (Err(failure), Ok(_)) => {
            // Such as a level that cannot be drawn. What led to it is worth keeping.
            let mut data = failure.data().clone();
            if let (Some(recorder), Some(path)) = (recorder, options.saved_inputs()) {
                if data.is_null() {
                    data = json!({});
                }
                recorder.save::<G>(path, levels, &mut data)?;
            }
            return Err(failure.with_data(data));
        }
    };
    let (mut envelope, mut data) = table.finish(clock.now()).await?;
    let unsaved = match (recorder, options.saved_inputs()) {
        (Some(recorder), Some(path)) => recorder.save::<G>(path, levels, &mut data)?,
        _ => None,
    };
    let times = match times {
        Ok(times) => times,
        Err(error) => return Err(render_failure(error).with_data(data)),
    };
    if let Value::Object(fields) = &mut data {
        fields.insert("frames_shown".to_string(), json!(times.shown()));
        fields.insert("pictures".to_string(), times.describe());
        fields.insert("rules_ms".to_string(), rules.describe());
        fields.insert("pauses".to_string(), json!(pauses));
        fields.insert("sound".to_string(), sound.describe());
    }
    envelope = envelope.with_data(data);
    if options.fps.is_some_and(|fps| fps > G::TICKS_PER_SECOND) {
        envelope = envelope.with_warning(format!(
            "`--fps` was {0}, because the game has {0} ticks per second and more pictures would show the same",
            G::TICKS_PER_SECOND
        ));
    }
    Ok(unsaved.into_iter().chain(sound.warnings()).fold(envelope, Envelope::with_warning))
}

/// Plays until the end. Returns how many times the game was hidden, which pauses it, and what each
/// tick took.
async fn run<'a, G: Game, T: Table<'a, G>>(
    table: &mut T,
    (platform, controls, screen, sound): (&mut Platform, &ControlMap, &Screen, &mut LiveSound),
    show_level: &mut ShowLevel<'_>,
    recorder: &mut Option<Recorder>,
    (options, clock, levels): (&PlayOptions, Clock, &LevelFiles),
) -> Result<(u64, Spread), Envelope> {
    let (mut pauses, mut rules) = (0_u64, Spread::default());
    let (first, mut level) =
        table.look(|it| (it.world().ticks_played(), it.world().level().map(str::to_string)));
    let ticks = options.ticks.unwrap_or(u64::MAX).saturating_add(first);
    let mut orders = options.listen_to_orders();
    orders.tell(table.look(|it| place_of(it, levels)));
    table.begin(clock.now());
    let mut ticks_after_the_end = G::TICKS_PER_SECOND.saturating_mul(SECONDS_AFTER_THE_END);
    let mut was_hidden = false;
    while table.look(|it| it.world().ticks_played()) < ticks && ticks_after_the_end > 0 {
        let scene = levels.scene(level.as_deref());
        platform.place_picture(scene.share_of_window(platform.window_pixels()));
        wait_for_tick(platform, screen, || table.left(clock.now())).await;
        orders.obey(|| table.look(|it| place_of(it, levels)));
        let is_hidden = platform.is_hidden() && !orders.is_stepping();
        if is_hidden && !was_hidden && !orders.is_paused() {
            pauses = pauses.saturating_add(1);
        }
        let is_held = orders.is_paused() && !orders.is_stepping();
        if is_held || (is_hidden && T::WAITS_FOR_THE_PLAYER) {
            pause((platform, screen, sound), table, &mut orders, (options, clock, levels)).await;
            screen.note_hidden();
            table.begin(clock.now());
        } else if is_hidden != was_hidden {
            sound.set_paused(is_hidden);
            screen.note_hidden();
        }
        was_hidden = is_hidden && !T::WAITS_FOR_THE_PLAYER;
        let has_left = table.look(Simulation::status) == Status::Left;
        let is_closing = platform.is_closing() || orders.is_closing() || has_left;
        if is_closing || screen.has_failed() || table.is_over() {
            break;
        }
        table.prepare(clock.now())?;
        let input_at = clock.now();
        let press = platform.take_press();
        let press = press.map(|ago| Press { at: input_at.saturating_sub(ago), read_at: input_at });
        let mut holds = controls.read(platform.controls());
        if was_hidden {
            holds = InputFrame::default();
        }
        let step = table.step(&holds, input_at);
        rules.note(clock.now().saturating_sub(input_at));
        if let Some(recorder) = recorder.as_mut().filter(|_| step == Step::Played) {
            recorder.note(&holds);
        }
        if step == Step::Ended {
            ticks_after_the_end = ticks_after_the_end.saturating_sub(1);
        }
        let new_level = table.look(|seen| {
            let now = seen.world().level();
            (now != level.as_deref()).then(|| (now.map(str::to_string), seen.world().look.clone()))
        });
        if let Some((now, look)) = new_level {
            show_level(now.as_deref(), look.as_ref())?;
            level = now;
        }
        #[cfg_attr(
            target_arch = "wasm32",
            expect(unused_variables, reason = "a page loads at once")
        )]
        let is_shown = table.look(|seen| {
            // The speakers are stopped while it is played tick by tick.
            if step == Step::Played && !orders.is_stepping() {
                sound.play_events(seen.world());
            }
            sound.set_music(&seen.music());
            sound.set_loops(&seen.sound_loops(), seen.world(), G::TICK_SECONDS);
            if T::WAITS_FOR_THE_PLAYER {
                platform.feel(&options.limit(seen.forces()));
            }
            let picture = picture_of(platform, seen, (options, input_at, press));
            let picture = picture.filter(|_| !was_hidden);
            let is_shown = picture.is_some();
            picture.into_iter().for_each(|it| screen.show(it));
            is_shown
        });
        #[cfg(not(target_arch = "wasm32"))]
        if T::WAITS_FOR_THE_PLAYER && is_shown && screen.is_loading() {
            // A game that goes on without being seen starts its level late and with a jump.
            while screen.is_loading() && !screen.has_failed() {
                if platform.is_closing() || platform.is_hidden() {
                    break;
                }
                platform.wait(ORDERS_WAIT).await;
            }
            screen.note_hidden();
            table.begin(clock.now());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let begun = screen
            .last_begun()
            .filter(|_| options.rate::<G>(platform).fits_ticks(G::TICKS_PER_SECOND));
        #[cfg(target_arch = "wasm32")]
        let begun = None;
        table.shown(clock.now(), begun);
        orders.played(|| table.look(|it| place_of(it, levels)));
    }
    Ok((pauses, rules))
}

/// What `level` draws with, which `ready` has if it was loaded before.
fn art_of(
    levels: &LevelFiles,
    ready: Option<Art>,
    (level, look): (Option<&str>, Option<&Look>),
) -> Result<Art, Envelope> {
    let art = match ready {
        Some(mut art) => {
            art.looks.extend(look.cloned());
            art
        }
        None => levels.load_art_to_play(level, look)?,
    };
    // A browser never enlarges.
    Ok(Art { enlarges: cfg!(not(target_arch = "wasm32")), ..art })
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

/// Where the game is, for who directs it.
fn place_of<G: Game>(simulation: &Simulation<'_, G>, levels: &LevelFiles) -> Value {
    let world = simulation.world();
    json!({
        "tick": world.ticks_played(),
        "status": simulation.status(),
        "level": world.level(),
        "scene": levels.path_of(world.level()),
    })
}

/// Waits until the player can see the game again and who directs it lets it go on, or asks for a tick.
/// What the player did meanwhile does not count.
async fn pause<'a, G: Game, T: Table<'a, G>>(
    (platform, screen, sound): (&mut Platform, &Screen, &LiveSound),
    table: &mut T,
    orders: &mut Orders,
    (options, clock, levels): (&PlayOptions, Clock, &LevelFiles),
) {
    platform.feel(&Forces::default());
    sound.set_paused(true);
    let wait = if orders.are_given() { ORDERS_WAIT } else { HIDDEN_WAIT };
    let mut size = platform.window_pixels();
    while (platform.is_hidden() || orders.is_paused())
        && !orders.is_stepping()
        && !(platform.is_closing() || orders.is_closing() || screen.has_failed())
    {
        tell_what_is_pointed_at(platform, table, orders, levels);
        platform.wait(wait).await;
        orders.obey(|| table.look(|it| place_of(it, levels)));
        // Nothing else draws the window again with its new size.
        if size != platform.window_pixels() && !platform.is_hidden() {
            size = platform.window_pixels();
            let now = (options, clock.now(), None);
            if let Some(picture) = table.look(|seen| picture_of(platform, seen, now)) {
                screen.show(picture);
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    platform.let_point(false);
    platform.controls().begin_tick();
    platform.take_press();
    sound.set_paused(orders.is_paused());
}

/// While who directs the game has it paused, a click of the player says what they point at.
#[cfg(not(target_arch = "wasm32"))]
fn tell_what_is_pointed_at<'a, G: Game>(
    platform: &mut Platform,
    table: &mut impl Table<'a, G>,
    orders: &Orders,
    levels: &LevelFiles,
) {
    platform.let_point(orders.is_paused());
    let Some(at) = platform.take_point() else { return };
    let window = platform.window_pixels();
    orders.tell(table.look(|seen| {
        let mut place = place_of(seen, levels);
        if let Value::Object(fields) = &mut place {
            let level = seen.world().level();
            let found = pointed_at(seen.world(), levels.scene(level), window, at);
            fields.insert("pointed".to_string(), json!(found));
        }
        place
    }));
}

/// Nobody directs a game in a page.
#[cfg(target_arch = "wasm32")]
fn tell_what_is_pointed_at<'a, G: Game>(
    _: &mut Platform,
    _: &mut impl Table<'a, G>,
    _: &Orders,
    _: &LevelFiles,
) {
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
