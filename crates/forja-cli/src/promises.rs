//! Checks what a game promises in every tick, because a game may end well after it broke its rules.

use std::collections::BTreeMap;

use forja_core::{LEVEL_ENTERED, World};
use forja_schema::{Changes, Promise, Promises, Value as Allowed};
use serde::Serialize;
use serde_json::{Value, json};

/// The promises of a file, while a game is played.
pub(crate) struct Watch<'a> {
    kept: Vec<Kept<'a>>,
}

struct Kept<'a> {
    name: &'a str,
    promise: &'a Promise,
    /// The value after the last tick, by entity; the one of the state has no name.
    before: BTreeMap<String, Value>,
    checked: u64,
    broken: u64,
    first: Option<Broken>,
}

/// The first time that a promise was broken.
#[derive(Serialize)]
struct Broken {
    tick: u64,
    entity: Option<String>,
    before: Option<Value>,
    value: Value,
    why: String,
}

impl<'a> Watch<'a> {
    pub(crate) fn new(promises: &'a Promises) -> Self {
        let kept = promises.promises.iter().map(|(name, promise)| Kept {
            name,
            promise,
            before: BTreeMap::new(),
            checked: 0,
            broken: 0,
            first: None,
        });
        Self { kept: kept.collect() }
    }

    /// Looks at the world before the first tick or after one.
    pub(crate) fn look<S: Serialize>(&mut self, world: &World<S>) -> serde_json::Result<()> {
        let has_new_level = world.new_events().any(|event| event.kind == LEVEL_ENTERED);
        let state = written(&world.state)?;
        // Several promises may look at the same entity.
        let mut bodies = BTreeMap::new();
        for kept in &mut self.kept {
            let Promise { entity, tag, value, .. } = kept.promise;
            let ids = match (entity, tag) {
                (Some(id), _) => vec![id.clone()],
                (None, Some(tag)) => world.ids_with_tag(tag),
                (None, None) => Vec::new(),
            };
            let mut found = BTreeMap::new();
            if entity.is_none() && tag.is_none() {
                found.extend(value_at(&state, value).map(|it| (String::new(), it.clone())));
            }
            for id in ids {
                let Some(body) = world.bodies.get(&id) else { continue };
                if !bodies.contains_key(&id) {
                    bodies.insert(id.clone(), written(body)?);
                }
                let value = bodies.get(&id).and_then(|body| value_at(body, value));
                found.extend(value.cloned().map(|it| (id, it)));
            }
            // An entity of another level is another one, also with the same name.
            if has_new_level && (entity.is_some() || tag.is_some()) {
                kept.before.clear();
            }
            kept.look(world, found);
        }
        Ok(())
    }

    /// Each promise: how many values were checked, how many broke it, and the first of those.
    pub(crate) fn describe(&self) -> Value {
        let each = self.kept.iter().map(|it| {
            let told = json!({"checked": it.checked, "broken": it.broken, "first": it.first});
            (it.name.to_string(), told)
        });
        Value::Object(each.collect())
    }

    /// The tick in which the first promise was broken, and what happened.
    pub(crate) fn first_broken(&self) -> Option<(u64, String)> {
        let broken = self.kept.iter().filter_map(|it| Some((it.name, it.first.as_ref()?)));
        let (name, first) = broken.min_by_key(|(_, first)| first.tick)?;
        let of = first.entity.as_ref().map(|id| format!(" of `{id}`")).unwrap_or_default();
        Some((first.tick, format!("`{name}` was broken in tick {}{of}: {}", first.tick, first.why)))
    }

    /// The promises that found no value, which say nothing about the game.
    pub(crate) fn never_checked(&self) -> impl Iterator<Item = String> {
        self.kept.iter().filter(|it| it.checked == 0).map(|it| {
            format!(
                "the promise `{}` never found `{}`, so nothing was checked: compare it with what \
                 `run` shows in `state`, or in `entities` with --entity",
                it.name, it.promise.value
            )
        })
    }
}

impl Kept<'_> {
    fn look<S: Serialize>(&mut self, world: &World<S>, found: BTreeMap<String, Value>) {
        for (id, value) in &found {
            let before = self.before.get(id);
            self.checked = self.checked.saturating_add(1);
            let why = broken_limit(self.promise, value).or_else(|| {
                let before = before.filter(|before| *before != value)?;
                broken_change(self.promise, before, value, |kind| {
                    world.new_events().any(|event| event.kind == kind)
                })
            });
            let Some(why) = why else { continue };
            self.broken = self.broken.saturating_add(1);
            self.first.get_or_insert_with(|| Broken {
                tick: world.ticks_played(),
                entity: (!id.is_empty()).then(|| id.clone()),
                before: before.cloned(),
                value: value.clone(),
                why,
            });
        }
        self.before = found;
    }
}

/// Which condition the value breaks by itself.
fn broken_limit(promise: &Promise, value: &Value) -> Option<String> {
    let number = value.as_f64();
    let needs_number = promise.at_least.is_some()
        || promise.at_most.is_some()
        || promise.most_change.is_some()
        || matches!(promise.changes, Some(Changes::OnlyUp | Changes::OnlyDown));
    if needs_number && number.is_none() {
        return Some(format!("{value} is not a number"));
    }
    if let Some(least) = promise.at_least.filter(|least| number < Some(*least)) {
        return Some(format!("{value} is less than {least}"));
    }
    if let Some(most) = promise.at_most.filter(|most| number > Some(*most)) {
        return Some(format!("{value} is more than {most}"));
    }
    let is_allowed = |allowed: &Allowed| match allowed {
        Allowed::Flag(flag) => value.as_bool() == Some(*flag),
        Allowed::Number(allowed) => number == Some(*allowed),
        Allowed::Text(text) => value.as_str() == Some(text),
    };
    let allowed = promise.one_of.as_ref()?;
    (!allowed.iter().any(is_allowed)).then(|| format!("{value} is not one of {}", json!(allowed)))
}

/// Which condition is broken by a value that is not the one `before`.
fn broken_change(
    promise: &Promise,
    before: &Value,
    value: &Value,
    has_event: impl Fn(&str) -> bool,
) -> Option<String> {
    let went = format!("it went from {before} to {value}");
    // What is not a number has already been told, in this tick or in the one before.
    let change = value.as_f64().zip(before.as_f64()).map_or(0.0, |(now, before)| now - before);
    match promise.changes {
        Some(Changes::Never) => return Some(format!("{went}, and it never changes")),
        Some(Changes::OnlyUp) if change < 0.0 => {
            return Some(format!("{went}, and it only goes up"));
        }
        Some(Changes::OnlyDown) if change > 0.0 => {
            return Some(format!("{went}, and it only goes down"));
        }
        _ => {}
    }
    if let Some(most) = promise.most_change.filter(|most| change.abs() > *most) {
        return Some(format!("{went}, which is more than {most} in one tick"));
    }
    let kind = promise.changes_with.as_ref().filter(|kind| !has_event(kind))?;
    Some(format!("{went} without the event `{kind}`"))
}

/// As a file would have it: a number of 32 bits is the one that was written, 0.1 and not
/// 0.10000000149, and one that is not a number is null.
fn written(value: &impl Serialize) -> serde_json::Result<Value> {
    serde_json::from_str(&serde_json::to_string(value)?)
}

/// The value at the end of names with dots between them.
fn value_at<'v>(value: &'v Value, place: &str) -> Option<&'v Value> {
    place.split('.').try_fold(value, |value, name| match value {
        Value::Array(items) => items.get(name.parse::<usize>().ok()?),
        _ => value.get(name),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use forja_core::{Body, Game, Input, Levels, Replay, Status, Vec3};
    use forja_schema::{Diagnostic, InputLog, Scene, parse_input_log, parse_promises, parse_scene};

    use super::*;

    const LEVEL_CHANGE: u64 = 5;

    /// Takes a coin in tick 2 and enters another level in tick 5. Every mistake is undone before the end.
    #[derive(Clone, Copy, PartialEq)]
    enum Rules {
        Right,
        CoinWithoutEvent,
        HealthBelowZero,
        CoinLost,
        HeroJumps,
        UnknownMood,
        ShotStops,
        NotANumber,
    }

    #[derive(Clone, serde::Deserialize, Serialize)]
    struct State {
        coins: u32,
        health: f32,
        mood: String,
    }

    impl Game for Rules {
        type State = State;
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) -> State {
            State { coins: 0, health: 0.1, mood: "calm".into() }
        }
        fn step(&self, world: &mut World<State>, _: &Input<Self>) {
            let tick = world.tick();
            let is_now = |rules: Self| *self == rules && tick == 3;
            world.state.health = if is_now(Self::HealthBelowZero) { -1.0 } else { 0.1 };
            if is_now(Self::NotANumber) {
                world.state.health = f32::NAN;
            }
            world.state.mood = if is_now(Self::UnknownMood) { "?" } else { "calm" }.into();
            world.state.coins = u32::from(tick >= 2 && !is_now(Self::CoinLost));
            if tick == 2 && *self != Self::CoinWithoutEvent || tick == 4 {
                world.emit("coin_collected", "hero");
            }
            if tick == 1 {
                let tags = ["shot".to_string()].into();
                world.bodies.insert("shot_1".into(), Body { tags, ..Body::default() });
            }
            let moves = |far: bool| if far { 3.0 } else { 0.1 };
            if let Some(hero) = world.bodies.get_mut("hero") {
                hero.position.x += moves(is_now(Self::HeroJumps));
            }
            if let Some(shot) = world.bodies.get_mut("shot_1") {
                shot.position.y -= if is_now(Self::ShotStops) { -0.1 } else { 0.1 };
            }
            if tick == LEVEL_CHANGE {
                world.enter("next");
            }
        }
        fn status(&self, _: &World<State>) -> Status {
            Status::Playing
        }
    }

    const PROMISES: &str = r#"{"format": 1, "promises": {
        "coins": {"value": "coins", "changes": "only_up", "changes_with": "coin_collected"},
        "health": {"value": "health", "at_least": 0, "at_most": 0.1},
        "hero": {"entity": "hero", "value": "position.0", "most_change": 0.11},
        "mood": {"value": "mood", "one_of": ["calm", "angry"]},
        "shots": {"tag": "shot", "value": "position.1", "changes": "only_down"}}}"#;

    /// Plays 8 ticks, in a second level from tick 6, where the hero is far from where it was.
    fn watch<'a>(rules: Rules, promises: &'a Promises) -> Watch<'a> {
        let scene = |x: u32| {
            let text = json!({"format": 1, "seed": 1, "background": [0, 0, 0], "levels": ["next"],
                "camera": {"position": [0, 1, 1], "target": [0, 0, 0],
                    "projection": {"kind": "orthographic", "height": 1}},
                "entities": [{"id": "hero", "position": [x, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1]}]});
            parse_scene(&text.to_string()).unwrap()
        };
        let (first, others) = (scene(0), BTreeMap::from([("next".to_string(), scene(100))]));
        let log = r#"{"format": 1, "ticks": 8, "spans": []}"#;
        let log: InputLog = parse_input_log(log, &forja_core::controls_of::<Rules>()).unwrap();
        let forms = forja_core::Forms::default();
        let mut replay =
            Replay::new(&rules, Levels { first: &first, others: &others, forms: &forms }, &log);
        let mut watch = Watch::new(promises);
        watch.look(replay.world()).unwrap();
        while replay.step() {
            watch.look(replay.world()).unwrap();
        }
        assert_eq!(replay.world().level(), Some("next"));
        assert_eq!(replay.world().bodies["hero"].position.with_x(0.0), Vec3::ZERO);
        watch
    }

    #[test]
    fn right_rules_keep_every_promise_also_in_the_next_level() {
        let promises = parse_promises(PROMISES).unwrap();
        let watch = watch(Rules::Right, &promises);
        assert_eq!(watch.first_broken(), None);
        assert_eq!(watch.never_checked().count(), 0);
        let told = watch.describe();
        assert_eq!(told["coins"], json!({"checked": 9, "broken": 0, "first": null}));
        // The shot lives from tick 1 until the level changes.
        assert!(told["shots"]["checked"].as_u64() < Some(9), "{told}");
    }

    #[test]
    fn finds_the_tick_of_each_mistake_that_the_end_does_not_show() {
        let promises = parse_promises(PROMISES).unwrap();
        let cases = [
            (Rules::CoinWithoutEvent, "coins", 3, "went from 0 to 1 without the event"),
            (Rules::CoinLost, "coins", 4, "went from 1 to 0, and it only goes up"),
            (Rules::HealthBelowZero, "health", 4, "-1.0 is less than 0"),
            (Rules::NotANumber, "health", 4, "null is not a number"),
            (Rules::HeroJumps, "hero", 4, "more than 0.11 in one tick"),
            (Rules::UnknownMood, "mood", 4, r#""?" is not one of ["calm","angry"]"#),
            (Rules::ShotStops, "shots", 4, "and it only goes down"),
        ];
        for (rules, name, tick, why) in cases {
            let watch = watch(rules, &promises);
            let (found, text) = watch.first_broken().unwrap();
            assert_eq!(found, tick, "{text}");
            assert!(text.contains(name) && text.contains(why), "{text}");
            let told = watch.describe();
            let broken = told.as_object().unwrap().iter().filter(|(_, it)| it["broken"] != 0);
            assert_eq!(broken.map(|(name, _)| name).collect::<Vec<_>>(), [name]);
        }
    }

    #[test]
    fn says_which_promises_checked_nothing() {
        let text = r#"{"format": 1, "promises": {
            "typo": {"value": "coin", "at_least": 0},
            "nobody": {"tag": "boss", "value": "position.1", "at_least": 0}}}"#;
        let promises = parse_promises(text).unwrap();
        let watch = watch(Rules::Right, &promises);
        assert_eq!(watch.first_broken(), None);
        assert_eq!(watch.never_checked().count(), 2);
    }
}
