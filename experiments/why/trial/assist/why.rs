//! `why INPUTS QUESTION`: repeats a play and says which line changed something and what it depended on.
//! QUESTION: `status`, `event KIND [ENTITY]`, or a value: `state.poison`, `player.health`,
//! `guard_1.position.x`, with `--before TICK` for its last change before that tick.
use forja_core::controls_of;
use forja_core::why::{Asker, Key, Question};
use forja_schema::{parse_input_log, parse_scene};
use keep::Keep;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let read = |path: &str| std::fs::read_to_string(path).unwrap();
    let scene = parse_scene(&read("scenes/keep.json")).unwrap();
    let inputs = parse_input_log(&read(&args[0]), &controls_of::<Keep>()).unwrap();
    let question = match args[1].as_str() {
        "status" => Question::Status(None),
        "event" => Question::Event { kind: args[2].clone(), entity: args.get(3).cloned() },
        value => {
            let (of, name) = value.split_once('.').expect("ENTITY.NAME or state.NAME");
            let is_field = ["position", "size", "tags", "velocity"].iter().any(|it| name.starts_with(it));
            let key = match of {
                "state" => Key::State(name.into()),
                _ if is_field => Key::Field(of.into(), name.into()),
                _ => Key::Field(of.into(), format!("values.{}", name.trim_start_matches("values."))),
            };
            match args.iter().position(|it| it == "--before") {
                Some(at) => Question::ValueBefore(key, args[at + 1].parse().unwrap()),
                None => Question::Value(key),
            }
        }
    };
    std::panic::set_hook(Box::new(|_| {}));
    for link in Asker::new(&Keep, &scene, &inputs).ask(&question).links {
        println!("{link}");
    }
}
