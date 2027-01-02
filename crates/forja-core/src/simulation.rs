use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{
    Camera, Controls, Diagnostic, Forces, InputFrame, InputLog, InputReader, Look, MusicTrack,
    Scene, SoundLoop, Text,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use glam::{Quat, Vec3};

use crate::{Body, HashError, Levels, MAX_TICKS_PER_SECOND, MenuControls, SaveError, World};

/// The rules of one game.
pub trait Game {
    /// The game's own state, such as the score. Every field takes part in the replay check and in
    /// saved games, so `#[serde(skip)]` and `#[serde(untagged)]` lose what no check can see.
    type State: Clone + Serialize + DeserializeOwned;
    /// What a player can do or not do, usually an `enum`; `()` for none.
    type Action: Copy + Ord + 'static;
    /// What a player does with a strength, such as steering; `()` for none.
    type Axis: Copy + Ord + 'static;
    /// Every action with its name in input logs and bindings.
    const ACTIONS: &'static [(&'static str, Self::Action)];
    /// Every axis with its name in input logs and bindings.
    const AXES: &'static [(&'static str, Self::Axis)] = &[];
    /// Most players in one game, up to [`MAX_PLAYERS`], or [`MAX_PLAYERS_APART`] with a [`Self::SIGHT`]. The rules read what each one does with
    /// [`Input::player`], and nothing else changes for them when the players are far from each other.
    const PLAYERS: usize = 1;
    /// How far around their place, in metres, each player of a game over a network has the things. Without it
    /// everybody has the whole game, which is exact and best for some tens of players. With it only what is near
    /// travels, for games with hundreds of them. The rules then also run where most things are missing, and say
    /// in [`Self::place_of`] where each player is.
    const SIGHT: Option<f32> = None;
    /// Ticks in one second of game time, from 1 to [`MAX_TICKS_PER_SECOND`]. An input waits for
    /// the next tick, so a faster game answers sooner and costs more.
    const TICKS_PER_SECOND: u32 = 120;
    /// Pictures that `play` should show in a second, up to [`Self::TICKS_PER_SECOND`], because one without
    /// a new tick would show the same. A slower screen or computer shows fewer. They change nothing in
    /// the game. 60 are enough for most; in a competition more are seen sooner.
    const PICTURES_PER_SECOND: u32 =
        if Self::TICKS_PER_SECOND < 60 { Self::TICKS_PER_SECOND } else { 60 };
    /// The actions that move in menus and choose. A game without them cannot open any.
    const MENU_CONTROLS: Option<MenuControls<Self::Action>> = None;
    /// Game time of one tick, in seconds.
    const TICK_SECONDS: f32 = 1.0 / Self::TICKS_PER_SECOND as f32;

    /// What this game needs from a scene and `scene` does not have.
    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic>;
    /// The game's own state before the first tick.
    fn start(&self, scene: &Scene) -> Self::State;
    /// Advances the game by one tick with what the player does in it. Then the physics of the
    /// scene, if it has any, move the entities with the velocity the rules left them.
    fn step(&self, world: &mut World<Self::State>, input: &Input<Self>);
    /// What the rules do as soon as the physics have moved everything, still in the same tick. Report
    /// here what hit something: [`Self::step`] only finds out one tick later, and so would the sound.
    /// A velocity given here moves things in the next tick. It is not called while a menu is open, nor
    /// for what already touches when a level starts.
    fn after_physics(&self, _world: &mut World<Self::State>) {}
    /// Prepares a level that the rules entered with [`World::enter`], before anything moves in it.
    /// `world` already is the new one, with the state that the game had. `before` are the entities
    /// of the one left, such as a player whose health goes on. What touches is found afterwards, so
    /// until then nothing does and no ray hits. It cannot enter another level.
    fn enter(
        &self,
        _world: &mut World<Self::State>,
        _scene: &Scene,
        _before: &BTreeMap<String, Body>,
    ) {
    }
    /// What the player should feel in the hands now. Nothing unless the game says otherwise.
    /// A force lasts half a second, so below 5 ticks per second it comes and goes.
    fn forces(&self, _world: &World<Self::State>) -> Forces {
        Forces::default()
    }
    /// What is heard now and lasts, such as an engine or the wind. A sound starts when it appears
    /// here, follows its changes and ends when it is no longer here. For what happens at one
    /// moment use `World::emit`.
    fn sound_loops(&self, _world: &World<Self::State>) -> Vec<SoundLoop> {
        Vec::new()
    }
    /// Every track of music that plays now, with its volume. It is also asked in a menu and once the
    /// game has ended. The one in `music` of the sounds file unless the game says otherwise.
    fn music(&self, _world: &World<Self::State>) -> Vec<MusicTrack<'static>> {
        vec![MusicTrack::default()]
    }

    /// What only `player` sees, in a game for several. The one of `world` for all unless the game says
    /// otherwise. The other players and the rules never know of it.
    fn seen_by(&self, world: &World<Self::State>, _player: usize) -> View {
        View { camera: world.camera.clone(), look: world.look.clone(), texts: world.texts.clone() }
    }

    /// Where `player` is, in a game with a [`Self::SIGHT`]; nothing while they are nowhere.
    fn place_of(&self, _world: &World<Self::State>, _player: usize) -> Option<Vec3> {
        None
    }

    /// Whether the game goes on.
    fn status(&self, world: &World<Self::State>) -> Status;
}

/// What each player may see in another way, although the world is the same for all.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Point of view. Sounds are heard from it too.
    pub camera: Camera,
    /// How the light becomes a picture.
    pub look: Option<Look>,
    /// The letters over the picture, by name.
    pub texts: BTreeMap<String, Text>,
}

/// The names a game accepts in input logs and bindings.
pub fn controls_of<G: Game>() -> Controls {
    Controls {
        actions: G::ACTIONS.iter().map(|(name, _)| *name).collect(),
        axes: G::AXES.iter().map(|(name, _)| *name).collect(),
        players: G::PLAYERS,
    }
}

/// Most players that a game can have when everybody has the whole of it.
pub const MAX_PLAYERS: usize = 64;
/// Most players that a game with a [`Game::SIGHT`] can have.
pub const MAX_PLAYERS_APART: usize = 4_096;

/// What the player does during one tick. In a game with several, what the first one does, and
/// [`Input::player`] has all of them.
pub struct Input<G: Game + ?Sized> {
    held: BTreeSet<G::Action>,
    axes: BTreeMap<G::Axis, f32>,
    /// Nothing in a game with one player.
    players: Vec<Option<Input<G>>>,
}

impl<G: Game + ?Sized> Input<G> {
    /// Whether the player holds `action`.
    pub fn is_held(&self, action: G::Action) -> bool {
        self.held.contains(&action)
    }

    /// Strength of `axis`: -1 to 1 for a stick, 0 to 1 for a pedal, 0 at rest.
    pub fn axis(&self, axis: G::Axis) -> f32 {
        self.axes.get(&axis).copied().unwrap_or(0.0)
    }

    /// What each player does, by number from 0; nothing in the place of one who is not in the game
    /// now. All numbers are lower than [`Game::PLAYERS`].
    pub fn of_players(frames: &[Option<InputFrame>]) -> Self {
        assert!(frames.len() <= G::PLAYERS, "{} players of {}", frames.len(), G::PLAYERS);
        let read = |frame: &Option<InputFrame>| frame.as_ref().map(Self::from);
        let first = frames.first().and_then(Option::as_ref).cloned().unwrap_or_default();
        Self { players: frames.iter().map(read).collect(), ..Self::from(&first) }
    }

    /// What the player `number` does, from 0. Nothing when nobody has that place now: a player far
    /// away may leave and come back at any tick.
    pub fn player(&self, number: usize) -> Option<&Self> {
        if self.players.is_empty() {
            return (number == 0).then_some(self);
        }
        self.players.get(number)?.as_ref()
    }

    /// Which actions of the menus are held, by any of the players.
    fn menu_actions(&self) -> [bool; 4] {
        G::MENU_CONTROLS.map_or([false; 4], |menu| {
            menu.all().map(|it| {
                self.is_held(it) || self.players.iter().flatten().any(|one| one.is_held(it))
            })
        })
    }

    /// The same without the actions of the menus that are marked.
    fn without(&self, marked: [bool; 4]) -> Self {
        let mut held = self.held.clone();
        for (action, _) in
            G::MENU_CONTROLS.iter().flat_map(|menu| menu.all()).zip(marked).filter(|(_, it)| *it)
        {
            held.remove(&action);
        }
        let players = self.players.iter().map(|one| Some(one.as_ref()?.without(marked)));
        Self { held, axes: self.axes.clone(), players: players.collect() }
    }
}

impl<G: Game + ?Sized> From<&InputFrame> for Input<G> {
    fn from(frame: &InputFrame) -> Self {
        let held = G::ACTIONS.iter().filter(|(name, _)| frame.actions.contains(*name));
        let axes = G::AXES.iter().filter_map(|(name, axis)| Some((*axis, *frame.axes.get(*name)?)));
        Self {
            held: held.map(|(_, action)| *action).collect(),
            axes: axes.collect(),
            players: Vec::new(),
        }
    }
}

/// Whether a game goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It goes on.
    Playing,
    /// The player reached the end.
    Won,
    /// The player failed.
    Lost,
}

/// The event of each change of level. Its entity is the name of the new one.
pub const LEVEL_ENTERED: &str = "level_entered";

/// A game being played, one tick at a time.
pub struct Simulation<'a, G: Game> {
    game: &'a G,
    levels: Levels<'a>,
    pub(crate) world: World<G::State>,
}

impl<'a, G: Game> Simulation<'a, G> {
    /// Starts a game in the first of its levels, or in its only scene. They must be valid:
    /// `parse_scene` checks them.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>) -> Self {
        let levels = levels.into();
        const {
            assert!(G::TICKS_PER_SECOND >= 1 && G::TICKS_PER_SECOND <= MAX_TICKS_PER_SECOND);
            let most = if G::SIGHT.is_some() { MAX_PLAYERS_APART } else { MAX_PLAYERS };
            assert!(G::PLAYERS >= 1 && G::PLAYERS <= most);
            assert!(G::PICTURES_PER_SECOND >= 1 && G::PICTURES_PER_SECOND <= G::TICKS_PER_SECOND);
        }
        Self { game, levels, world: World::new(levels.first, game.start(levels.first)) }
    }

    /// Goes on from the game that [`World::save`] wrote in the same levels. Without physics it goes on
    /// exactly as if it had never stopped. With them it always goes on in the same way, but what
    /// rests or slides may end a hair away from where it would have.
    ///
    /// # Errors
    /// The first mistake of `save`.
    pub fn resume(
        game: &'a G,
        levels: impl Into<Levels<'a>>,
        save: &str,
    ) -> Result<Self, Vec<Diagnostic>> {
        let levels = levels.into();
        Ok(Self { game, levels, world: World::resume(save, &levels)? })
    }

    /// The same game as if it had been saved now and [resumed](Self::resume), and what was saved. Everybody
    /// who plays it and does this at the same tick goes on in the same way, to the last bit, as does who
    /// resumes that save.
    ///
    /// # Errors
    /// When the game cannot be [saved](World::save).
    pub fn renewed(&self) -> Result<(Self, String), SaveError> {
        let save = self.world.save()?;
        let world = World::resume(&save, &self.levels).map_err(|found| SaveError::of(&found))?;
        Ok((Self { game: self.game, levels: self.levels, world }, save))
    }

    /// The same game again, which goes on exactly as this one with the same inputs. Of the events it
    /// only has those of the last tick. It is much faster than [`World::save`], but only this
    /// program can go on from it.
    pub fn fork(&self) -> Self {
        Self { game: self.game, levels: self.levels, world: self.world.fork() }
    }

    /// The rules.
    pub fn rules(&self) -> &'a G {
        self.game
    }

    /// The current world.
    pub fn world(&self) -> &World<G::State> {
        &self.world
    }

    /// Whether the game goes on.
    pub fn status(&self) -> Status {
        self.game.status(&self.world)
    }

    /// Shows this moment to `show` as `player` sees it. Nothing of it stays in the game.
    pub fn as_seen_by<R>(&mut self, player: usize, show: impl FnOnce(&Self) -> R) -> R {
        self.as_seen_with(player, &mut BTreeMap::new(), show)
    }

    /// The same with some things in another place and turned in another way, by their id.
    pub fn as_seen_with<R>(
        &mut self,
        player: usize,
        places: &mut BTreeMap<String, (Vec3, Quat)>,
        show: impl FnOnce(&Self) -> R,
    ) -> R {
        self.world.swap_places(places);
        let mut view = self.game.seen_by(&self.world, player);
        self.world.swap_view(&mut view);
        let shown = show(self);
        self.world.swap_view(&mut view);
        self.world.swap_places(places);
        shown
    }

    /// What the player should feel now; nothing in a menu or once the game has ended.
    pub fn forces(&self) -> Forces {
        match self.status() {
            Status::Playing if self.world.menu.open.is_none() => {
                self.game.forces(&self.world).scaled(1.0)
            }
            _ => Forces::default(),
        }
    }

    /// The sounds that last and are heard now; none in a menu or once the game has ended.
    pub fn sound_loops(&self) -> Vec<SoundLoop> {
        match self.status() {
            Status::Playing if self.world.menu.open.is_none() => self.game.sound_loops(&self.world),
            _ => Vec::new(),
        }
    }

    /// The tracks of music that play now, also in a menu and once the game has ended.
    pub fn music(&self) -> Vec<MusicTrack<'static>> {
        self.game.music(&self.world)
    }

    /// Plays one tick. Returns false, and changes nothing, once the game has ended.
    pub fn step(&mut self, input: &Input<G>) -> bool {
        let goes_on = self.status() == Status::Playing;
        if goes_on && self.world.menu.open.is_some() {
            self.step_menu(input);
        } else if goes_on {
            self.step_rules(input);
            if self.world.entering.is_none() {
                if let Some(scene) = self.levels.scene_of(self.world.level()) {
                    self.world.follow_regions(scene, false);
                }
                self.world.advance(G::TICK_SECONDS);
                self.game.after_physics(&mut self.world);
            }
            match self.world.entering.take() {
                None => self.world.end_tick(G::TICK_SECONDS),
                Some(level) => self.enter(level),
            }
            self.world.menu.end_tick();
            self.world.check_looks();
        }
        goes_on
    }

    fn step_menu(&mut self, input: &Input<G>) {
        assert!(G::MENU_CONTROLS.is_some(), "a menu is open and `Game::MENU_CONTROLS` is not set");
        let world = &mut self.world;
        if let Some((kind, entity)) = world.menu.step(&world.menus, input.menu_actions()) {
            world.emit_at(kind, &entity, None);
        }
        world.menu.ticks = world.menu.ticks.saturating_add(1);
    }

    fn step_rules(&mut self, input: &Input<G>) {
        let still_held = self.world.menu.still_held(input.menu_actions());
        if still_held.contains(&true) {
            self.game.step(&mut self.world, &input.without(still_held));
        } else {
            self.game.step(&mut self.world, input);
        }
        self.world.menu.choice = None;
    }

    fn enter(&mut self, level: String) {
        let scene = self.levels.next(self.world.level(), &level);
        let before = self.world.change_level(level.clone(), scene);
        // An entity may have the name of the level.
        self.world.emit_at(LEVEL_ENTERED, &level, None);
        self.game.enter(&mut self.world, scene, &before);
        assert!(self.world.entering.is_none(), "`Game::enter` cannot enter another level");
        // The rules may have put the player in another place.
        self.world.follow_regions(scene, true);
        self.world.start_looks(scene);
        self.world.start_physics(scene);
        self.world.end_tick(G::TICK_SECONDS);
    }
}

/// What an input log says now.
fn input_of<G: Game>(inputs: &InputReader<'_>) -> Input<G> {
    let frames: Vec<_> = (0..G::PLAYERS).map(|player| inputs.of_player(player)).collect();
    Input::of_players(&frames)
}

/// A game being played from an input log.
pub struct Replay<'a, G: Game> {
    simulation: Simulation<'a, G>,
    inputs: InputReader<'a>,
    /// Ticks of the inputs.
    ticks: u64,
    /// The tick of the world at tick 0 of the inputs.
    first_tick: u64,
    input: Input<G>,
    input_changes_at: u64,
}

impl<'a, G: Game> Replay<'a, G> {
    /// Starts a game. All files must be valid: `parse_scene` and `parse_input_log` check them.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, inputs: &'a InputLog) -> Self {
        Self::of(Simulation::new(game, levels), inputs)
    }

    /// Goes on with `simulation`; tick 0 of `inputs` is its next tick.
    pub fn of(simulation: Simulation<'a, G>, inputs: &'a InputLog) -> Self {
        let mut reader = InputReader::new(inputs);
        Self {
            input_changes_at: reader.go_to(0),
            input: input_of(&reader),
            inputs: reader,
            ticks: inputs.ticks,
            first_tick: simulation.world().ticks_played(),
            simulation,
        }
    }

    /// The current world.
    pub fn world(&self) -> &World<G::State> {
        self.simulation.world()
    }

    /// Shows this moment to `show` as `player` sees it. Nothing of it stays in the game.
    pub fn as_seen_by<R>(
        &mut self,
        player: usize,
        show: impl FnOnce(&Simulation<'a, G>) -> R,
    ) -> R {
        self.simulation.as_seen_by(player, show)
    }

    /// Whether the game goes on.
    pub fn status(&self) -> Status {
        self.simulation.status()
    }

    /// What the player should feel now; nothing in a menu or once the game has ended.
    pub fn forces(&self) -> Forces {
        self.simulation.forces()
    }

    /// The sounds that last and are heard now; none in a menu or once the game has ended.
    pub fn sound_loops(&self) -> Vec<SoundLoop> {
        self.simulation.sound_loops()
    }

    /// The tracks of music that play now, also in a menu and once the game has ended.
    pub fn music(&self) -> Vec<MusicTrack<'static>> {
        self.simulation.music()
    }

    /// Plays one tick. Returns false, and changes nothing, once the game or the log has ended.
    pub fn step(&mut self) -> bool {
        let tick = self.world().ticks_played().saturating_sub(self.first_tick);
        if tick >= self.ticks {
            return false;
        }
        if tick >= self.input_changes_at {
            self.input_changes_at = self.inputs.go_to(tick);
            self.input = input_of(&self.inputs);
        }
        self.simulation.step(&self.input)
    }

    /// Plays until `tick` ticks are played, counted from the start of the game, or until the game
    /// or the log ends.
    pub fn run_until(&mut self, tick: u64) {
        while self.world().ticks_played() < tick && self.step() {}
    }
}

/// The first tick at which two plays of the same game differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Divergence {
    /// Ticks simulated when the worlds were first different.
    pub tick: u64,
}

/// Plays the whole game, then plays it again, and compares world and status after every tick. The
/// second play goes on from a [fork](Simulation::fork) of itself now and then.
///
/// It finds state that survives from one play to the next, or that a copy of the game loses. It cannot find a value that stays the
/// same while the program runs, such as one read from the computer.
///
/// # Errors
/// When the game's own state cannot be serialized.
pub fn first_divergence<'a, G: Game>(
    game: &'a G,
    levels: impl Into<Levels<'a>>,
    inputs: &'a InputLog,
) -> Result<Option<Divergence>, HashError> {
    let levels = levels.into();
    first_difference(|| Ok(Replay::new(game, levels, inputs)))
}

/// As [`first_divergence`], for plays that `start` gives from the same place.
///
/// # Errors
/// When the game's own state cannot be serialized, or those of `start`.
pub fn first_difference<'a, G: Game + 'a, E: From<HashError>>(
    start: impl Fn() -> Result<Replay<'a, G>, E>,
) -> Result<Option<Divergence>, E> {
    let start_of_first = start()?;
    let first_tick = start_of_first.world().ticks_played();
    let first = fingerprints(start_of_first, u64::MAX)?;
    let second = fingerprints(start()?, TICKS_BETWEEN_FORKS)?;
    let same = first.iter().zip(&second).take_while(|(one, other)| one == other).count();
    let identical = same == first.len() && same == second.len();
    Ok((!identical).then_some(Divergence { tick: first_tick.saturating_add(same as u64) }))
}

/// Not a divisor of a second, so that forks fall at every moment of what repeats.
const TICKS_BETWEEN_FORKS: u64 = 37;

/// The world's hash and the status before the first tick and after each one. The game is changed for
/// a fork of itself every `forks` ticks.
fn fingerprints<G: Game>(
    mut replay: Replay<G>,
    forks: u64,
) -> Result<Vec<(u64, Status)>, HashError> {
    let mut found = vec![(replay.world().hash()?, replay.status())];
    while replay.step() {
        if replay.world().ticks_played().is_multiple_of(forks) {
            replay.simulation = replay.simulation.fork();
        }
        found.push((replay.world().hash()?, replay.status()));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_EVENTS;
    use forja_schema::{Camera, InputSpan, Look, Projection};
    use std::cell::Cell;

    /// Runs `rule` each tick; its `Cell` survives between plays, as a global variable would.
    struct Leaky {
        kept: Cell<u32>,
        rule: fn(&Cell<u32>, &mut World<f32>),
        ending: fn(&Cell<u32>) -> Status,
    }

    impl Leaky {
        fn with_rule(rule: fn(&Cell<u32>, &mut World<f32>)) -> Self {
            Self { kept: Cell::new(0), rule, ending: |_| Status::Playing }
        }
    }

    impl Game for Leaky {
        type State = f32;
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[("wait", ())];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, scene: &Scene) -> f32 {
            scene.background[0]
        }
        fn step(&self, world: &mut World<f32>, _: &Input<Self>) {
            (self.rule)(&self.kept, world);
        }
        fn status(&self, _: &World<f32>) -> Status {
            (self.ending)(&self.kept)
        }
    }

    fn count(kept: &Cell<u32>) -> u32 {
        kept.replace(kept.get().saturating_add(1))
    }

    fn scene(seed: u64) -> Scene {
        let projection = Projection::Orthographic { height: 1.0 };
        let camera = Camera { position: [0.0, 1.0, 1.0], target: [0.0; 3], projection };
        Scene {
            format: 2,
            seed,
            background: [0.0; 3],
            camera,
            models: Default::default(),
            pixels: None,
            screen: None,
            sun: None,
            sky: None,
            fog: None,
            wind: None,
            look: None,
            other_looks: Vec::new(),
            may_show: Default::default(),
            materials: Default::default(),
            sheets: Default::default(),
            maps: Default::default(),
            lands: Default::default(),
            copies: Default::default(),
            puppets: Default::default(),
            effects: Default::default(),
            fonts: Default::default(),
            texts: Default::default(),
            physics: None,
            levels: Default::default(),
            regions: None,
            menus: Default::default(),
            substances: BTreeMap::new(),
            entities: Vec::new(),
        }
    }

    fn log(ticks: u64) -> InputLog {
        InputLog { format: 1, ticks, players: None, spans: Vec::new() }
    }

    fn divergence(game: &Leaky) -> Option<u64> {
        first_divergence(game, &scene(1), &log(50)).unwrap().map(|found| found.tick)
    }

    #[test]
    fn finds_the_tick_where_hidden_state_leaks_in() {
        let pure = Leaky::with_rule(|_, world| world.state = world.random_u32() as f32);
        assert_eq!(divergence(&pure), None);
        let state = Leaky::with_rule(|kept, world| world.state = count(kept) as f32);
        assert_eq!(divergence(&state), Some(1));
        let high_score = Leaky::with_rule(|kept, world| {
            kept.set(kept.get().max(world.random_u32()));
            world.state = kept.get() as f32;
        });
        assert_eq!(divergence(&high_score), Some(1));
        let not_finite = Leaky::with_rule(|kept, world| {
            world.state = if count(kept) < 50 { f32::NAN } else { f32::INFINITY };
        });
        assert_eq!(divergence(&not_finite), Some(1));
        let event = Leaky::with_rule(|kept, world| world.emit("counted", &count(kept).to_string()));
        assert_eq!(divergence(&event), Some(1));
    }

    #[test]
    fn says_which_effects_the_rules_turned_on_without_the_scene_saying_so() {
        fn mirrors() -> Look {
            Look { mirrors: true, contact_shade: false, ..Look::default() }
        }
        let bounced = Look { bounced_light: true, ..Look::default() };
        let game = Leaky::with_rule(|_, world| {
            world.look = (world.tick() == 7).then(|| Look { bounced_light: true, ..mirrors() });
        });
        let late = |look: Option<Look>, other_looks: Vec<Look>, pixels| {
            let scene = Scene { look, other_looks, pixels, ..scene(1) };
            let log = log(20);
            let mut replay = Replay::new(&game, &scene, &log);
            replay.run_until(u64::MAX);
            replay.world().late_effects().clone().into_iter().collect::<Vec<_>>()
        };
        assert_eq!(late(None, Vec::new(), None), [("bounced_light", 8), ("mirrors", 8)]);
        assert_eq!(late(Some(mirrors()), Vec::new(), None), [("bounced_light", 8)]);
        assert_eq!(late(Some(mirrors()), vec![bounced], None), []);
        let pixels = forja_schema::Pixels { width: 64, height: 64, palette: Vec::new() };
        assert_eq!(late(None, Vec::new(), Some(pixels)), []);
    }

    #[test]
    fn says_what_the_rules_made_appear_without_the_scene_saying_so() {
        let game = Leaky::with_rule(|_, world| {
            if world.tick() == 7 {
                let lamp = r#"{"id": "lamp", "position": [0, 0, 0], "size": [1, 1, 1],
                    "color": [1, 1, 1], "lamp": {"color": [1, 1, 1], "reach": 5, "shadows": true}}"#;
                let lamp: forja_schema::Entity = serde_json::from_str(lamp).unwrap();
                let lamp = crate::Body::from(&lamp);
                world.bodies.insert("lamp".to_string(), lamp);
            }
            if world.tick() == 9 {
                world.bodies.remove("lamp");
            }
        });
        let late = |may_show: &[forja_schema::SlowThing]| {
            let scene = Scene { may_show: may_show.iter().copied().collect(), ..scene(1) };
            let log = log(20);
            let mut replay = Replay::new(&game, &scene, &log);
            replay.run_until(u64::MAX);
            replay.world().late_things().clone().into_iter().collect::<Vec<_>>()
        };
        let (lamps, shadows) =
            (forja_schema::SlowThing::Lamps, forja_schema::SlowThing::LampShadows);
        assert_eq!(late(&[]), [(lamps, 8), (shadows, 8)]);
        assert_eq!(late(&[lamps]), [(shadows, 8)]);
        assert_eq!(late(&[lamps, shadows]), []);
    }

    #[test]
    fn finds_an_ending_that_depends_on_the_play_before() {
        let mut game = Leaky::with_rule(|kept, _| {
            count(kept);
        });
        game.ending = |kept| if kept.get() < 60 { Status::Playing } else { Status::Won };
        assert_eq!(divergence(&game), Some(10));
    }

    #[test]
    fn stops_at_the_end_of_the_log_and_depends_on_the_seed() {
        let game = Leaky::with_rule(|_, world| world.state = world.random_u32() as f32);
        let log = log(3);
        let play = |seed| {
            let scene = scene(seed);
            let mut simulation = Replay::new(&game, &scene, &log);
            simulation.run_until(u64::MAX);
            assert_eq!(simulation.world().tick(), 3);
            simulation.world().hash().unwrap()
        };
        assert_eq!(play(1), play(1));
        assert_ne!(play(1), play(2));
    }

    #[test]
    fn holds_controls_exactly_during_their_spans() {
        struct Recorder;
        impl Game for Recorder {
            type State = Vec<(u64, f32)>;
            type Action = ();
            type Axis = ();
            const ACTIONS: &'static [(&'static str, ())] = &[("wait", ())];
            const AXES: &'static [(&'static str, ())] = &[("steer", ())];
            fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
                Vec::new()
            }
            fn start(&self, _: &Scene) -> Vec<(u64, f32)> {
                Vec::new()
            }
            fn step(&self, world: &mut World<Vec<(u64, f32)>>, input: &Input<Self>) {
                if input.is_held(()) {
                    world.state.push((world.tick(), input.axis(())));
                }
            }
            fn status(&self, _: &World<Vec<(u64, f32)>>) -> Status {
                Status::Playing
            }
        }
        let span = |from, to, steer| InputSpan {
            from,
            to,
            player: 0,
            actions: ["wait".to_string()].into(),
            axes: [("steer".to_string(), steer)].into(),
        };
        let mut log = log(20);
        log.spans = vec![span(0, 2, 0.5), span(5, 7, -1.0), span(6, 8, 0.0), span(19, 20, 1.0)];
        let scene = scene(1);
        let mut simulation = Replay::new(&Recorder, &scene, &log);
        simulation.run_until(u64::MAX);
        assert_eq!(
            simulation.world().state,
            [(0, 0.5), (1, 0.5), (5, -1.0), (6, 0.0), (7, 0.0), (19, 1.0)]
        );
    }

    /// Counts what each player does.
    struct Several;

    impl Game for Several {
        type State = BTreeMap<usize, (u32, f32)>;
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[("jump", ())];
        const AXES: &'static [(&'static str, ())] = &[("steer", ())];
        const PLAYERS: usize = 3;
        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) -> Self::State {
            BTreeMap::new()
        }
        fn step(&self, world: &mut World<Self::State>, input: &Input<Self>) {
            for number in 0..Self::PLAYERS {
                let Some(player) = input.player(number) else { continue };
                let (jumps, steered) = world.state.entry(number).or_default();
                *jumps = jumps.saturating_add(u32::from(player.is_held(())));
                *steered += player.axis(());
            }
        }
        fn status(&self, _: &World<Self::State>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn each_player_does_what_the_input_log_says_of_them() {
        let span = |player, from, to| InputSpan {
            from,
            to,
            player,
            actions: ["jump".to_string()].into(),
            axes: [("steer".to_string(), player as f32)].into(),
        };
        let mut log = log(10);
        log.spans = vec![span(0, 0, 4), span(1, 2, 5), span(2, 9, 10)];
        assert_eq!(log.validate(&controls_of::<Several>()), []);
        let scene = scene(1);
        let mut replay = Replay::new(&Several, &scene, &log);
        replay.run_until(u64::MAX);
        let expected = [(0, (4, 0.0)), (1, (3, 3.0)), (2, (1, 2.0))];
        assert_eq!(replay.world().state, expected.into());
        assert_eq!(first_divergence(&Several, &scene, &log).unwrap(), None);
        log.spans.push(span(3, 0, 1));
        let found = log.validate(&controls_of::<Several>());
        assert_eq!((found[0].code, found[0].path.as_str()), ("unknown_player", "spans[3].player"));
    }

    #[test]
    fn who_played_alone_is_alone_when_it_is_repeated() {
        let scene = scene(1);
        let mut alone = Simulation::new(&Several, &scene);
        (0..3).for_each(|_| assert!(alone.step(&Input::from(&InputFrame::default()))));
        for (players, there) in [(Some(1), 1), (None, 3)] {
            let log = InputLog { players, ..log(3) };
            let mut replay = Replay::new(&Several, &scene, &log);
            replay.run_until(u64::MAX);
            assert_eq!(replay.world().state.len(), there, "{players:?}");
            assert_eq!(replay.world().state == alone.world().state, there == 1);
        }
    }

    #[test]
    fn a_player_who_is_not_in_the_game_does_nothing() {
        let jump = InputFrame { actions: ["jump".to_string()].into(), axes: BTreeMap::new() };
        let input = Input::<Several>::of_players(&[None, Some(jump.clone())]);
        assert!(input.player(0).is_none() && input.player(2).is_none() && !input.is_held(()));
        assert!(input.player(1).is_some_and(|it| it.is_held(())));
        let alone = Input::<Several>::from(&jump);
        assert!(alone.player(0).is_some_and(|it| it.is_held(())) && alone.player(1).is_none());
    }

    #[test]
    fn a_fork_goes_on_alone_and_the_original_stays() {
        let game = Leaky::with_rule(|_, world| {
            world.state += world.random_u32() as f32;
            world.emit("ticked", "clock");
        });
        let scene = scene(1);
        let wait = Input::from(&InputFrame::default());
        let mut original = Simulation::new(&game, &scene);
        (0..5).for_each(|_| assert!(original.step(&wait)));
        let mut fork = original.fork();
        assert_eq!((fork.world().events().len(), fork.world().new_events().count()), (1, 1));
        let before = original.world().hash().unwrap();
        (0..5).for_each(|_| assert!(fork.step(&wait)));
        assert_eq!(original.world().hash().unwrap(), before);
        (0..5).for_each(|_| assert!(original.step(&wait)));
        assert_eq!(original.world().hash().unwrap(), fork.world().hash().unwrap());
    }

    #[test]
    fn finds_what_a_copy_of_the_state_loses() {
        #[derive(Deserialize, Serialize)]
        struct Forgetful(u32);
        impl Clone for Forgetful {
            fn clone(&self) -> Self {
                Self(0)
            }
        }
        struct Counter;
        impl Game for Counter {
            type State = Forgetful;
            type Action = ();
            type Axis = ();
            const ACTIONS: &'static [(&'static str, ())] = &[];
            fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
                Vec::new()
            }
            fn start(&self, _: &Scene) -> Forgetful {
                Forgetful(0)
            }
            fn step(&self, world: &mut World<Forgetful>, _: &Input<Self>) {
                world.state.0 = world.state.0.saturating_add(1);
            }
            fn status(&self, _: &World<Forgetful>) -> Status {
                Status::Playing
            }
        }
        let found = first_divergence(&Counter, &scene(1), &log(50)).unwrap();
        assert_eq!(found, Some(Divergence { tick: TICKS_BETWEEN_FORKS }));
    }

    #[test]
    fn keeps_the_last_events() {
        let game = Leaky::with_rule(|_, world| world.emit("ticked", "clock"));
        let log = log(MAX_EVENTS as u64 + 5);
        let scene = scene(1);
        let mut simulation = Replay::new(&game, &scene, &log);
        simulation.run_until(u64::MAX);
        let world = simulation.world();
        assert_eq!((world.events().len(), world.events_total()), (MAX_EVENTS, log.ticks));
        assert_eq!(world.events().last().unwrap().tick, log.ticks);
    }
}
