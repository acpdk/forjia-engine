//! Starts the programs of a game and reads what they say.
#![allow(dead_code, reason = "each test uses a part")]

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};

use serde_json::Value;

pub const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scene.json");
pub const INPUTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/inputs.json");

/// Stops with the test, also when it fails.
pub struct Program(pub Child);

impl Drop for Program {
    fn drop(&mut self) {
        // It has usually ended by itself.
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(arguments: &[&str]) -> Program {
    start_with(arguments, &[])
}

pub fn start_with(arguments: &[&str], variables: &[(&str, &str)]) -> Program {
    let mut command = Command::new(env!("CARGO_BIN_EXE_together"));
    command.args(arguments).envs(variables.iter().copied()).stdout(Stdio::piped());
    Program(command.spawn().unwrap())
}

pub fn serve(arguments: &[&str]) -> (Program, impl Read, Value) {
    let mut server = start(&[&["serve", SCENE, "--address", "127.0.0.1:0"], arguments].concat());
    let mut output = BufReader::new(server.0.stdout.take().unwrap());
    let mut open = String::new();
    output.read_line(&mut open).unwrap();
    let open = serde_json::from_str(&open).unwrap();
    (server, output, open)
}

pub fn join(server: &Value, scene: &str, player: &str) -> Program {
    let [address, fingerprint] = ["address", "fingerprint"].map(|it| server[it].as_str().unwrap());
    let common = ["join", address, scene, "--fingerprint", fingerprint];
    start(&[&common[..], &["--inputs", INPUTS, "--player", player]].concat())
}

pub fn answer(mut from: impl Read) -> Value {
    let mut text = String::new();
    from.read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}
