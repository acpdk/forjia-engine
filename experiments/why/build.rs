//! Writes one copy of the rules of a game for each fault, and says where the fault is.
use std::{env, fs, path::Path};

fn main() {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let out = env::var("OUT_DIR").unwrap();
    println!("cargo::rerun-if-changed=faults.json");
    println!("cargo::rerun-if-changed=../../games");
    let faults: serde_json::Value =
        serde_json::from_str(&fs::read_to_string("faults.json").unwrap()).unwrap();
    let source = |game: &str| fs::read_to_string(root.join(format!("games/{game}/src/lib.rs"))).unwrap();
    let mut mods = String::new();
    let mut table = String::from("macro_rules! each_fault { ($run:ident) => {\n");
    let mut add = |id: &str, game: &str, text: String, line: usize| {
        let file = format!("{out}/{id}.rs");
        fs::write(&file, text).unwrap();
        mods += &format!("#[allow(dead_code, unused)]\n#[path = {file:?}]\npub mod {id};\n");
        let rules = if game == "minimal" { "Collector" } else { "Climber" };
        table += &format!("$run!(&{id}::{rules}, {id:?}, {line});\n");
    };
    for game in ["minimal", "lift"] {
        add(&format!("{game}_good"), game, source(game), 0);
    }
    for fault in ["tuned", "held_out"].iter().flat_map(|it| faults[it].as_array().unwrap()) {
        let (id, game) = (fault["id"].as_str().unwrap(), fault["game"].as_str().unwrap());
        let mut text = source(game);
        let mut line = 0;
        if let Some(find) = fault["find"].as_str() {
            assert_eq!(text.matches(find).count(), 1, "{id}");
            line = text[..text.find(find).unwrap()].lines().count();
            text = text.replace(find, fault["put"].as_str().unwrap());
        }
        add(id, game, text, line);
    }
    fs::write(format!("{out}/faults.rs"), format!("{mods}{table}}} }}\n")).unwrap();
}
