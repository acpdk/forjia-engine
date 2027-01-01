use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use forja_core::{Body, Game, Levels, Simulation, Surroundings, Vec3, controls_of};
use forja_schema::{Controls, InputFrame};

use crate::apart::heard::{Heard, unpack, whole_of, with_changes};
use crate::apart::messages::{FromClient, FromServer, Got, News, SURROUNDINGS};
use crate::apart::motion::Motion;
use crate::apart::zones::Zones;
use crate::apart::{LEAVES_AT, SILENCE_OF_A_SERVER, distance, is_scenery};
use crate::clock::Clock;
use crate::easing::Easing;
use crate::held::{Held, Tick, runs};
use crate::messages::{BadPacket, MAX_PACKET_BYTES, read, write};
use crate::server::input_of;
use crate::{LONGEST_GUESS, ticks_in};

/// After a longer silence the game goes on from what the server says, without playing what was missed.
const LONGEST_GAP: Duration = Duration::from_secs(1);
/// Times each second that the scenery around the player is looked for.
const LOOKS: u32 = 4;

/// What is near one player of a game for many, a little ahead of the server, so that what this player does shows at
/// once and still arrives in time.
pub struct ApartClient<'a, G: Game> {
    player: usize,
    controls: Controls,
    /// What the server said, played with the same rules as far as it goes.
    sure: Simulation<'a, G>,
    sure_ticks: u64,
    /// `sure` and then `guesses`, played: what is seen.
    seen: Simulation<'a, G>,
    /// What this player did in each tick after `sure_ticks`.
    guesses: VecDeque<Held>,
    /// What each player near this one does.
    others: Tick,
    heard: Heard,
    /// As in the scene.
    scene: Arc<BTreeMap<String, Body>>,
    start: Surroundings<G::State>,
    surroundings: Surroundings<G::State>,
    /// From which server those are, and their version there.
    surrounded_by: Option<(usize, u32)>,
    zones: Zones,
    lines: BTreeMap<usize, Line>,
    looked_at: Option<u64>,
    unread: Vec<(usize, FromServer)>,
    clock: Option<Clock>,
    easing: Easing,
}

/// The line to one of the servers.
#[derive(Default)]
struct Line {
    got: Got,
    /// What no place has, as this server has it, and the parts of a later one.
    surroundings: Option<(u32, String)>,
    version: u32,
    parts: Vec<Option<Vec<u8>>>,
    /// What it says that the players do.
    does: BTreeMap<u16, Held>,
    /// When it said something last, or when it was looked at for the first time.
    heard_at: Option<Duration>,
}

impl<'a, G: Game> ApartClient<'a, G> {
    /// Joins as `player`, with the same rules and levels as the server.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, player: usize) -> Self {
        Self::of_several(game, levels, player, vec![Vec3::ZERO], 0)
    }

    /// Joins as `player` in the server `first` of those that share a world.
    pub fn of_several(
        game: &'a G,
        levels: impl Into<Levels<'a>>,
        player: usize,
        sites: Vec<Vec3>,
        first: usize,
    ) -> Self {
        let levels = levels.into();
        let sure = Simulation::empty(game, levels);
        let scene = levels.first.entities.iter().map(|it| (it.id.clone(), Body::from(it)));
        let scene: Arc<BTreeMap<_, _>> = Arc::new(scene.collect());
        let surroundings = sure.world().surroundings();
        Self {
            player,
            controls: controls_of::<G>(),
            seen: sure.fork(),
            sure,
            sure_ticks: 0,
            guesses: VecDeque::new(),
            others: (0..G::PLAYERS).map(|_| None).collect(),
            heard: Heard::new(sites.len(), scene.clone()),
            scene,
            start: surroundings.clone(),
            surroundings,
            surrounded_by: None,
            zones: Zones::new(sites, first),
            lines: [(first, Line::default())].into(),
            looked_at: None,
            unread: Vec::new(),
            clock: None,
            easing: Easing::default(),
        }
    }

    /// The number of the player.
    pub fn player(&self) -> usize {
        self.player
    }

    /// The game as the rules have it now; [`ApartClient::as_seen`] is the one to show.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.seen
    }

    /// Shows the game to `show` as this player sees it. What was guessed wrong goes to its place little by little.
    pub fn as_seen<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        let mut places = self.easing.places(&self.seen.world().bodies);
        self.seen.as_seen_with(self.player, &mut places, show)
    }

    /// Ticks played, those that are guessed included.
    pub fn ticks(&self) -> u64 {
        self.sure_ticks.saturating_add(self.guesses.len() as u64)
    }

    /// The last that the server said, as well as it is known here.
    pub(crate) fn sure(&self) -> &Simulation<'a, G> {
        &self.sure
    }

    /// Ticks played of which the server said something.
    pub fn sure_ticks(&self) -> u64 {
        self.sure_ticks
    }

    /// When the next tick is due; nothing until the server says something.
    pub fn next_at(&self) -> Option<Duration> {
        Some(self.clock.as_ref()?.next_at())
    }

    /// The servers to which this client needs a line: that of the player, and those whose zones are in sight.
    pub fn servers(&self) -> impl Iterator<Item = usize> {
        self.lines.keys().copied()
    }

    /// Looks for another server when the one of the player says nothing. Call it often.
    pub fn look_for_server(&mut self, now: Duration) {
        if self.zones.count() == 1 {
            return;
        }
        let own = self.zones.own;
        let Some(line) = self.lines.get_mut(&own) else { return };
        let heard_at = *line.heard_at.get_or_insert(now);
        if now.saturating_sub(heard_at) <= SILENCE_OF_A_SERVER {
            return;
        }
        self.zones.end(own);
        if (0..self.zones.count()).all(|zone| self.zones.is_gone(zone)) {
            // It is this computer that has no network. Whoever answers first says how it is.
            (0..self.zones.count()).for_each(|zone| self.zones.grow(zone, 0.0));
        }
        let place = self.sure.rules().place_of(self.sure.world(), self.player);
        self.zones.own = self.zones.home(place.unwrap_or(self.zones.site(own)));
        for line in self.lines.values_mut() {
            line.heard_at = None;
        }
        self.lines.entry(self.zones.own).or_default();
    }

    /// The line to `server` is a new one, and it tells everything again.
    pub(crate) fn reconnected(&mut self, server: usize) {
        if let Some(line) = self.lines.get_mut(&server) {
            *line = Line::default();
            self.heard.forget_all(server);
        }
    }

    /// Takes a packet of the only server.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        self.receive_from(0, packet, now)
    }

    /// Takes a packet of the server `from`.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive_from(
        &mut self,
        from: usize,
        packet: &[u8],
        now: Duration,
    ) -> Result<(), BadPacket> {
        let told: FromServer = read(packet)?;
        if !told.is_possible(G::PLAYERS, &self.controls) {
            return Err(BadPacket);
        }
        // Of a server that no longer is in sight nothing counts. And what comes after a later one is as if it were
        // lost: the server says it again.
        let Some(line) = self.lines.get_mut(&from) else { return Ok(()) };
        if !line.got.take(told.head.number) {
            return Ok(());
        }
        let clock = self.clock.get_or_insert_with(|| Clock::new(G::TICKS_PER_SECOND, now));
        if let Some(arrival) = told.head.arrival {
            clock.note_arrival(now, arrival);
        }
        line.heard_at = Some(now);
        self.unread.push((from, told));
        Ok(())
    }

    /// Plays the tick that is due with what the player holds. Call [`ApartClient::settle`] before, and read the
    /// devices between both: what they say is then as new as it can be. Returns false, and plays nothing, while
    /// nothing is heard of the server.
    pub fn play(&mut self, frame: &InputFrame) -> bool {
        let tick = self.ticks();
        let Some(clock) = &mut self.clock else { return false };
        if self.guesses.len() as u64 >= ticks_in(LONGEST_GUESS, G::TICKS_PER_SECOND) {
            clock.wait();
            return false;
        }
        clock.played(tick);
        let own = Held::of(frame, &self.controls);
        self.others.iter_mut().skip(self.player).take(1).for_each(|it| *it = Some(own.clone()));
        self.seen.step(&input_of(&self.others, &self.controls));
        self.easing.pass(&self.seen.world().bodies, G::TICK_SECONDS);
        self.guesses.push_back(own);
        true
    }

    /// What to send to the only server now: once after each tick.
    pub fn packet(&self) -> Vec<u8> {
        self.packet_for(0)
    }

    /// What to send now to one of [`ApartClient::servers`]: once after each tick.
    pub fn packet_for(&self, server: usize) -> Vec<u8> {
        let holds = runs(self.guesses.iter());
        let got = self.lines.get(&server).map(|line| line.got).unwrap_or_default();
        let is_home = server == self.zones.own;
        let mut message = FromClient { got, first: self.sure_ticks, holds, is_home };
        loop {
            let packet = write(&message);
            if packet.len() <= MAX_PACKET_BYTES || message.holds.len() <= 1 {
                return packet;
            }
            // What is newest is what the server still needs.
            let (count, _) = message.holds.remove(0);
            message.first = message.first.saturating_add(count.into());
        }
    }

    /// Takes what the server said, and plays again what comes after it. Returns how many ticks that was.
    pub fn settle(&mut self) -> usize {
        if self.unread.is_empty() {
            return 0;
        }
        let mut unread = std::mem::take(&mut self.unread);
        // In the order of each server.
        unread.sort_by_key(|(_, told)| told.head.tick);
        for told in unread.chunk_by(|(_, one), (_, other)| one.head.tick == other.head.tick) {
            for (from, told) in told {
                self.advance(told.head.tick);
                let late = self.sure_ticks.saturating_sub(told.head.tick) as f32 * G::TICK_SECONDS;
                for news in &told.news {
                    self.take(*from, news.clone(), told.head.origin, late);
                }
            }
            self.correct(told.first().map(|(_, told)| Motion::from(told.head.origin).place()));
        }
        let before = std::mem::replace(&mut self.seen, self.sure.fork());
        for own in &self.guesses {
            self.others.iter_mut().skip(self.player).take(1).for_each(|it| *it = Some(own.clone()));
            self.seen.step(&input_of(&self.others, &self.controls));
        }
        self.easing.correct(&before.world().bodies, &self.seen.world().bodies);
        self.guesses.len()
    }

    /// Plays what the server has played, as well as it is known here.
    fn advance(&mut self, tick: u64) {
        let missed = tick.saturating_sub(self.sure_ticks);
        if missed > ticks_in(LONGEST_GAP, G::TICKS_PER_SECOND) {
            let missed = usize::try_from(missed).unwrap_or(usize::MAX).min(self.guesses.len());
            self.guesses.drain(..missed);
        } else {
            for _ in 0..missed {
                let own = self.guesses.pop_front();
                if let Some(place) = self.others.get_mut(self.player) {
                    // Who played less than the server went on as they were.
                    *place = own.or(place.take());
                }
                self.sure.step(&input_of(&self.others, &self.controls));
            }
        }
        self.sure_ticks = tick;
    }

    fn take(&mut self, from: usize, news: News, origin: [i32; 3], seconds: f32) {
        let Some(line) = self.lines.get_mut(&from) else { return };
        match news {
            News::Is { number: SURROUNDINGS, version, place, of, bytes } => {
                let (last, parts) = (&mut line.version, &mut line.parts);
                let whole = whole_of(last, parts, (version, place, of), bytes);
                if let Some(text) = whole.and_then(|whole| unpack(&whole)) {
                    line.surroundings = Some((version, text));
                }
            }
            News::Does(player, Some(held)) => drop(line.does.insert(player, held)),
            News::Does(player, None) => drop(line.does.remove(&player)),
            News::At(server) if usize::from(server) < self.zones.count() => {
                let server = usize::from(server);
                self.lines.entry(server).or_default();
                if self.zones.is_gone(server) {
                    self.zones.grow(server, 0.0);
                }
                self.zones.own = server;
            }
            News::Grown(zone, grown) => self.zones.grow(zone.into(), grown),
            news => drop(self.heard.take(from, news, origin, seconds)),
        }
    }

    /// Makes `sure` as the servers said that it is, seen from the place of the player or from `origin`.
    fn correct(&mut self, origin: Option<Vec3>) {
        let tick = self.sure_ticks;
        let looks_for_scenery = self.looked_at.is_none_or(|at| {
            tick.saturating_sub(at) >= u64::from(G::TICKS_PER_SECOND.div_ceil(LOOKS))
        });
        let own = self.sure.rules().place_of(self.sure.world(), self.player);
        let place = own.or(origin).unwrap_or_default();
        self.see(own);
        for (player, does) in
            self.others.iter_mut().enumerate().filter(|(it, _)| *it != self.player)
        {
            let player = u16::try_from(player).unwrap_or(u16::MAX);
            *does = self.lines.values().find_map(|line| line.does.get(&player).cloned());
        }
        let home = self.lines.get(&self.zones.own).and_then(|line| line.surroundings.as_ref());
        if let Some((version, text)) = home
            && self.surrounded_by != Some((self.zones.own, *version))
        {
            self.surrounded_by = Some((self.zones.own, *version));
            if let Some(read) = with_changes(&self.start, text) {
                self.surroundings = read;
            }
        }
        let (heard, surroundings) = (&mut self.heard, self.surroundings.clone());
        self.sure.correct(tick, |world| {
            world.surround(surroundings);
            let far = |body: &Body| distance(body, place);
            heard.put(world, (tick, G::TICKS_PER_SECOND), |_| false, (far, f32::INFINITY));
        });
        if looks_for_scenery {
            self.looked_at = Some(tick);
            self.look(place);
        }
    }

    /// Notes which servers are in sight of who is at `place`. Who is nowhere goes on with the same ones.
    fn see(&mut self, place: Option<Vec3>) {
        let Some(place) = place else { return };
        self.zones.own = self.zones.home(place);
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        for zone in 0..self.zones.count() {
            let far = self.zones.far(zone, place);
            // Before anything there is in sight, so that it is known in time.
            if far <= sight * LEAVES_AT {
                self.lines.entry(zone).or_default();
            } else if far > sight * LEAVES_AT * LEAVES_AT && self.lines.remove(&zone).is_some() {
                self.heard.forget_all(zone);
            }
        }
    }

    /// Takes from the scene what stands around `place` and the server has nothing to say of.
    fn look(&mut self, place: Vec3) {
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        let (heard, scenery) = (&self.heard, &self.scene);
        self.sure.correct(self.sure_ticks, |world| {
            let scenery = scenery.iter().filter(|(id, body)| is_scenery(body) && !heard.has(id));
            for (id, body) in scenery {
                let far = distance(body, place);
                if far > sight * LEAVES_AT {
                    world.bodies.remove(id);
                } else if far <= sight && !world.bodies.contains_key(id) {
                    world.bodies.insert(id.clone(), body.clone());
                }
            }
        });
    }
}
