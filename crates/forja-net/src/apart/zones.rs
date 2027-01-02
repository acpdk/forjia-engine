use forja_core::Vec3;

/// What is this far outside of the zone of its server goes to the other one, in metres. What comes and goes along a
/// border does not change hands each time.
pub(super) const HOLDS: f32 = 1.0;

/// The fastest that a border moves for one server, in metres each second: slower than what makes two servers that hear
/// each other late give something back and forth.
const FASTEST: f32 = 4.0;
/// A server with this share more or less than the others is well as it is.
const EVEN: f32 = 0.1;
/// With fewer players than this for each server, nothing is gained by sharing them out.
const FEW: f32 = 8.0;
/// How wrong a client may have a border, in metres.
const BORDER_ERROR: f32 = 0.5;

/// How the world is shared out: each place belongs to the server whose site is the nearest, less how much its zone has
/// grown.
///
/// Every server changes only how much its own has grown, so that nobody has to agree on anything: the others hear it a
/// moment later, and until then the border is where it was some centimetres ago.
#[derive(Clone, Debug, Default)]
pub(super) struct Zones {
    sites: Vec<Vec3>,
    /// How far each has pushed its nearest border, in metres, and the farther ones less.
    grown: Vec<f32>,
    /// From each site to the nearest other.
    apart: Vec<f32>,
    /// The one of this server.
    pub(super) own: usize,
}

impl Zones {
    pub(super) fn new(sites: Vec<Vec3>, own: usize) -> Self {
        let apart = |site: &Vec3| {
            let others = sites.iter().filter(|other| *other != site);
            let nearest = others.map(|other| other.distance(*site)).reduce(f32::min);
            nearest.unwrap_or_default()
        };
        let apart = sites.iter().map(apart).collect();
        Self { grown: vec![0.0; sites.len()], apart, sites, own }
    }

    /// Shares out the places of a zone whose server is gone among the others.
    pub(super) fn end(&mut self, zone: usize) {
        self.grow(zone, f32::NEG_INFINITY);
    }

    pub(super) fn is_gone(&self, zone: usize) -> bool {
        self.grown(zone) == f32::NEG_INFINITY
    }

    /// The server to which a `place` of this one goes if this one ends.
    pub(super) fn heir(&self, place: Vec3) -> Option<usize> {
        self.nearest(place, |zone| zone != self.own)
    }

    pub(super) fn count(&self) -> usize {
        self.sites.len()
    }

    /// The place that a zone is around.
    pub(super) fn site(&self, zone: usize) -> Vec3 {
        self.sites.get(zone).copied().unwrap_or_default()
    }

    /// How much a zone has grown.
    pub(super) fn grown(&self, zone: usize) -> f32 {
        self.grown.get(zone).copied().unwrap_or_default()
    }

    /// Notes how much a zone has grown.
    pub(super) fn grow(&mut self, zone: usize, grown: f32) {
        self.grown.get_mut(zone).into_iter().for_each(|it| *it = grown);
    }

    /// Whether who was told that a zone has grown `told` must hear how much it is now.
    pub(super) fn is_wrong(&self, zone: usize, told: f32) -> bool {
        (self.grown(zone) - told).abs() > BORDER_ERROR
    }

    /// Takes places from who has more players than the others, or gives some of this zone, for `seconds`. `players` are
    /// those in each zone.
    ///
    /// Whatever the places of the players are, there is a growth for each zone that shares them out evenly, and this
    /// goes towards it.
    pub(super) fn balance(&mut self, players: &[f32], seconds: f32) {
        let there = (0..self.count()).filter(|zone| !self.is_gone(*zone)).count();
        let even = players.iter().sum::<f32>() / there.max(1) as f32;
        let own = players.get(self.own).copied().unwrap_or_default();
        let grown = self.grown(self.own);
        let speed = if even < FEW {
            // Back to where it was, without going past it.
            -grown / seconds
        } else {
            let lacks = 1.0 - own / even;
            if lacks.abs() > EVEN { lacks * FASTEST } else { 0.0 }
        };
        self.grow(self.own, grown + speed.clamp(-FASTEST, FASTEST) * seconds);
    }

    /// The square of the distance from `place` to a site, less what its zone has grown.
    fn square(&self, zone: usize, place: Vec3) -> f32 {
        let apart = self.apart.get(zone).copied().unwrap_or_default();
        self.site(zone).distance_squared(place) - 2.0 * apart * self.grown(zone)
    }

    /// The server to which `place` belongs.
    pub(super) fn home(&self, place: Vec3) -> usize {
        self.nearest(place, |_| true).unwrap_or_default()
    }

    fn nearest(&self, place: Vec3, is_one: impl Fn(usize) -> bool) -> Option<usize> {
        let far = |zone: &usize| self.square(*zone, place);
        let zones = (0..self.count()).filter(|zone| is_one(*zone) && !self.is_gone(*zone));
        zones.min_by(|one, other| far(one).total_cmp(&far(other)))
    }

    /// How far `place` is from a zone, or a little less; nothing when it is inside.
    pub(super) fn far(&self, zone: usize, place: Vec3) -> f32 {
        if self.is_gone(zone) {
            return f32::INFINITY;
        }
        let (site, own) = (self.site(zone), self.square(zone, place));
        let others = self.sites.iter().enumerate();
        let others = others.filter(|(it, other)| **other != site && !self.is_gone(*it));
        // To the plane between both zones, which neither crosses.
        let past = others
            .map(|(it, other)| (own - self.square(it, place)) / (2.0 * site.distance(*other)));
        past.fold(0.0, f32::max)
    }

    /// Whether `place` is not so far outside of the zone of this server that it must go to another.
    pub(super) fn holds(&self, place: Vec3) -> bool {
        self.far(self.own, place) <= HOLDS
    }
}

/// From where things are looked at.
#[derive(Clone, Copy)]
pub(super) enum View {
    Point(Vec3),
    /// Anywhere in the zone of a server.
    Zone(usize),
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use forja_core::Quat;

    use super::*;

    #[test]
    fn a_place_belongs_to_the_nearest_site_and_is_never_nearer_to_a_zone_than_it_is_told() {
        let sites = [[0.0, 0.0], [100.0, 0.0], [0.0, 60.0], [90.0, 70.0]];
        let sites: Vec<Vec3> = sites.map(|[x, z]| Vec3::new(x, 0.0, z)).into();
        let mut zones = Zones::new(sites, 0);
        let places: Vec<Vec3> = (0..900)
            .map(|it| Vec3::new((it % 30) as f32 * 6.0 - 40.0, 0.0, (it / 30) as f32 * 6.0 - 40.0))
            .collect();
        for grown in [0.0, 12.0] {
            zones.grow(1, grown);
            for place in &places {
                let home = zones.home(*place);
                for zone in 0..4 {
                    let far = zones.far(zone, *place);
                    let is_right = (far == 0.0) == (zone == home) || far < 0.001;
                    assert!(is_right, "{place} in {zone}: {far}");
                    let inside = places.iter().filter(|it| zones.home(**it) == zone);
                    let near = inside.map(|it| it.distance(*place)).fold(f32::INFINITY, f32::min);
                    assert!(far <= near + 0.001, "{place} is {near} from {zone}, not {far}");
                }
            }
        }
        zones.grow(1, 0.0);
        assert!(zones.holds(Vec3::X * 50.9) && !zones.holds(Vec3::X * 51.1));
        assert_eq!(Zones::default().home(Vec3::X), 0);
        assert!(Zones::default().holds(Vec3::X * 1e6));
    }

    /// Every server with its own idea of the borders, and the players in few places.
    #[test]
    fn a_crowd_in_one_corner_is_shared_out_and_the_zones_come_back_when_it_goes() {
        let sites = [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0], [100.0, 100.0]];
        let sites: Vec<Vec3> = sites.map(|[x, z]| Vec3::new(x, 0.0, z)).into();
        let mut zones: Vec<Zones> = (0..4).map(|own| Zones::new(sites.clone(), own)).collect();
        let places = (0..400).map(|it| {
            let way = it as f32 * 2.4;
            Quat::from_rotation_y(way) * Vec3::X * (it as f32).sqrt() - Vec3::new(10.0, 0.0, 15.0)
        });
        let places: Vec<Vec3> = places.collect();
        let count = |zones: &Zones| {
            let mut players = [0.0; 4];
            places.iter().for_each(|place| players[zones.home(*place)] += 1.0);
            players
        };
        assert_eq!(count(&zones[0]), [400.0, 0.0, 0.0, 0.0]);
        let mut play = |ticks: u32, is_there: bool| {
            for _ in 0..ticks {
                let players = if is_there { count(&zones[0]) } else { [0.0; 4] };
                zones.iter_mut().for_each(|it| it.balance(&players, 1.0 / 30.0));
                let grown: Vec<f32> = (0..4).map(|it| zones[it].grown(it)).collect();
                for it in &mut zones {
                    (0..4).for_each(|zone| it.grow(zone, grown[zone]));
                }
            }
            (count(&zones[0]), zones[0].grown.clone())
        };
        let (shared, _) = play(60 * 30, true);
        assert!(shared.iter().all(|it| (80.0..=120.0).contains(it)), "{shared:?}");
        assert_eq!(play(300, true).1, play(300, true).1, "the borders rest");
        assert_eq!(play(60 * 30, false).1, [0.0; 4]);
    }
}
