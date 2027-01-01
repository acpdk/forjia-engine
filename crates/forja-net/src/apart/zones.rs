use forja_core::Vec3;

/// What is this far outside of the zone of its server goes to the other one, in metres. What comes and goes along a
/// border does not change hands each time.
pub(super) const HOLDS: f32 = 1.0;

/// How the world is shared out: each place belongs to the server whose site is the nearest.
#[derive(Clone, Debug, Default)]
pub(super) struct Zones {
    pub(super) sites: Vec<Vec3>,
    /// The one of this server.
    pub(super) own: usize,
}

impl Zones {
    /// The server to which `place` belongs.
    pub(super) fn home(&self, place: Vec3) -> usize {
        let far = |site: &Vec3| site.distance_squared(place);
        let nearest =
            self.sites.iter().enumerate().min_by(|one, other| far(one.1).total_cmp(&far(other.1)));
        nearest.map_or(0, |(zone, _)| zone)
    }

    /// How far `place` is from a zone, or a little less; nothing when it is inside.
    pub(super) fn far(&self, zone: usize, place: Vec3) -> f32 {
        let Some(site) = self.sites.get(zone) else { return 0.0 };
        let others = self.sites.iter().filter(|other| *other != site);
        // To the plane between both sites, which the zone does not cross.
        let past = others.map(|other| {
            let more = site.distance_squared(place) - other.distance_squared(place);
            more / (2.0 * site.distance(*other))
        });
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
mod tests {
    use super::*;

    #[test]
    fn a_place_belongs_to_the_nearest_site_and_is_never_nearer_to_a_zone_than_it_is_told() {
        let sites = [[0.0, 0.0], [100.0, 0.0], [0.0, 60.0], [90.0, 70.0]];
        let sites: Vec<Vec3> = sites.map(|[x, z]| Vec3::new(x, 0.0, z)).into();
        let zones = Zones { sites, own: 0 };
        let places: Vec<Vec3> = (0..900)
            .map(|it| Vec3::new((it % 30) as f32 * 6.0 - 40.0, 0.0, (it / 30) as f32 * 6.0 - 40.0))
            .collect();
        for place in &places {
            let home = zones.home(*place);
            for zone in 0..4 {
                let far = zones.far(zone, *place);
                assert!((far == 0.0) == (zone == home) || far < 0.001, "{place} in {zone}: {far}");
                let inside = places.iter().filter(|it| zones.home(**it) == zone);
                let nearest = inside.map(|it| it.distance(*place)).fold(f32::INFINITY, f32::min);
                assert!(far <= nearest + 0.001, "{place} is {nearest} from {zone}, not {far}");
            }
        }
        assert!(zones.holds(Vec3::X * 50.9) && !zones.holds(Vec3::X * 51.1));
        assert_eq!(Zones::default().home(Vec3::X), 0);
        assert!(Zones::default().holds(Vec3::X * 1e6));
    }
}
