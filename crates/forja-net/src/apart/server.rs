use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use forja_core::{Body, Game, Levels, Simulation, Surroundings, Vec3, controls_of};
use forja_schema::Controls;
use forja_work::in_parallel;

use crate::apart::heard::{Heard, Heeded};
use crate::apart::messages::{FromClient, FromServer, Got, News, Number, Share};
use crate::apart::records::{Cells, Records, only_changes, pack};
use crate::apart::viewer::{Now, Room, Viewer};
use crate::apart::zones::{HOLDS, View, Zones};
use crate::apart::{BELIEVED, GONE, LEAVES_AT, SILENCE_OF_A_SERVER, is_scenery};
use crate::held::{Held, Tick};
use crate::inputs::{Inputs, Next};
use crate::messages::{BadPacket, MAX_PACKET_BYTES, read, write};
use crate::server::input_of;
use crate::{LONGEST_SILENCE, begins_at, micros, ticks_in};

/// Times each second that each client is told something, at most.
const TELLS: u32 = 30;
/// How much each client gets in a second. Only who has just come needs so much.
const FOR_CLIENT: Room = Room { bytes: 96 * 1024 / TELLS as usize, packets: 4 };
/// How much another server gets after each tick. It can say of no more than 64 packets whether they arrived, and
/// says it a tick or two later.
const FOR_SERVER: Room = Room { bytes: 24 * MAX_PACKET_BYTES, packets: 24 };
/// Players whose packets are written by one core at once.
const TOGETHER: usize = 16;
/// How long what the players did is remembered, to know what arrived too late.
const REMEMBERED: Duration = Duration::from_secs(1);

/// The game that counts, for many players who are far apart. It plays a tick when it is due, whoever is missing,
/// and tells each player only what is near them and they cannot guess.
///
/// Several can share a world. Each one then decides what is in its zone, and also has what is near it in the zones
/// of the others, who tell it.
pub struct ApartServer<'a, G: Game> {
    game: Simulation<'a, G>,
    controls: Controls,
    next: Next,
    seats: Vec<Seat>,
    /// What everybody did in the last ticks.
    past: VecDeque<Tick>,
    records: Records,
    players: Cells<u16>,
    /// Those in the zone of this server.
    living: Vec<u16>,
    /// Those who have a line to this server, where they are, and in the zone of which other one.
    here: Vec<(u16, Vec3, Option<u16>)>,
    /// As at the start, which every client has.
    start: Surroundings<G::State>,
    scene: Arc<BTreeMap<String, Body>>,
    surroundings: (u32, String, Vec<u8>),
    /// The tick after which the clients were told something last.
    told_at: Option<u64>,
    /// The tick after which the game was looked at last.
    looked_at: Option<u64>,
    pub(super) zones: Zones,
    /// What was promised to some server.
    promised: BTreeSet<Number>,
    others: Vec<Other>,
    /// Those that say nothing.
    silent: Vec<u16>,
    heard: Heard,
    /// What other servers gave to this one in this tick.
    taken: BTreeSet<String>,
    /// Whether the rules are putting a player in the game, maybe in the zone of another server.
    is_placing: bool,
    /// When it played last.
    played_at: Duration,
}

/// What the server knows of one player.
#[derive(Default)]
struct Seat {
    /// When something was last heard; nothing while nobody has this place.
    heard_at: Option<Duration>,
    inputs: Inputs,
    /// The last that was known.
    place: Vec3,
    /// Whether the player is somewhere now.
    is_placed: bool,
    /// Whether what this player does counts here while they are nowhere.
    is_home: bool,
    /// Whether the client believes that they are in this zone.
    believes_home: bool,
    /// The last tick in which they were somewhere.
    placed_at: u64,
    /// The last tick in which something was known of what they do, or in which they were nowhere.
    known_at: u64,
    /// Another server in whose zone they are.
    at: Option<u16>,
    viewer: Viewer,
}

/// Another server that shares the world.
struct Other {
    viewer: Viewer,
    got: Got,
    unread: Vec<FromServer>,
    /// What it says that the players do.
    does: Tick,
    /// The players in its zone.
    living: BTreeSet<u16>,
    /// How many it says that they are.
    players: u16,
    /// When it was heard last, and the last tick that it had played.
    heard_at: Duration,
    tick: u64,
    /// The servers that it does not hear.
    silent: Vec<u16>,
    /// How many times this server took it for gone, and it this one.
    forgotten: u32,
    forgot: u32,
}

impl<'a, G: Game> ApartServer<'a, G> {
    /// Starts a game whose first tick is due `now`, without any player. Without a [`Game::SIGHT`] everybody is
    /// told everything.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, now: Duration) -> Self {
        Self::of_several(game, levels, now, vec![Vec3::ZERO], 0)
    }

    /// Starts the server `own` of those that share a world: each place is of the one whose site is the nearest.
    /// All of them start at the same time, and [`ApartServer::packets_for_servers`] goes from each to the others.
    pub fn of_several(
        game: &'a G,
        levels: impl Into<Levels<'a>>,
        now: Duration,
        sites: Vec<Vec3>,
        own: usize,
    ) -> Self {
        let levels = levels.into();
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        let game = Simulation::new(game, levels);
        let start = game.world().surroundings();
        let scene = levels.first.entities.iter().map(|it| (it.id.clone(), Body::from(it)));
        let scene: Arc<BTreeMap<_, _>> = Arc::new(scene.collect());
        let other = || Other {
            viewer: Viewer::default(),
            got: Got::default(),
            unread: Vec::new(),
            does: (0..G::PLAYERS).map(|_| None).collect(),
            living: BTreeSet::new(),
            players: 0,
            heard_at: now,
            tick: 0,
            silent: Vec::new(),
            forgotten: 0,
            forgot: 0,
        };
        let mut server = Self {
            controls: controls_of::<G>(),
            next: Next { tick: 0, due: micros(now), ticks_per_second: G::TICKS_PER_SECOND },
            seats: (0..G::PLAYERS).map(|_| Seat::default()).collect(),
            past: VecDeque::new(),
            records: Records::new(scene.clone(), sight),
            players: Cells::new(sight * LEAVES_AT),
            living: Vec::new(),
            here: Vec::new(),
            start,
            surroundings: (0, String::new(), Vec::new()),
            told_at: None,
            looked_at: None,
            others: sites.iter().map(|_| other()).collect(),
            silent: Vec::new(),
            heard: Heard::new(sites.len(), scene.clone()),
            scene,
            zones: Zones::new(sites, own),
            promised: BTreeSet::new(),
            taken: BTreeSet::new(),
            is_placing: false,
            played_at: now,
            game,
        };
        server.look();
        let zones = &server.zones;
        let far = |body: &Body| zones.far(own, body.position) - body.size.length() / 2.0;
        server.game.correct(0, |world| world.bodies.retain(|_, body| far(body) <= sight));
        server
    }

    /// The game as it is now.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.game
    }

    /// Ticks played.
    pub fn ticks(&self) -> u64 {
        self.next.tick
    }

    /// When the next tick is due.
    pub fn next_at(&self) -> Duration {
        Duration::from_micros(u64::try_from(self.next.due).unwrap_or_default())
    }

    /// Ticks in which nothing had arrived yet of what `player` did, since the first that arrived.
    pub fn late_ticks(&self, player: usize) -> u64 {
        self.seats.get(player).map_or(0, |seat| seat.inputs.late)
    }

    /// Whether this server decides what an entity is.
    pub fn decides(&self, id: &str) -> bool {
        self.records.has(id)
    }

    /// Whether `player` can go on where they were.
    pub(crate) fn remembers(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.heard_at.is_some())
    }

    /// Whether `player` has said that they have heard of the last tick.
    pub(crate) fn has_all(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.viewer.has == self.next.tick)
    }

    /// Plays the next tick `micros` later, or sooner when it is negative.
    pub(crate) fn nudge(&mut self, micros: i64) {
        self.next.due = self.next.due.saturating_add(micros);
    }

    /// Whether `player` is somewhere in the world, as far as this server knows.
    pub(crate) fn knows(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.is_placed || seat.at.is_some())
    }

    /// Whether `player` is in the zone of this server.
    pub(crate) fn has_in_zone(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.is_placed && seat.is_home)
    }

    /// Gives a place in the game to `player`, a number lower than [`Game::PLAYERS`]. They may come at any time.
    pub fn join(&mut self, player: usize, now: Duration) {
        self.leave(player);
        self.watch(player, now);
        if let Some(seat) = self.seats.get_mut(player) {
            seat.is_home = true;
        }
    }

    /// Takes a line from `player`, who joined in another server of this world and now sees the zone of this one.
    pub fn watch(&mut self, player: usize, now: Duration) {
        let inputs = Inputs::since(self.next.tick);
        if let Some(seat) = self.seats.get_mut(player) {
            // Where they are is not forgotten: they may come back over another line.
            let (is_home, placed_at) = (seat.is_home, self.next.tick);
            let (place, is_placed, at) = (seat.place, seat.is_placed, seat.at);
            let heard_at = Some(now);
            *seat = Seat {
                heard_at,
                inputs,
                place,
                is_placed,
                is_home,
                placed_at,
                at,
                ..Seat::default()
            };
        }
    }

    /// Takes `player` out of the game.
    pub fn leave(&mut self, player: usize) {
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat::default();
        }
    }

    /// Takes a packet that `player` sent. It must be known that it is of that player: nothing in it proves it.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(
        &mut self,
        player: usize,
        packet: &[u8],
        now: Duration,
    ) -> Result<(), BadPacket> {
        let told: FromClient = read(packet)?;
        let is_possible = told.holds.iter().all(|(_, held)| held.is_possible(&self.controls));
        let seat = self.seats.get_mut(player).filter(|seat| seat.heard_at.is_some());
        let seat = seat.ok_or(BadPacket)?;
        if !is_possible || told.got.last > seat.viewer.number {
            return Err(BadPacket);
        }
        seat.heard_at = Some(now);
        seat.viewer.note(told.got);
        seat.believes_home = told.is_home;
        let past = &self.past;
        seat.inputs.receive((told.first, told.holds), self.next, now, |ago| {
            let place = past.len().checked_sub(usize::try_from(ago).ok()?)?;
            past.get(place)?.get(player)?.as_ref()
        });
        Ok(())
    }

    /// Takes a packet of [`ApartServer::packets_for_servers`] that the server `from` sent.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive_from(&mut self, from: usize, packet: &[u8]) -> Result<(), BadPacket> {
        let (got, share, told): (Got, Share, FromServer) = read(packet)?;
        let other = self.others.get_mut(from).filter(|_| from != self.zones.own);
        let other = other.ok_or(BadPacket)?;
        if got.last > other.viewer.number
            || !share.grown.is_finite()
            || !told.is_possible(G::PLAYERS, &self.controls)
        {
            return Err(BadPacket);
        }
        other.viewer.note(got);
        if other.got.take(told.head.number) {
            other.unread.push(told);
            other.players = share.players;
            other.silent = share.silent;
            if share.forgot != other.forgot {
                other.forgot = share.forgot;
                other.viewer.begin_again();
            }
            self.zones.grow(from, share.grown);
        }
        Ok(())
    }

    /// Plays the tick that is due, with what has arrived until `now`.
    pub fn play(&mut self, now: Duration) {
        let tick = self.next.tick;
        let is_one_of_several = self.others.len() > 1;
        // What was said while this server could not listen has not been heard yet.
        let was_away = now.saturating_sub(self.played_at) > GONE.div_f32(2.0);
        self.played_at = now;
        if is_one_of_several {
            if was_away {
                self.others.iter_mut().for_each(|other| other.heard_at = now);
            }
            self.hear(now);
            self.look_for_gone(now);
            self.balance();
            self.look_for_players();
        }
        let others = &self.others;
        self.is_placing = false;
        let is_placing = &mut self.is_placing;
        let grace = ticks_in(BELIEVED, G::TICKS_PER_SECOND);
        let take = |(player, seat): (usize, &mut Seat)| {
            let is_silent = seat.heard_at.is_none_or(|at| now.saturating_sub(at) > LONGEST_SILENCE);
            let own = if is_silent {
                seat.inputs.rest(tick);
                None
            } else {
                Some(seat.inputs.take(tick))
            };
            if !is_one_of_several {
                return own;
            }
            if !seat.is_placed {
                seat.known_at = tick;
                // Only one server puts them in the game.
                let own = own.filter(|_| seat.is_home);
                *is_placing |= own.is_some();
                return own;
            }
            let told = || others.iter().find_map(|other| other.does.get(player)?.clone());
            let known = if seat.inputs.has_begun { own.or_else(told) } else { told().or(own) };
            if known.is_some() {
                seat.known_at = tick;
            }
            // Who has just come from another server is not out of the game because it has not yet said what they do.
            let is_new = tick.saturating_sub(seat.known_at) < grace;
            known.or_else(|| is_new.then(Held::default))
        };
        let done: Tick = self.seats.iter_mut().enumerate().map(take).collect();
        self.game.step(&input_of(&done, &self.controls));
        self.past.push_back(done);
        if self.past.len() as u64 > ticks_in(REMEMBERED, G::TICKS_PER_SECOND) {
            self.past.pop_front();
        }
        self.next.tick = tick.saturating_add(1);
        let length = begins_at(self.next.tick, G::TICKS_PER_SECOND)
            .saturating_sub(begins_at(tick, G::TICKS_PER_SECOND));
        self.next.due = self.next.due.saturating_add(length);
    }

    /// Takes its part of the zone of a server that neither this one nor those that it hears have heard for a while. If
    /// it was not gone, it is heard again, and of what two have only one keeps it.
    fn look_for_gone(&mut self, now: Duration) {
        let own = self.zones.own;
        let is_silent = |other: &Other| now.saturating_sub(other.heard_at) > GONE;
        let silent = (0..self.others.len()).filter(|it| *it != own);
        let silent: Vec<usize> =
            silent.filter(|it| self.others.get(*it).is_some_and(is_silent)).collect();
        for zone in &silent {
            let knows = |(it, other): (usize, &Other)| {
                let number = u16::try_from(*zone).unwrap_or(u16::MAX);
                it == own || is_silent(other) || other.silent.contains(&number)
            };
            if !self.zones.is_gone(*zone) && self.others.iter().enumerate().all(knows) {
                self.take_over(*zone);
            }
        }
        self.silent = silent.into_iter().filter_map(|it| u16::try_from(it).ok()).collect();
    }

    fn take_over(&mut self, zone: usize) {
        self.zones.end(zone);
        let Some(other) = self.others.get_mut(zone) else { return };
        other.living.clear();
        other.players = 0;
        other.does.iter_mut().for_each(|does| *does = None);
        other.forgotten = other.forgotten.saturating_add(1);
        let left = self.heard.inherit(zone, (other.tick, G::TICK_SECONDS));
        let (zones, tick) = (&self.zones, self.next.tick);
        let is_own = |body: &Body| zones.holds(body.position);
        let taken = &mut self.taken;
        self.game.correct(tick, |world| {
            for (id, body) in left {
                match body {
                    Some(body) if is_own(&body) => {
                        // What was near went on here, with the rules.
                        world.bodies.entry(id.clone()).or_insert(body);
                        taken.insert(id);
                    }
                    Some(_) => {}
                    None => drop(world.bodies.remove(&id)),
                }
            }
        });
        // Also what the rules took from there since that server was heard.
        let bodies = &self.game.world().bodies;
        let gone = self.scene.iter().filter(|(id, body)| {
            is_scenery(body) && zones.holds(body.position) && !bodies.contains_key(*id)
        });
        let gone = gone.filter(|(id, _)| !self.heard.has(id));
        gone.for_each(|(id, _)| self.records.take_gone(id));
        // Their clients need a moment to find this server.
        let patience = tick
            .saturating_add(ticks_in(SILENCE_OF_A_SERVER.saturating_mul(2), G::TICKS_PER_SECOND));
        for (player, seat) in self.seats.iter_mut().enumerate() {
            if self.game.rules().place_of(self.game.world(), player).is_some() {
                seat.known_at = seat.known_at.max(patience);
            }
        }
    }

    /// Moves the borders of its zone so that no server has many more players than the others.
    fn balance(&mut self) {
        let mut players: Vec<f32> = self.others.iter().map(|it| f32::from(it.players)).collect();
        let own = players.get_mut(self.zones.own);
        own.into_iter().for_each(|it| *it = self.living.len() as f32);
        self.zones.balance(&players, G::TICK_SECONDS);
    }

    /// Takes what the other servers said of what is theirs.
    fn hear(&mut self, now: Duration) {
        let tick = self.next.tick;
        let mut given = Vec::new();
        for (from, other) in self.others.iter_mut().enumerate() {
            self.records.hand(&std::mem::take(&mut other.viewer.given));
            for told in std::mem::take(&mut other.unread) {
                (other.heard_at, other.tick) = (now, other.tick.max(told.head.tick));
                let late = (tick as f32 - told.head.tick as f32) * G::TICK_SECONDS;
                for news in told.news {
                    match news {
                        News::Does(player, held) => {
                            let does = other.does.get_mut(usize::from(player));
                            does.into_iter().for_each(|it| it.clone_from(&held));
                            continue;
                        }
                        News::Lives(player, true) => drop(other.living.insert(player)),
                        News::Lives(player, false) => drop(other.living.remove(&player)),
                        _ => {}
                    }
                    match self.heard.take(from, news, told.head.origin, late) {
                        Heeded::Nothing => {}
                        // Two of them had it, for instance because their rules made it at once at the border.
                        Heeded::Has(id) => {
                            let own = self.records.get(&id).filter(|_| self.records.has(&id));
                            let Some((number, is_scenery)) =
                                own.map(|own| (own.number, own.is_scenery))
                            else {
                                continue;
                            };
                            // What is as in the scene gives way to what changed.
                            if is_scenery || from < self.zones.own || other.viewer.may_take(number)
                            {
                                self.records.let_go(id);
                            }
                        }
                        Heeded::Yours(id, body) => {
                            given.push((id.clone(), body));
                            self.taken.insert(id);
                        }
                    }
                }
            }
        }
        let (records, heard, taken) = (&self.records, &mut self.heard, &self.taken);
        let (zones, rate) = (&self.zones, G::TICKS_PER_SECOND);
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        let mut gone = Vec::new();
        self.game.correct(tick, |world| {
            for (id, body) in given.into_iter().filter(|(id, _)| !records.has(id)) {
                match body {
                    Some(body) => drop(world.bodies.insert(id, *body)),
                    None => {
                        world.bodies.remove(&id);
                        gone.push(id);
                    }
                }
            }
            let mine = |id: &str| records.has(id) || taken.contains(id);
            let far = |body: &Body| zones.far(zones.own, body.position);
            heard.put(world, (tick, rate), mine, (far, sight * LEAVES_AT));
        });
        gone.iter().for_each(|id| self.records.take_gone(id));
    }

    /// Whether the clients are told something now: also again, when there are no more ticks.
    fn tells(&self) -> bool {
        self.told_at == Some(self.next.tick)
            || self.next.tick.is_multiple_of(G::TICKS_PER_SECOND.div_ceil(TELLS).into())
    }

    fn look_for_players(&mut self) {
        let (world, rules) = (self.game.world(), self.game.rules());
        let is_one_of_several = self.others.len() > 1;
        let tick = self.next.tick;
        let lost = ticks_in(BELIEVED, G::TICKS_PER_SECOND).saturating_mul(2);
        for (player, seat) in self.seats.iter_mut().enumerate() {
            if seat.heard_at.is_none() && !is_one_of_several {
                continue;
            }
            let place = rules.place_of(world, player);
            seat.is_placed = place.is_some();
            if let Some(place) = place {
                seat.placed_at = tick;
                seat.place = place;
                seat.is_home = self.zones.home(place) == self.zones.own;
            }
            let number = u16::try_from(player).unwrap_or(u16::MAX);
            let at = self.others.iter().position(|other| other.living.contains(&number));
            seat.at = at.and_then(|at| u16::try_from(at).ok());
            if seat.at.is_some() {
                seat.placed_at = tick;
                seat.is_home &= seat.is_placed;
            }
            // Something was lost on the way from one server to another.
            seat.is_home |= seat.believes_home && tick.saturating_sub(seat.placed_at) > lost;
        }
    }

    /// Notes how the game is now, once after each tick.
    fn look(&mut self) {
        if self.looked_at.replace(self.next.tick) == Some(self.next.tick) {
            return;
        }
        let (zones, heard, scene, taken) = (&self.zones, &self.heard, &self.scene, &self.taken);
        let is_placing = self.is_placing;
        let is_ours = |id: &str, body: &Body| {
            if taken.contains(id) {
                return true;
            }
            match scene.get(id) {
                _ if heard.has(id) => false,
                Some(start) if is_scenery(start) => zones.home(start.position) == zones.own,
                Some(_) => zones.home(body.position) == zones.own,
                // Near the border it is better that two have it for a moment than that nobody has.
                None => is_placing || zones.holds(body.position),
            }
        };
        self.records.look(&self.game.world().bodies, is_ours, |place| zones.holds(place));
        self.taken.clear();
        self.look_for_players();
        let is_told = |seat: &Seat| {
            // Who goes from one zone to another is told of by both for a moment.
            seat.is_placed && self.zones.far(self.zones.own, seat.place) <= HOLDS * 2.0
        };
        let here = self.seats.iter().enumerate().filter(|(_, seat)| is_told(seat));
        let here = here.filter_map(|(it, seat)| Some((u16::try_from(it).ok()?, seat.place, 0.0)));
        self.players.fill(here);
        self.living.clear();
        let living = (0_u16..).zip(&self.seats).filter(|(_, seat)| seat.is_placed && seat.is_home);
        self.here.clear();
        let here = (0_u16..)
            .zip(&self.seats)
            .filter(|(_, seat)| seat.inputs.has_begun && (seat.is_placed || seat.at.is_some()));
        self.here.extend(here.map(|(player, seat)| (player, seat.place, seat.at)));
        self.living.extend(living.map(|(player, _)| player));
        let now = only_changes(&self.start, &self.game.world().surroundings()).to_string();
        let (version, before, _) = &self.surroundings;
        if *version == 0 || *before != now {
            self.surroundings = (version.saturating_add(1), now.clone(), pack(&now));
        }
    }

    fn now(&self) -> Now<'_> {
        let (version, _, surroundings) = &self.surroundings;
        Now {
            tick: self.next.tick,
            tick_seconds: G::TICK_SECONDS,
            sight: G::SIGHT.unwrap_or(f32::INFINITY),
            records: &self.records,
            players: &self.players,
            done: self.past.back(),
            surroundings: (*version, surroundings),
            zones: &self.zones,
            promised: &self.promised,
            living: &self.living,
            here: &self.here,
        }
    }

    /// What to send now to each of the other servers of this world: once after each tick.
    pub fn packets_for_servers(&mut self) -> Vec<(usize, Vec<Vec<u8>>)> {
        self.look();
        self.promised.clear();
        let promised = self.others.iter().flat_map(|other| &other.viewer.promised);
        self.promised.extend(promised);
        let mut others = std::mem::take(&mut self.others);
        let now = self.now();
        let players = u16::try_from(self.living.len()).unwrap_or(u16::MAX);
        let share = Share {
            grown: self.zones.grown(self.zones.own),
            players,
            silent: self.silent.clone(),
            forgot: 0,
        };
        let to = others.iter_mut().enumerate().filter(|(to, _)| *to != self.zones.own);
        let to: Vec<Mutex<(usize, &mut Other)>> = to.map(Mutex::new).collect();
        let told = in_parallel(&to, |to| {
            let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
            let (zone, other) = &mut *to;
            let got = write(&other.got);
            let share = write(&Share { forgot: other.forgotten, ..share.clone() });
            let told = now.tell(&mut other.viewer, View::Zone(*zone), None, None, FOR_SERVER);
            (*zone, told.into_iter().map(|packet| [&*got, &*share, &*packet].concat()).collect())
        });
        drop(to);
        self.others = others;
        told
    }

    /// What to send now and to whom: once after each tick, and now and then when there are no more. It may be
    /// nothing.
    pub fn packets(&mut self, now: Duration) -> Vec<(usize, Vec<Vec<u8>>)> {
        let tells = self.tells();
        // The next time, if no tick was played, somebody may not have heard of the last one.
        self.told_at = Some(self.next.tick);
        if !tells {
            return Vec::new();
        }
        self.look();
        let mut seats = std::mem::take(&mut self.seats);
        let after = self.now();
        // Who comes back is told all that was lost.
        let is_there = |heard_at| now.saturating_sub(heard_at) <= LONGEST_SILENCE;
        let here = seats.iter_mut().enumerate();
        let here = here.filter(|(_, seat)| seat.heard_at.is_some_and(is_there));
        // Some seats together are worth a visit of another core.
        let mut groups: Vec<Mutex<Vec<(usize, &mut Seat)>>> = Vec::new();
        for (place, seat) in here.enumerate() {
            if place.is_multiple_of(TOGETHER) {
                groups.push(Mutex::default());
            }
            if let Some(group) = groups.last_mut().and_then(|group| group.get_mut().ok()) {
                group.push(seat);
            }
        }
        let told = in_parallel(&groups, |group| {
            let mut group = group.lock().unwrap_or_else(PoisonError::into_inner);
            let told = group.iter_mut().map(|(player, seat)| {
                let (view, arrival) = (View::Point(seat.place), seat.inputs.arrival.take());
                let told = after.tell(
                    &mut seat.viewer,
                    view,
                    Some((*player, seat.at)),
                    arrival,
                    FOR_CLIENT,
                );
                (*player, told)
            });
            told.collect::<Vec<_>>()
        });
        drop(groups);
        self.seats = seats;
        told.into_iter().flatten().collect()
    }
}
