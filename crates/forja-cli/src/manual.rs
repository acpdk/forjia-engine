//! `README.md` is the manual that an agent reads, so it names all that it can write.

use std::collections::BTreeSet;

use clap::CommandFactory;
use forja_schema::{Bindings, InputLog, Promises, Region, Scene, Sounds};
use schemars::{Schema, schema_for};
use serde_json::Value;

use crate::commands::Cli;

const MANUAL: &str = include_str!("../../../README.md");

#[test]
fn the_manual_names_every_command_and_its_options() {
    let missing = missing_options(MANUAL);
    assert!(missing.is_empty(), "README.md does not say, next to each command: {missing:?}");
}

#[test]
fn the_manual_names_every_field_of_the_formats() {
    let missing = missing_fields(MANUAL);
    assert!(missing.is_empty(), "README.md does not name these fields as code: {missing:?}");
}

#[test]
fn what_leaves_the_manual_is_missed() {
    let without_bounces = MANUAL.replace("[--bounces N]", "");
    assert_eq!(missing_options(&without_bounces), ["judge --bounces"]);
    // A word of the text is not the name of a field.
    let without_gusts = MANUAL.replace("`gusts`", "gusts");
    assert_eq!(missing_fields(&without_gusts), ["scene: gusts"]);
}

/// The commands and options that are not together in any row or paragraph of `manual`.
fn missing_options(manual: &str) -> Vec<String> {
    let parts: Vec<BTreeSet<&str>> =
        manual.split("\n\n").flat_map(|part| part.split("\n|")).map(words).collect();
    let mut missing = Vec::new();
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        let about: Vec<_> = parts.iter().filter(|part| part.contains(name)).collect();
        if about.is_empty() {
            missing.push(name.to_string());
        }
        for option in command.get_arguments().filter(|option| !option.is_hide_set()) {
            let Some(long) = option.get_long() else { continue };
            let flag = format!("--{long}");
            if !about.iter().any(|part| part.contains(flag.as_str())) {
                missing.push(format!("{name} {flag}"));
            }
        }
    }
    missing
}

/// The fields of the formats that `manual` does not name in its code.
fn missing_fields(manual: &str) -> Vec<String> {
    let known = words(manual);
    let formats: [(&str, Schema); 6] = [
        ("scene", schema_for!(Scene)),
        ("region", schema_for!(Region)),
        ("input", schema_for!(InputLog)),
        ("bindings", schema_for!(Bindings)),
        ("sounds", schema_for!(Sounds)),
        ("promises", schema_for!(Promises)),
    ];
    let mut missing = Vec::new();
    for (format, schema) in formats {
        let mut fields = BTreeSet::new();
        collect_fields(schema.as_value(), &mut fields);
        assert!(!fields.is_empty(), "the schema of {format} has no field");
        let unnamed = fields.into_iter().filter(|field| !known.contains(field));
        missing.extend(unnamed.map(|field| format!("{format}: {field}")));
    }
    missing
}

fn collect_fields<'a>(schema: &'a Value, fields: &mut BTreeSet<&'a str>) {
    match schema {
        Value::Object(parts) => {
            if let Some(Value::Object(properties)) = parts.get("properties") {
                fields.extend(properties.keys().map(String::as_str));
            }
            parts.values().for_each(|part| collect_fields(part, fields));
        }
        Value::Array(parts) => parts.iter().for_each(|part| collect_fields(part, fields)),
        _ => {}
    }
}

/// The words of the code of `text`, which is what goes between backquotes, in a line or in a block.
fn words(text: &str) -> BTreeSet<&str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .flat_map(|code| code.split(|it: char| !it.is_alphanumeric() && it != '_' && it != '-'))
        .collect()
}
