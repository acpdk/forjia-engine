//! Lets a program play, one step at a time and without a window: the bot of ForjIA.
//!
//! The bot listens on this computer and the game connects to it. Then each side writes one JSON
//! object in one line, in turns. Game time only moves with those steps, so nothing depends on how
//! fast the computer or the bot are.

mod heard;
mod recorder;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::Args;
use forja_assets::Font;
use forja_core::{Game, Input, Simulation, Status, World, controls_of};
use forja_render::Renderer;
use forja_schema::{InputFrame, MAX_AXIS};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::envelope::Envelope;
use crate::files::{check_output_path, write_png, write_text};
use crate::levels::LevelFiles;
use crate::report::{
    describe, describe_menu, frame_of, render_failure, status_name, unwritable_state,
    warn_of_hidden_events,
};
use heard::Heard;
use recorder::Recorder;

const MAX_LINE_BYTES: u64 = 1 << 20;
/// Longest step that the bot may ask for, in seconds.
const MAX_STEP: f64 = 60.0;

#[derive(Args)]
pub(crate) struct BotOptions {
    scene: String,
    /// Where the bot listens on this computer, and its password: `127.0.0.1:PORT:TOKEN`
    #[arg(long)]
    address: Address,
    /// Frames in one second of the bot, which asks for whole frames
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..=1000))]
    fps: u32,
    /// The entity that the bot moves
    #[arg(long, default_value = "player")]
    player: String,
    /// File that says which events are heard; the bot learns when there is sound
    #[arg(long)]
    sounds: Option<String>,
    /// Save what the bot did as an input log, for `run`, `capture` and tests; replaced when it exists
    #[arg(long)]
    save_inputs: Option<PathBuf>,
    /// Size of the pictures that the bot asks for
    #[arg(long, default_value_t = 960, value_parser = clap::value_parser!(u32).range(1..=16384))]
    width: u32,
    #[arg(long, default_value_t = 540, value_parser = clap::value_parser!(u32).range(1..=16384))]
    height: u32,
}

#[derive(Clone)]
struct Address {
    socket: SocketAddr,
    token: String,
}

impl FromStr for Address {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (socket, token) = text.rsplit_once(':').ok_or("write it as 127.0.0.1:PORT:TOKEN")?;
        let socket: SocketAddr = socket.parse().map_err(|error| format!("{socket}: {error}"))?;
        // The bot decides what the player does, so no other computer may be the bot.
        if !socket.ip().is_loopback() {
            return Err("the bot must be on this computer, at 127.0.0.1".to_string());
        }
        Ok(Self { socket, token: token.to_string() })
    }
}

/// What the bot asks for: hold these controls and let this much time pass.
#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    quit: bool,
    #[serde(default)]
    tick: u64,
    #[serde(default)]
    frames: u32,
    /// Seconds to play instead of `frames`.
    frame_dt: Option<f64>,
    #[serde(default)]
    hold: BTreeMap<String, f32>,
    #[serde(default)]
    axes: Map<String, Value>,
    capture: Option<PathBuf>,
}

/// Plays with the bot until it says goodbye.
pub(crate) fn bot<G: Game>(game: &G, options: &BotOptions) -> Result<Envelope, Envelope> {
    if let Some(path) = &options.save_inputs {
        check_output_path(path, "json")?;
    }
    let levels = LevelFiles::read(game, &options.scene)?;
    let mut table = Table {
        heard: options.sounds.as_deref().map(Heard::open).transpose()?,
        simulation: Simulation::new(game, levels.levels()),
        levels: &levels,
        options,
        seconds: 0.0,
        ticks: 0,
        recorder: Recorder::default(),
        drawing: None,
        warnings: Vec::new(),
    };
    let mut line = Line::connect(&options.address)?;
    line.send(&hello::<G>(options))?;
    while let Some(step) = line.next_step()? {
        let answer = table.play(&step)?;
        line.send(&answer)?;
    }
    table.finish()
}

fn hello<G: Game>(options: &BotOptions) -> Value {
    let controls = controls_of::<G>();
    // The bot holds or lets go, so each side of an axis is one more control.
    let sides = controls.axes.iter().flat_map(|name| [format!("+{name}"), format!("-{name}")]);
    let names = controls.actions.iter().map(ToString::to_string).chain(sides);
    json!({
        "hello": options.address.token,
        "engine": "forjia",
        "version": env!("CARGO_PKG_VERSION"),
        "fps": options.fps,
        "actions": names.collect::<Vec<_>>(),
        "capture": true,
        "lockstep": true,
    })
}

/// The connection with the bot.
struct Line {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Line {
    fn connect(address: &Address) -> Result<Self, Envelope> {
        let open = || {
            let writer = TcpStream::connect(address.socket)?;
            // Each side waits for the other, so a line must leave at once.
            writer.set_nodelay(true)?;
            Ok(Self { reader: BufReader::new(writer.try_clone()?), writer })
        };
        open().map_err(|error: std::io::Error| {
            let summary = format!("no bot answers at {}: {error}", address.socket);
            Envelope::bad_input(summary, Value::Null)
                .with_next("`forjia play run ROUTE.json` starts the bot and this command.")
        })
    }

    fn send(&mut self, value: &Value) -> Result<(), Envelope> {
        self.writer.write_all(format!("{value}\n").as_bytes()).map_err(|error| lost(&error))
    }

    /// The next step, or nothing when the bot has finished.
    fn next_step(&mut self) -> Result<Option<Step>, Envelope> {
        let mut text = String::new();
        let read = self.reader.by_ref().take(MAX_LINE_BYTES).read_line(&mut text);
        if read.map_err(|error| lost(&error))? == 0 {
            return Err(lost(&"it closed the connection"));
        }
        let step: Step = serde_json::from_str(&text).map_err(|error| {
            Envelope::bad_input(format!("the bot sent a bad line: {error}"), Value::Null)
        })?;
        Ok((!step.quit).then_some(step))
    }
}

fn lost(reason: &dyn std::fmt::Display) -> Envelope {
    Envelope::check_failed(format!("the bot went away: {reason}"), Value::Null)
}

/// What draws a level.
struct Drawing {
    renderer: Renderer,
    fonts: BTreeMap<String, Font>,
    level: Option<String>,
}

/// The game and what the bot has done in it.
struct Table<'a, G: Game> {
    simulation: Simulation<'a, G>,
    levels: &'a LevelFiles,
    options: &'a BotOptions,
    /// Time of the bot. It goes on when the game has ended, so that a bot that waits can give up.
    seconds: f64,
    /// Ticks in that time.
    ticks: u64,
    heard: Option<Heard>,
    recorder: Recorder,
    drawing: Option<Drawing>,
    warnings: Vec<String>,
}

impl<G: Game> Table<'_, G> {
    fn play(&mut self, step: &Step) -> Result<Value, Envelope> {
        let frame = held::<G>(step)?;
        let input = Input::from(&frame);
        let asked = step.frame_dt.unwrap_or(f64::from(step.frames) / f64::from(self.options.fps));
        if !(0.0..=MAX_STEP).contains(&asked) {
            let summary = format!("the bot asked for a step of {asked} seconds");
            return Err(Envelope::bad_input(summary, Value::Null));
        }
        self.seconds += asked;
        // Without this small part, 0.1 + 0.2 seconds would lose a tick.
        let due = (self.seconds * f64::from(G::TICKS_PER_SECOND) + 1e-6) as u64;
        let mut events = Vec::new();
        while self.ticks < due {
            self.ticks = self.ticks.saturating_add(1);
            let tick = self.simulation.world().ticks_played();
            let goes_on = self.simulation.step(&input);
            let world = self.simulation.world();
            if goes_on {
                self.recorder.note(tick, &frame);
                events.extend(world.new_events().map(|event| {
                    json!({"event": event.kind, "entity": event.entity, "at": event.position})
                }));
            }
            if let Some(heard) = &mut self.heard {
                let loops = self.simulation.sound_loops();
                heard.tick(self.ticks, goes_on, world, &loops, G::TICKS_PER_SECOND);
            }
        }
        let captured = step.capture.as_deref().filter(|path| self.capture(path));
        let status = self.simulation.status();
        Ok(json!({
            "tick": step.tick,
            "t": self.seconds,
            "state": state_of(self.simulation.world(), status, &self.options.player)?,
            "targets": targets_of(self.simulation.world(), &self.options.player),
            "events": events,
            "captured": captured,
            "audio": self.heard.as_ref().map_or(json!({"measured": false}), Heard::describe),
        }))
    }

    /// Whether the picture was saved. A computer that cannot draw still lets the bot play.
    fn capture(&mut self, path: &Path) -> bool {
        match self.draw(path) {
            Ok(()) => true,
            Err(failure) => {
                let reason = format!("no picture: {}", failure.summary());
                if !self.warnings.contains(&reason) {
                    self.warnings.push(reason);
                }
                false
            }
        }
    }

    fn draw(&mut self, path: &Path) -> Result<(), Envelope> {
        check_output_path(path, "png")?;
        let level = self.simulation.world().level();
        let Drawing { renderer, fonts, .. } = match &mut self.drawing {
            Some(drawing) if drawing.level.as_deref() == level => drawing,
            other => {
                let art = self.levels.load_art(level)?;
                let mut renderer = match other.take() {
                    Some(drawing) => drawing.renderer,
                    None => Renderer::new().map_err(render_failure)?,
                };
                renderer.load(&art).map_err(render_failure)?;
                let level = level.map(str::to_string);
                other.insert(Drawing { renderer, fonts: art.fonts, level })
            }
        };
        let frame = frame_of::<G>(self.simulation.world(), fonts);
        let (width, height) = (self.options.width, self.options.height);
        let image = renderer.render_with(&frame, &[], width, height).map_err(render_failure)?;
        write_png(path, &image)
    }

    fn finish(self) -> Result<Envelope, Envelope> {
        let (world, status) = (self.simulation.world(), self.simulation.status());
        let (forces, loops) = (self.simulation.forces(), self.simulation.sound_loops());
        let mut data = describe(world, status, &forces, &loops, &[])?;
        let mut warnings = self.warnings;
        if let Some(path) = &self.options.save_inputs {
            let log = self.recorder.finish(world.ticks_played());
            let mistakes = log.validate(&controls_of::<G>());
            // A log that no command would read is no use to anybody.
            match mistakes.first().or(self.levels.check_work(&log).as_ref()) {
                Some(found) => {
                    warnings.push(format!("what the bot did was not saved: {}", found.message));
                }
                None => {
                    write_text(path, &json!(log).to_string())?;
                    if let Value::Object(fields) = &mut data {
                        fields.insert("inputs".to_string(), json!(path.display().to_string()));
                    }
                }
            }
        }
        let summary =
            format!("{} after {} ticks with the bot", status_name(status), world.ticks_played());
        let envelope = warn_of_hidden_events(Envelope::success(summary, data), world);
        Ok(warnings.into_iter().fold(envelope, Envelope::with_warning))
    }
}

/// The controls of a step in the names of the game. `+steer` and `-steer` are the two sides of the
/// axis `steer`.
fn held<G: Game>(step: &Step) -> Result<InputFrame, Envelope> {
    let controls = controls_of::<G>();
    let unknown = |name: &str| {
        let summary = format!("the bot holds `{name}`, which is not a control of this game");
        Envelope::bad_input(summary, json!({"actions": controls.actions, "axes": controls.axes}))
            .with_next("Hold an action by its name, and an axis as `+name` or `-name`.")
    };
    if let Some(name) = step.axes.keys().next() {
        return Err(unknown(name));
    }
    let mut frame = InputFrame::default();
    for (name, strength) in &step.hold {
        if controls.actions.contains(&name.as_str()) {
            frame.actions.insert(name.clone());
            continue;
        }
        let side = name.strip_prefix('+').map(|axis| (axis, 1.0));
        let side = side.or_else(|| name.strip_prefix('-').map(|axis| (axis, -1.0)));
        let side = side.filter(|(axis, _)| controls.axes.contains(axis));
        let (axis, sign) = side.ok_or_else(|| unknown(name))?;
        let value = frame.axes.entry(axis.to_string()).or_default();
        *value = (*value + sign * strength).clamp(-MAX_AXIS, MAX_AXIS);
    }
    frame.axes.retain(|_, value| *value != 0.0);
    Ok(frame)
}

/// What the bot may read, by flat names such as `player.position`. The state of the game goes with
/// its own names, `ui.screen` for the field `screen` inside `ui`, and wins over the others.
fn state_of<S: Serialize>(
    world: &World<S>,
    status: Status,
    player: &str,
) -> Result<Map<String, Value>, Envelope> {
    let mut found = Map::new();
    let mut note = |name: &str, value: Value| found.insert(name.to_string(), value);
    note("game.state", json!(status));
    note("level.complete", json!(status == Status::Won));
    note("level.name", json!(world.level()));
    note("player.dead", json!(status == Status::Lost));
    if let Some(body) = world.bodies.get(player) {
        note("player.position", json!(body.position));
        for (name, value) in &body.values {
            note(&format!("player.{name}"), json!(value));
        }
    }
    if let Some((name, entry)) = world.open_menu_entry() {
        flatten("menu", describe_menu(world, name, entry), &mut found);
    }
    let state = serde_json::to_value(&world.state).map_err(|error| unwritable_state(&error))?;
    flatten("", state, &mut found);
    Ok(found)
}

fn flatten(name: &str, value: Value, found: &mut Map<String, Value>) {
    match value {
        Value::Object(fields) => {
            for (field, value) in fields {
                let name = if name.is_empty() { field } else { format!("{name}.{field}") };
                flatten(&name, value, found);
            }
        }
        Value::Null if name.is_empty() => {}
        value => {
            let name = if name.is_empty() { "state" } else { name };
            found.insert(name.to_string(), value);
        }
    }
}

/// The places that the bot can go to: each entity with a tag, as `tag:id`.
fn targets_of<S: Serialize>(world: &World<S>, player: &str) -> Map<String, Value> {
    let others = world.bodies.iter().filter(|(id, _)| *id != player);
    let named = others.flat_map(|(id, body)| {
        body.tags.iter().map(move |tag| (format!("{tag}:{id}"), json!(body.position)))
    });
    named.collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::net::TcpListener;

    use super::*;
    use crate::commands::tests::Opener;

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_bot_chooses_in_a_menu_and_its_input_log_too() {
        let folder = std::env::temp_dir().join(format!("forja-bot-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("f.ttf"), crate::letters::letters()).unwrap();
        let entry = |name: &str| json!({"name": name, "text": "o"});
        let scene = json!({"format": 1, "seed": 1, "background": [0, 0, 0], "entities": [],
            "camera": {"position": [0, 1, 1], "target": [0, 0, 0],
                "projection": {"kind": "orthographic", "height": 1}},
            "fonts": {"f": "f.ttf"}, "menus": {"start": {"font": "f", "size": 0.1,
                "entries": [entry("go"), entry("leave")]}}});
        std::fs::write(folder.join("scene.json"), scene.to_string()).unwrap();
        let path = |file: &str| folder.join(file).display().to_string();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let options = BotOptions {
            scene: path("scene.json"),
            address: format!("{}:secret", listener.local_addr().unwrap()).parse().unwrap(),
            fps: 60,
            player: "player".to_string(),
            sounds: None,
            save_inputs: Some(folder.join("inputs.json")),
            width: 64,
            height: 64,
        };
        let game = std::thread::spawn(move || bot(&Opener, &options));
        let mut line = BufReader::new(listener.accept().unwrap().0);
        let mut read = |message: Value| {
            line.get_mut().write_all(format!("{message}\n").as_bytes()).unwrap();
            let mut text = String::new();
            line.read_line(&mut text).unwrap();
            // The first line that comes is the greeting.
            if text.contains("hello") {
                text.clear();
                line.read_line(&mut text).unwrap();
            }
            serde_json::from_str::<Value>(&text).unwrap_or_default()
        };
        let start = read(json!({"tick": 1, "frames": 1}));
        assert_eq!(start["state"]["menu.entries"], json!(["go", "leave"]), "{start}");
        let moved = read(json!({"tick": 2, "frames": 1, "hold": {"down": 1}}));
        assert_eq!(moved["state"]["menu.chosen"], "leave");
        let chosen = read(json!({"tick": 3, "frames": 1, "hold": {"yes": 1}}));
        assert_eq!(
            chosen["events"][0],
            json!({"event": "menu_chosen", "entity": "leave", "at": null})
        );
        read(json!({"quit": true}));
        let told = game.join().unwrap().unwrap_or_else(|failure| failure).to_json();
        let told: Value = serde_json::from_str(&told).unwrap();
        assert_eq!(told["data"]["tick"], 6, "{told}");

        let scene = std::fs::read_to_string(folder.join("scene.json")).unwrap();
        let scene = forja_schema::parse_scene(&scene).unwrap();
        let log = std::fs::read_to_string(folder.join("inputs.json")).unwrap();
        let log = forja_schema::parse_input_log(&log, &controls_of::<Opener>()).unwrap();
        let mut replay = forja_core::Replay::new(&Opener, &scene, &log);
        replay.run_until(u64::MAX);
        let hash = format!("{:016x}", replay.world().hash().unwrap());
        assert_eq!(told["data"]["hash"], hash);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
