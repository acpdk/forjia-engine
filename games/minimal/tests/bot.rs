//! A bot that plays through the `bot` command, as the one of ForjIA does.
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

const SCENE: &str = "scenes/arena.json";

struct Bot {
    game: Child,
    reader: BufReader<TcpStream>,
    hello: Value,
}

impl Bot {
    fn start(options: &[&str]) -> Self {
        Self::start_in(SCENE, options)
    }

    fn start_in(scene: &str, options: &[&str]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("{}:secret", listener.local_addr().unwrap());
        let game = Command::new(env!("CARGO_BIN_EXE_minimal"))
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["bot", scene, "--address", &address])
            .args(options)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut bot =
            Self { game, reader: BufReader::new(listener.accept().unwrap().0), hello: Value::Null };
        bot.hello = bot.read();
        bot
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn send(&mut self, message: &Value) {
        self.reader.get_mut().write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    fn step(&mut self, message: &Value) -> Value {
        self.send(message);
        self.read()
    }

    fn finish(self) -> (i32, Value) {
        let output = self.game.wait_with_output().unwrap();
        (output.status.code().unwrap(), serde_json::from_slice(&output.stdout).unwrap())
    }
}

#[test]
fn a_bot_plays_step_by_step_and_its_input_log_plays_the_same() {
    let inputs = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bot-inputs.json");
    let inputs = inputs.to_str().unwrap();
    let mut bot = Bot::start(&["--sounds", "sounds.json", "--save-inputs", inputs]);
    assert_eq!(bot.hello["hello"], "secret");
    assert_eq!(
        bot.hello["actions"],
        json!(["left", "right", "up", "down", "+x", "-x", "+y", "-y"])
    );

    let start = bot.step(&json!({"tick": 1, "frames": 1}));
    assert_eq!(start["state"]["game.state"], "playing");
    assert_eq!(start["state"]["coins"], 0);
    let place = |answer: &Value| answer["state"]["player.position"][0].as_f64().unwrap();
    let coin = start["targets"]["coin:coin_1"].clone();
    assert!(coin.is_array(), "{start}");

    // Six frames of 60 in a second are 0.1 seconds, and the player walks 4 metres in one.
    let right = bot.step(&json!({"tick": 2, "frames": 6, "hold": {"right": 1.0}}));
    assert_eq!(right["tick"], 2);
    assert!((right["t"].as_f64().unwrap() - 7.0 / 60.0).abs() < 1e-9);
    assert!((place(&right) - place(&start) - 0.4).abs() < 1e-3, "{right}");
    let half = bot.step(&json!({"tick": 3, "frames": 6, "hold": {"-x": 0.5}}));
    assert!((place(&right) - place(&half) - 0.2).abs() < 1e-3, "{half}");

    // To the first coin, one axis after the other.
    let (mut events, mut last) = (Vec::new(), half);
    for (axis, plus, minus) in [(0, "+x", "-x"), (2, "+y", "-y")] {
        for _ in 0..60 {
            let here = last["state"]["player.position"][axis].as_f64().unwrap();
            let side = coin[axis].as_f64().unwrap() - here;
            let hold = if side > 0.0 { plus } else { minus };
            if side.abs() < 0.05 || last["state"]["coins"] == 1 {
                break;
            }
            last = bot.step(&json!({"tick": 9, "frames": 1, "hold": {hold: 1.0}}));
            events.extend(last["events"].as_array().unwrap().clone());
        }
    }
    assert_eq!(last["state"]["coins"], 1, "{last}");
    assert_eq!(events[0]["event"], "coin_collected");
    assert!(last["targets"].get("coin:coin_1").is_none());
    let heard = bot.step(&json!({"tick": 10, "frames": 30}))["audio"].clone();
    assert!(heard["audible_s"].as_f64().unwrap() > 0.0, "{heard}");
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let picture = folder.join("bot-picture.png");
    let shown = bot.step(&json!({"tick": 11, "frames": 0, "capture": picture}));
    assert_eq!(shown["captured"], json!(picture));

    bot.send(&json!({"quit": true}));
    let (code, played) = bot.finish();
    assert_eq!((code, &played["data"]["inputs"]), (0, &json!(inputs)), "{played}");
    assert_eq!(played["warnings"], json!([]), "{played}");
    let again = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", SCENE, "--inputs", inputs])
        .output()
        .unwrap();
    let again: Value = serde_json::from_slice(&again.stdout).unwrap();
    assert_eq!(again["data"]["hash"], played["data"]["hash"]);

    let tick = played["data"]["tick"].to_string();
    // The picture that the bot asked for is the one that `capture` makes of that tick.
    let same = folder.join("bot-picture-again.png");
    let saved = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["capture", SCENE, "--inputs", inputs, "--tick", &tick])
        .args(["--out", same.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(saved.status.success(), "{}", String::from_utf8_lossy(&saved.stdout));
    assert_eq!(std::fs::read(&picture).unwrap(), std::fs::read(&same).unwrap());
    for file in [picture, same, inputs.into()] {
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn a_bot_goes_on_in_the_next_level_and_sees_it() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bot-levels");
    std::fs::create_dir_all(folder.join("models")).unwrap();
    let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes");
    for file in ["arena.json", "models/coin.glb"] {
        std::fs::copy(format!("{scenes}/{file}"), folder.join(file)).unwrap();
    }
    // Its only coin is where the player starts, and nothing of it is drawn as a model.
    let mut first: Value =
        serde_json::from_slice(&std::fs::read(folder.join("arena.json")).unwrap()).unwrap();
    first["levels"] = json!(["arena"]);
    first["models"] = json!({});
    let entities = first["entities"].as_array_mut().unwrap();
    entities.retain(|it| it["id"] == "coin_1" || !it["id"].as_str().unwrap().starts_with("coin"));
    let place = entities.iter().find(|it| it["id"] == "player").unwrap()["position"].clone();
    let coin = entities.iter_mut().find(|it| it["id"] == "coin_1").unwrap();
    (coin["position"], coin["model"]) = (place, Value::Null);
    let path = folder.join("first.json");
    std::fs::write(&path, first.to_string()).unwrap();

    let mut bot = Bot::start_in(path.to_str().unwrap(), &["--width", "64", "--height", "64"]);
    let mut look = |frames: u32, name: &str| {
        let picture = folder.join(name);
        let answer = bot.step(&json!({"tick": 1, "frames": frames, "capture": picture}));
        assert_eq!(answer["captured"], json!(picture));
        (answer["state"]["level.name"].clone(), std::fs::read(picture).unwrap())
    };
    let (level, before) = look(0, "before.png");
    assert_eq!(level, Value::Null);
    let (level, after) = look(2, "after.png");
    assert_eq!(level, "arena");
    assert!(before != after);
    bot.send(&json!({"quit": true}));
    let (code, played) = bot.finish();
    assert_eq!((code, &played["warnings"]), (0, &json!([])), "{played}");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_bot_cannot_hold_what_the_game_does_not_have_nor_be_in_another_computer() {
    let mut bot = Bot::start(&[]);
    bot.send(&json!({"tick": 1, "frames": 1, "hold": {"fly": 1.0}}));
    let (code, answer) = bot.finish();
    assert_eq!(code, 2);
    assert!(answer["summary"].as_str().unwrap().contains("`fly`"), "{answer}");

    let mut bot = Bot::start(&[]);
    bot.send(&json!({"tick": 1, "frame_dt": 1e9}));
    assert_eq!(bot.finish().0, 2);

    for address in ["192.0.2.1:9:token", "127.0.0.1:9", "nowhere"] {
        let output = Command::new(env!("CARGO_BIN_EXE_minimal"))
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["bot", SCENE, "--address", address])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{address}");
    }
}

#[test]
fn a_bot_that_goes_away_ends_the_game() {
    let bot = Bot::start(&[]);
    let Bot { game, reader, .. } = bot;
    drop(reader);
    assert_eq!(game.wait_with_output().unwrap().status.code(), Some(1));
}
