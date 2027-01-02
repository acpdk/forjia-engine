use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use forja_core::Vec3;

use crate::apart::messages::{Got, Head, News, Number, SURROUNDINGS};
use crate::apart::motion::Motion;
use crate::apart::records::{Cells, Record, Records};
use crate::apart::zones::{View, Zones};
use crate::apart::{FAR, LEAVES_AT, allowed_error};
use crate::held::{Held, Tick};
use crate::messages::{MAX_PACKET_BYTES, write};

/// With what goes besides, two parts fit in a packet.
const PART_BYTES: usize = 480;
/// What goes in a packet besides the news.
const HEAD_BYTES: usize = 56;
/// Seconds after which the place of what moves, or of what does not, is told again anyway.
const AGAIN: [f32; 2] = [1.0, 8.0];

/// What somebody who is told of things has: the client of a player, or another server.
#[derive(Default)]
pub(super) struct Viewer {
    known: BTreeMap<Number, Known>,
    /// What it was told that the players near it do, and in which packet.
    others: BTreeMap<u16, (Option<Held>, u32)>,
    /// The players of whom it was told that they are in the zone of this server, or no more, and in which packet.
    lives: BTreeMap<u16, (bool, u32)>,
    /// How much it was told that each zone has grown, and in which packet.
    grown: BTreeMap<u16, (f32, u32)>,
    /// The last tick of which it has heard.
    pub(super) has: u64,
    /// Number of the last packet.
    pub(super) number: u32,
    /// What was in each packet of which nothing is known yet.
    flying: VecDeque<(u32, u64, Vec<Sent>)>,
    /// Bytes that it may still get.
    budget: usize,
    /// What it knows that is of it now.
    pub(super) given: BTreeSet<Number>,
    /// What it was told that is of it, as far as is known.
    pub(super) promised: BTreeSet<Number>,
}

/// What one client has of one thing.
#[derive(Default)]
struct Known {
    version: u32,
    parts: Vec<Part>,
    /// How it was told that it moves, in which tick and in which packet.
    motion: Option<(Motion, u64, u32)>,
    /// The last tick in which it was near.
    near_at: u64,
    /// Whether it must go, and the packet that says so.
    goes: Option<u32>,
    /// Whether it goes because another server tells of it.
    goes_on: bool,
    /// The last version that it has whole.
    whole: u32,
    /// The version from which on it was told that it is of it, and the packet that says so until it arrives.
    yours: Option<(u32, Option<u32>)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Missing,
    Flying(u32),
    There,
}

enum Sent {
    Moves(Number),
    Is { number: Number, version: u32, place: u16, is_all: bool },
    Gone(Number),
    Yours(Number),
    Does(u16),
    Lives(u16),
    At,
    Grown(u16),
}

/// What may be told to the clients after a tick.
pub(super) struct Now<'a> {
    pub(super) tick: u64,
    pub(super) tick_seconds: f32,
    pub(super) sight: f32,
    pub(super) records: &'a Records,
    /// Where the players of whom this server tells are.
    pub(super) players: &'a Cells<u16>,
    /// What everybody did.
    pub(super) done: Option<&'a Tick>,
    pub(super) surroundings: (u32, &'a [u8]),
    pub(super) zones: &'a Zones,
    /// What was promised to some server. No other one gets it.
    pub(super) promised: &'a BTreeSet<Number>,
    /// Players in the zone of this server, in order.
    pub(super) living: &'a [u16],
    /// Players who have a line to this server, where they are, and in the zone of which other one.
    pub(super) here: &'a [(u16, Vec3, Option<u16>)],
}

/// How much somebody may be told.
#[derive(Clone, Copy)]
pub(super) struct Room {
    /// Bytes each time.
    pub(super) bytes: usize,
    /// Packets at once, for who has just come.
    pub(super) packets: usize,
}

impl Now<'_> {
    /// The packets for who looks from `view`: the client of `player`, whose packets had this `arrival`, or another
    /// server.
    pub(super) fn tell(
        &self,
        viewer: &mut Viewer,
        view: View,
        player: Option<(usize, Option<u16>)>,
        arrival: Option<(u64, i64)>,
        room: Room,
    ) -> Vec<Vec<u8>> {
        let most = MAX_PACKET_BYTES.saturating_mul(room.packets);
        viewer.budget = viewer.budget.saturating_add(room.bytes).min(most);
        let mut news = self.what_others_do(player.map(|(player, _)| player), view, viewer);
        if player.is_none() {
            news.extend(self.who_lives_here(viewer));
        }
        if let Some((_, at)) = player {
            news.extend(at.map(|server| (1.0, News::At(server))));
            for (number, zone) in (0..u16::MAX).zip(0..self.zones.count()) {
                let told = viewer.grown.get(&number).map(|(told, _)| *told);
                let is_one = self.zones.count() == 1;
                if !is_one && told.is_none_or(|told| self.zones.is_wrong(zone, told)) {
                    news.push((1.0, News::Grown(number, self.zones.grown(zone))));
                }
            }
            let (version, bytes) = self.surroundings;
            let known = viewer.known.entry(SURROUNDINGS).or_default();
            known.tell_parts(version, bytes, |place, part| {
                news.push((1.0, part_of(SURROUNDINGS, version, place, bytes, part)));
            });
        }
        for (record, far, is_heir) in self.near(view) {
            let number = record.number;
            let known = match viewer.known.entry(number) {
                Entry::Occupied(known) => known.into_mut(),
                // Who has scenery from before must know it at once.
                Entry::Vacant(known) if far <= self.sight || record.was_scenery || is_heir => {
                    known.insert(Known::default())
                }
                Entry::Vacant(_) => continue,
            };
            if known.goes.is_some() {
                continue;
            }
            known.near_at = self.tick;
            if known.lacks(record.version) {
                let bytes = self.records.told(record);
                known.tell_parts(record.version, bytes, |place, part| {
                    let part = part_of(number, record.version, place, bytes, part);
                    news.push((10.0 / (far + FAR), part));
                });
            }
            if let Some(urgency) = known.urgency(record, far, (self.tick, self.tick_seconds)) {
                news.push((urgency, News::Moves(number, record.motion)));
            }
            if let View::Zone(zone) = view
                && !self.promised.contains(&number)
                && !self.zones.holds(record.place())
                && self.zones.home(record.place()) == zone
            {
                news.push((f32::MAX, News::Yours(number, record.version, record.motion)));
            }
        }
        for (number, known) in viewer.known.iter_mut().filter(|(it, _)| **it != SURROUNDINGS) {
            if known.near_at != self.tick {
                known.goes_on |= self.records.was_handed(*number);
                if known.goes.unwrap_or_default() == 0 {
                    news.push((0.05, News::Gone(*number, known.goes_on)));
                }
                known.goes.get_or_insert(0);
            }
        }
        // What is equally urgent goes in the order of the numbers.
        news.sort_by(|(one, _), (other, _)| other.total_cmp(one));
        let origin = match view {
            View::Point(place) => place,
            View::Zone(zone) => self.zones.site(zone),
        };
        let head =
            Head { number: 0, tick: self.tick, arrival, origin: Motion::at(origin).origin() };
        viewer.pack(news.into_iter().map(|(_, news)| news), head)
    }

    /// What may be told to who looks from `view`, how far it is, and whether it is of that server if this one ends.
    fn near(&self, view: View) -> Box<dyn Iterator<Item = (&Record, f32, bool)> + '_> {
        match view {
            View::Point(place) => {
                Box::new(self.records.near(place).map(|(record, far)| (record, far, false)))
            }
            View::Zone(zone) => {
                let far =
                    move |it: &Record| (self.zones.far(zone, it.place()) - it.reach()).max(0.0);
                // All that it would need to go on without this one.
                let is_heir = move |it: &Record| self.zones.heir(it.place()) == Some(zone);
                let all = self.records.all();
                let all = all.map(move |record| (record, far(record), is_heir(record)));
                Box::new(all.filter(|(_, far, is_heir)| *is_heir || *far <= self.sight * LEAVES_AT))
            }
        }
    }

    /// Which players are in the zone of this server, and another one does not know it.
    fn who_lives_here<'a>(&'a self, viewer: &'a Viewer) -> impl Iterator<Item = (f32, News)> + 'a {
        let knows = |it: &u16| viewer.lives.get(it).is_some_and(|(lives, _)| *lives);
        let new = self.living.iter().filter(move |it| !knows(it)).map(|it| (*it, true));
        let old = viewer
            .lives
            .iter()
            .filter(|(it, (lives, _))| *lives && self.living.binary_search(it).is_err());
        new.chain(old.map(|(it, _)| (*it, false))).map(|(it, lives)| (1.0, News::Lives(it, lives)))
    }

    /// What the players near there do and `viewer` does not know.
    fn what_others_do(
        &self,
        player: Option<usize>,
        view: View,
        viewer: &Viewer,
    ) -> Vec<(f32, News)> {
        let mut near: Vec<u16> = match view {
            View::Point(place) => self.players.around(place).map(|(other, _)| other).collect(),
            View::Zone(zone) => {
                let is_near = |place, at: Option<u16>| {
                    at.is_some_and(|at| usize::from(at) == zone)
                        || self.zones.far(zone, place) <= self.sight * LEAVES_AT
                };
                let here = self.here.iter().filter(|(_, place, at)| is_near(*place, *at));
                here.map(|(player, ..)| *player).collect()
            }
        };
        near.retain(|other| Some(usize::from(*other)) != player);
        near.sort_unstable();
        let mut news = Vec::new();
        for other in &near {
            let does = self.done.and_then(|done| done.get(usize::from(*other))?.clone());
            let known = viewer.others.get(other).map(|(known, _)| known);
            if known.unwrap_or(&None) != &does {
                news.push((0.8, News::Does(*other, does)));
            }
        }
        for (other, (known, _)) in &viewer.others {
            if known.is_some() && near.binary_search(other).is_err() {
                news.push((0.1, News::Does(*other, None)));
            }
        }
        news
    }
}

fn part_of(number: Number, version: u32, place: u16, bytes: &[u8], part: &[u8]) -> News {
    let of = u16::try_from(bytes.len().div_ceil(PART_BYTES)).unwrap_or(u16::MAX);
    News::Is { number, version, place, of, bytes: part.to_vec() }
}

impl Known {
    /// Whether some of what it is must be told.
    fn lacks(&self, version: u32) -> bool {
        self.version != version || self.parts.contains(&Part::Missing)
    }

    /// Gives to `tell` the parts of `bytes` that the client does not have.
    fn tell_parts(&mut self, version: u32, bytes: &[u8], mut tell: impl FnMut(u16, &[u8])) {
        let parts = bytes.chunks(PART_BYTES);
        if self.version != version {
            self.version = version;
            self.parts = vec![Part::Missing; parts.len()];
        }
        for ((place, part), known) in (0..u16::MAX).zip(parts).zip(&self.parts) {
            if *known == Part::Missing {
                tell(place, part);
            }
        }
    }

    /// How much the client needs to know how this moves; nothing when it can guess it.
    fn urgency(&self, record: &Record, far: f32, (tick, seconds): (u64, f32)) -> Option<f32> {
        let Some((told, told_at, _)) = self.motion else { return Some(10.0 / (far + FAR)) };
        let age = tick.saturating_sub(told_at) as f32 * seconds;
        let error = told.error(record.motion, if told.is_still() { 0.0 } else { age });
        // Where it stays is told to the last bit, and where it passes is not.
        let stays = !record.has_moved && told != record.motion;
        let [moving, still] = AGAIN;
        let again = if told.is_still() { still } else { moving };
        let is_due = error > allowed_error(far) || stays || age > again;
        // What waits for long passes before what is only a little wrong.
        is_due.then_some((error + age * 0.1) / (far + FAR))
    }
}

impl Viewer {
    /// Notes which packets arrived, and that the others are lost: the client takes none after a later one.
    pub(super) fn note(&mut self, got: Got) {
        while let Some((number, tick, sent)) = self.flying.pop_front_if(|it| it.0 <= got.last) {
            let arrived = got.has(number);
            if arrived {
                self.has = tick;
            }
            for sent in sent {
                self.settle(number, arrived, sent);
            }
        }
    }

    /// Who was told of things no longer has any.
    pub(super) fn begin_again(&mut self) {
        let flying = self.flying.drain(..).map(|(number, tick, _)| (number, tick, Vec::new()));
        *self = Self {
            has: self.has,
            number: self.number,
            flying: flying.collect(),
            budget: self.budget,
            ..Self::default()
        };
    }

    fn settle(&mut self, packet: u32, arrived: bool, sent: Sent) {
        match sent {
            Sent::Moves(number) => {
                if let Some(known) = self.known.get_mut(&number).filter(|_| !arrived) {
                    known.motion = known.motion.filter(|(.., told_in)| *told_in != packet);
                }
            }
            Sent::Is { number, version, place, is_all } => {
                let Some(known) = self.known.get_mut(&number) else { return };
                if known.version == version {
                    let part = known.parts.get_mut(usize::from(place));
                    if let Some(part) = part.filter(|part| **part == Part::Flying(packet)) {
                        *part = if arrived { Part::There } else { Part::Missing };
                    }
                }
                let is_whole = is_all
                    || known.version == version && known.parts.iter().all(|it| *it == Part::There);
                if arrived && is_whole {
                    known.whole = known.whole.max(version);
                    self.give(number);
                }
            }
            Sent::Yours(number) => {
                let Some(known) = self.known.get_mut(&number) else { return };
                known.yours = known.yours.filter(|_| arrived).map(|(version, _)| (version, None));
                if !arrived {
                    self.promised.remove(&number);
                }
                self.give(number);
                self.settle(packet, arrived, Sent::Moves(number));
            }
            Sent::Gone(number) if arrived => {
                self.known.remove(&number);
                self.promised.remove(&number);
            }
            Sent::Gone(number) => {
                if let Some(known) = self.known.get_mut(&number) {
                    known.goes = Some(0);
                }
            }
            Sent::At => {}
            Sent::Grown(zone) => {
                if let Some((_, told_in)) = self.grown.get(&zone)
                    && *told_in == packet
                    && !arrived
                {
                    // As far from anything as it can be, so it is told again.
                    self.grown.insert(zone, (f32::INFINITY, 0));
                }
            }
            Sent::Lives(player) => {
                if let Some((lives, told_in)) = self.lives.get_mut(&player)
                    && *told_in == packet
                    && !arrived
                {
                    *lives = !*lives;
                }
            }
            Sent::Does(other) => match self.others.get(&other) {
                // It no longer is near, and the client knows it.
                Some((None, told_in)) if arrived && *told_in == packet => {
                    self.others.remove(&other);
                }
                Some((_, told_in)) if !arrived && *told_in == packet => {
                    // Not as anything that it can do, so it is told again.
                    self.others.insert(other, (Some(Held::unknown()), 0));
                }
                _ => {}
            },
        }
    }

    /// Notes whether the other server has all that it needs to go on with this.
    fn give(&mut self, number: Number) {
        let known = self.known.get(&number);
        if let Some(Known { yours: Some((version, None)), whole, .. }) = known
            && whole >= version
        {
            self.given.insert(number);
        }
    }

    /// Whether it was told that this is of it.
    pub(super) fn may_take(&self, number: Number) -> bool {
        self.known.get(&number).is_some_and(|known| known.yours.is_some())
    }

    /// Writes as much as the client may get, from the first of `news`.
    fn pack(&mut self, news: impl Iterator<Item = News>, mut head: Head) -> Vec<Vec<u8>> {
        let (origin, tick) = (head.origin, head.tick);
        let mut packets = Vec::new();
        let (mut bytes, mut sent) = (Vec::new(), Vec::new());
        self.number = self.number.saturating_add(1);
        for mut news in news {
            if let News::Moves(_, motion) | News::Yours(.., motion) = &mut news {
                *motion = motion.seen_from(origin);
            }
            let more = write(&news);
            if bytes.len().saturating_add(more.len()) > MAX_PACKET_BYTES.saturating_sub(HEAD_BYTES)
            {
                packets.push(self.packet(&mut head, &mut bytes, &mut sent));
                if self.budget < MAX_PACKET_BYTES {
                    return packets;
                }
                self.number = self.number.saturating_add(1);
            }
            bytes.extend(more);
            sent.push(self.sent(&news, origin, tick));
        }
        // Who has nothing new still hears how early its packets arrive.
        packets.push(self.packet(&mut head, &mut bytes, &mut sent));
        packets
    }

    fn packet(&mut self, head: &mut Head, news: &mut Vec<u8>, sent: &mut Vec<Sent>) -> Vec<u8> {
        head.number = self.number;
        // As a list of them is written.
        let mut packet = write(&(&*head, sent.len()));
        packet.append(news);
        head.arrival = None;
        self.flying.push_back((self.number, head.tick, std::mem::take(sent)));
        self.budget = self.budget.saturating_sub(packet.len());
        packet
    }

    /// Notes that the next packet has `news`.
    fn sent(&mut self, news: &News, origin: [i32; 3], tick: u64) -> Sent {
        let packet = self.number;
        match news {
            News::Moves(number, motion) => {
                let known = self.known.entry(*number).or_default();
                known.motion = Some((motion.back_from(origin), tick, packet));
                Sent::Moves(*number)
            }
            News::Is { number, version, place, of, .. } => {
                let known = self.known.entry(*number).or_default();
                if let Some(part) = known.parts.get_mut(usize::from(*place)) {
                    *part = Part::Flying(packet);
                }
                let (number, version, place) = (*number, *version, *place);
                Sent::Is { number, version, place, is_all: *of == 1 }
            }
            News::Yours(number, version, motion) => {
                let known = self.known.entry(*number).or_default();
                known.motion = Some((motion.back_from(origin), tick, packet));
                known.yours = Some((*version, Some(packet)));
                self.promised.insert(*number);
                Sent::Yours(*number)
            }
            News::Gone(number, _) => {
                self.known.entry(*number).or_default().goes = Some(packet);
                Sent::Gone(*number)
            }
            News::At(_) => Sent::At,
            News::Grown(zone, grown) => {
                self.grown.insert(*zone, (*grown, packet));
                Sent::Grown(*zone)
            }
            News::Lives(player, lives) => {
                self.lives.insert(*player, (*lives, packet));
                Sent::Lives(*player)
            }
            News::Does(other, held) => {
                self.others.insert(*other, (held.clone(), packet));
                Sent::Does(*other)
            }
        }
    }
}
