//! Menus are part of the game: an input log plays them, and nothing else moves meanwhile.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_core::{
    Game, Input, Levels, MenuControls, Replay, Simulation, Status, World, first_divergence,
};
use forja_schema::{Diagnostic, InputLog, InputSpan, Scene, parse_input_log, parse_scene};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Up,
    Down,
    /// It also is what accepts.
    Jump,
    /// It opens the menu and leaves it.
    Pause,
}

struct Pausing;

/// What the rules saw: ticks with a jump, and choices.
type Seen = (Vec<u64>, Vec<(u64, String)>);

impl Game for Pausing {
    type State = Seen;
    type Action = Act;
    type Axis = ();
    const ACTIONS: &'static [(&'static str, Act)] =
        &[("up", Act::Up), ("down", Act::Down), ("jump", Act::Jump), ("pause", Act::Pause)];
    const MENU_CONTROLS: Option<MenuControls<Act>> = Some(MenuControls {
        previous: Act::Up,
        next: Act::Down,
        accept: Act::Jump,
        back: Act::Pause,
    });

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> Seen {
        Seen::default()
    }
    fn step(&self, world: &mut World<Seen>, input: &Input<Self>) {
        let tick = world.tick();
        if input.is_held(Act::Jump) {
            world.state.0.push(tick);
        }
        if let Some(choice) = world.menu_choice() {
            let entry = choice.entry.clone().unwrap_or("none".to_string());
            world.state.1.push((tick, entry));
        }
        if input.is_held(Act::Pause) {
            world.open_menu("pause");
        }
    }
    fn status(&self, _: &World<Seen>) -> Status {
        Status::Playing
    }
}

fn scene() -> Scene {
    let entry = |name: &str| json!({"name": name, "text": name.to_uppercase()});
    let text = json!({"format": 1, "seed": 7, "background": [0, 0, 0],
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 60}},
        "physics": {"space": "3d"}, "fonts": {"sans": "sans.ttf"},
        "menus": {"pause": {"font": "sans", "size": 0.1,
            "entries": [entry("go_on"), entry("again"), entry("leave")]}},
        "entities": [{"id": "ball", "shape": "ball", "position": [0, 90, 0], "size": [1, 1, 1],
            "color": [1, 1, 1], "physics": {"motion": "dynamic"}}]});
    parse_scene(&text.to_string()).unwrap()
}

/// Holds each action during some ticks.
fn log(ticks: u64, spans: &[(u64, u64, &str)]) -> InputLog {
    let spans =
        spans.iter().map(|(from, to, act)| json!({"from": from, "to": to, "actions": [act]}));
    let text = json!({"format": 1, "ticks": ticks, "spans": spans.collect::<Vec<_>>()});
    parse_input_log(&text.to_string(), &forja_core::controls_of::<Pausing>()).unwrap()
}

fn events(world: &World<Seen>) -> Vec<(u64, &str, &str)> {
    world.events().map(|event| (event.tick, event.kind, event.entity.as_str())).collect()
}

#[test]
fn a_menu_is_played_from_the_inputs_and_tells_the_rules_what_was_chosen() {
    let scene = scene();
    // Down twice from the first entry, and then up once: the second one.
    let spans = [
        (10, 15, "pause"),
        (20, 30, "down"),
        (32, 33, "down"),
        (35, 36, "up"),
        (40, 50, "jump"),
        (55, 56, "jump"),
    ];
    let inputs = log(80, &spans);
    let mut replay = Replay::new(&Pausing, &scene, &inputs);
    replay.run_until(35);
    assert_eq!(replay.world().open_menu_entry(), Some(("pause", 2)));
    replay.run_until(u64::MAX);
    let world = replay.world();
    let expected = [
        (11, "menu_opened", "pause"),
        (21, "menu_moved", "again"),
        (33, "menu_moved", "leave"),
        (36, "menu_moved", "again"),
        (41, "menu_chosen", "again"),
    ];
    assert_eq!(events(world), expected);
    // The menu lasted 30 ticks, so what came at 41 is the tick 11 of the game. The jump that chose
    // is not one of the player until it is released.
    assert_eq!((world.ticks_played(), world.tick()), (80, 50));
    assert_eq!(world.state, (vec![25], vec![(11, "again".to_string())]));
    assert_eq!(first_divergence(&Pausing, &scene, &inputs).unwrap(), None);

    let still = log(50, &[]);
    let mut without = Replay::new(&Pausing, &scene, &still);
    without.run_until(u64::MAX);
    assert_eq!(world.bodies, without.world().bodies, "nothing moved while it was open");
}

#[test]
fn the_entries_go_round_and_the_player_may_go_back() {
    let mut scene = scene();
    let inputs = log(50, &[(0, 1, "pause"), (5, 6, "up"), (8, 9, "down"), (20, 40, "pause")]);
    let mut replay = Replay::new(&Pausing, &scene, &inputs);
    replay.run_until(u64::MAX);
    let expected = [
        (1, "menu_opened", "pause"),
        (6, "menu_moved", "leave"),
        (9, "menu_moved", "go_on"),
        (21, "menu_left", "pause"),
    ];
    // Held after it left, `pause` does not open it again.
    assert_eq!(events(replay.world()), expected);
    assert_eq!(replay.world().state.1, [(1, "none".to_string())]);

    scene.menus.get_mut("pause").unwrap().can_go_back = false;
    let mut replay = Replay::new(&Pausing, &scene, &inputs);
    replay.run_until(u64::MAX);
    assert_eq!(replay.world().open_menu_entry(), Some(("pause", 0)));
}

#[test]
fn an_entry_is_pointed_at_and_chosen() {
    let point = |from: u64, to: u64, entry: &str| InputSpan {
        menu_entry: Some(entry.to_string()),
        ..log(99, &[(from, to, "jump")]).spans.remove(0)
    };
    let only = |span: InputSpan| InputSpan { actions: Default::default(), ..span };
    let mut inputs = log(40, &[(1, 2, "pause"), (6, 7, "down")]);
    inputs.spans.extend([
        only(point(0, 1, "leave")),
        only(point(4, 6, "again")),
        only(point(10, 12, "nothing")),
        // In the same tick, as a mouse does.
        point(20, 21, "go_on"),
    ]);
    let scene = scene();
    let mut replay = Replay::new(&Pausing, &scene, &inputs);
    replay.run_until(u64::MAX);
    let expected = [
        (2, "menu_opened", "pause"),
        (5, "menu_moved", "again"),
        (7, "menu_moved", "leave"),
        (21, "menu_chosen", "go_on"),
    ];
    assert_eq!(events(replay.world()), expected);
    assert_eq!(replay.world().state, (vec![], vec![(2, "go_on".to_string())]));
}

#[test]
fn a_game_saved_in_a_menu_goes_on_in_it() {
    let scene = scene();
    let spans = [(10, 15, "pause"), (20, 22, "down"), (30, 40, "jump")];
    let whole = log(100, &spans);
    let mut whole = Replay::new(&Pausing, &scene, &whole);
    whole.run_until(u64::MAX);
    for tick in [12_u64, 21, 25, 31] {
        let inputs = log(100, &spans);
        let mut start = Replay::new(&Pausing, &scene, &inputs);
        start.run_until(tick);
        let save = start.world().save().unwrap();
        let rest = spans.iter().filter(|(_, to, _)| *to > tick);
        let rest: Vec<_> =
            rest.map(|(from, to, act)| (from.saturating_sub(tick), to - tick, *act)).collect();
        let rest = log(100 - tick, &rest);
        let read = Simulation::resume(&Pausing, &scene, &save).unwrap();
        let mut rest = Replay::of(read, &rest);
        rest.run_until(u64::MAX);
        assert_eq!(rest.world().ticks_played(), 100);
        assert_eq!(rest.world().state, whole.world().state, "saved at {tick}");
    }
}

#[test]
#[should_panic(expected = "the rules open the menu \"pause\", not in `menus`")]
fn rules_cannot_open_a_menu_that_is_not_there() {
    let (mut scene, inputs) = (scene(), log(9, &[(1, 2, "pause")]));
    scene.menus.clear();
    Replay::new(&Pausing, &scene, &inputs).run_until(u64::MAX);
}

/// Opens a menu in its first tick, and then does something else in it. It counts the ticks in which
/// the player does the only thing there is to do.
struct Opener<const HAS_CONTROLS: bool>(fn(&mut World<u32>));

impl<const HAS_CONTROLS: bool> Game for Opener<HAS_CONTROLS> {
    type State = u32;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[("jump", ())];
    const MENU_CONTROLS: Option<MenuControls<()>> = if HAS_CONTROLS {
        Some(MenuControls { previous: (), next: (), accept: (), back: () })
    } else {
        None
    };

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> u32 {
        0
    }
    fn step(&self, world: &mut World<u32>, input: &Input<Self>) {
        world.state += u32::from(input.is_held(()));
        if world.tick() == 0 {
            world.open_menu("pause");
            self.0(world);
        }
    }
    fn status(&self, _: &World<u32>) -> Status {
        Status::Playing
    }
}

#[test]
fn a_menu_opened_while_leaving_the_level_stops_nothing() {
    let mut first = scene();
    first.levels.insert("cave".to_string());
    let others = [("cave".to_string(), scene())].into();
    let levels = Levels { first: &first, others: &others };
    let (inputs, game) = (log(9, &[(0, 9, "jump")]), Opener::<true>(|world| world.enter("cave")));
    let mut replay = Replay::new(&game, levels, &inputs);
    replay.run_until(u64::MAX);
    let world = replay.world();
    assert_eq!((world.open_menu_entry(), world.tick(), world.state), (None, 9, 9));
}

#[test]
fn a_menu_that_the_rules_empty_closes_alone() {
    let (scene, inputs) = (scene(), log(9, &[]));
    for empty in [
        |world: &mut World<u32>| world.menus.clear(),
        |world: &mut World<u32>| world.menus.get_mut("pause").unwrap().entries.clear(),
    ] {
        let game = Opener::<true>(empty);
        let mut replay = Replay::new(&game, &scene, &inputs);
        replay.run_until(u64::MAX);
        assert_eq!((replay.world().open_menu_entry(), replay.world().tick()), (None, 8));
    }
}

#[test]
#[should_panic(expected = "`Game::MENU_CONTROLS` is not set")]
fn a_menu_that_nobody_could_close_is_a_mistake() {
    let (scene, inputs) = (scene(), log(9, &[]));
    Replay::new(&Opener::<false>(|_| ()), &scene, &inputs).run_until(u64::MAX);
}
