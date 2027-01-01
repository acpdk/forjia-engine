use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_assets::{Model, in_parallel};
use forja_render::{Art, Frame, PlacedCloth, PlacedCoat, PlacedGroup, PlacedLamp, PlacedModel};
use forja_schema::{Camera, FAR_METRES, Heights, Look, NEAR_METRES, Projection};
use glam::{Mat3, Quat, Vec3};

use crate::air::{Air, TO_EACH_SIDE, from_before, turned};
use crate::chance::Chance;
use crate::geometry::{Geometry, Kind};
use crate::skins::{Skins, Spot, coats_of};
use crate::surface::{Looks, Surface, environment, of_material, plain};
use crate::tree::Touch;

/// The heights of the models that are a ground.
pub(crate) type Lands = BTreeMap<String, Arc<Heights>>;

/// Bounces after which a path may end by chance; what goes on counts for what does not.
const SURE_BOUNCES: u32 = 3;
/// A path that is still there ends. Not even one in a million gets so far.
pub(crate) const MOST_BOUNCES: u32 = 256;
/// How much brighter the sun is than a white surface under it, and the cosines of its edge, as in
/// `sky.wgsl`.
const SUN_BRIGHTNESS: f32 = 40.0;
const SUN_EDGE: [f32; 2] = [0.999_90, 0.999_96];
/// Metres between two pixels of what is a metre away, for a material that asks how something changes
/// between them.
const PIXEL: f32 = 1e-4;
/// Of the box of the entity of a lamp, as in `lamp_shadows.rs`.
const INSIDE: f32 = 0.99;

/// Follows the light of one frame.
pub struct Judge<'a> {
    pub(crate) frame: &'a Frame,
    pub(crate) models: &'a BTreeMap<String, Model>,
    pub(crate) lands: Lands,
    pub(crate) skins: Skins<'a>,
    geometry: Geometry,
    air: Option<Air>,
    to_sun: Vec3,
    pub(crate) bounces: u32,
}

/// The right light of a picture, before it is turned into colours.
#[derive(Clone, Debug)]
pub struct Reference {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// All the light of each pixel, linear, in rows from top to bottom.
    pub light: Vec<Vec3>,
    /// The part that comes straight from the sun, the lamps, what shines by itself and the background.
    /// The rest comes from all sides, after a bounce or from the sky.
    pub direct: Vec<Vec3>,
    /// How far each pixel may be from the right light because paths are few: the standard error of its
    /// brightness.
    pub noise: Vec<f32>,
    /// What is in the middle of each pixel.
    pub points: Vec<Option<Point>>,
}

/// A point of a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Metres.
    pub place: Vec3,
    /// Where it looks, without the relief of its texture.
    pub normal: Vec3,
    /// The share of the light that it sends to every side.
    pub matt: Vec3,
    /// The share that it reflects like a mirror, seen from the front.
    pub reflection: Vec3,
    /// The one of its item.
    pub id: u64,
}

/// What is left to follow of a path of light.
struct Way {
    start: Vec3,
    toward: Vec3,
    /// The share of what arrives along it that counts.
    share: Vec3,
    bounce: u32,
    /// Whether it comes from the camera.
    is_seen: bool,
}

/// What becomes of a path in the fog.
enum Crossed {
    Arrives,
    /// Its light comes from a place on the way, where it goes on by another one or ends.
    Turns(Option<Way>),
}

pub(crate) struct Hit {
    distance: f32,
    pub(crate) place: Vec3,
    /// From where a ray that leaves the surface starts, so that flat triangles that look round do not
    /// shade themselves.
    raised: Vec3,
    /// Of the triangle, on the side that is seen.
    /// The direction of the triangle, on the side of `smooth`.
    pub(crate) flat: Vec3,
    smooth: Vec3,
    pub(crate) surface: Surface,
    pub(crate) id: u64,
    /// For a material that says how it takes light.
    spot: Option<Spot>,
    touch: Touch,
}

/// What a ray touches of a thing, on the side that it sees.
struct Seen {
    /// Of the triangle.
    flat: Vec3,
    smooth: Vec3,
    surface: Surface,
    spot: Option<Spot>,
}

impl<'a> Judge<'a> {
    /// Gets ready to follow the light of `frame`, whose models are in `models`.
    /// A ground of heights and the materials of a game are seen only with [`Self::of_art`].
    pub fn new(frame: &'a Frame, models: &'a BTreeMap<String, Model>) -> Self {
        Self::with_lands(frame, models, Lands::new(), Skins::default())
    }

    /// The same with all that a level has to be drawn.
    pub fn of_art(frame: &'a Frame, art: &'a Art) -> Self {
        Self::with_lands(frame, &art.models, art.lands.clone(), Skins::of(frame, art))
    }

    fn with_lands(
        frame: &'a Frame,
        models: &'a BTreeMap<String, Model>,
        lands: Lands,
        skins: Skins<'a>,
    ) -> Self {
        let geometry = Geometry::new(frame, models, &lands, &skins);
        let to_sun = Vec3::from(frame.sun.direction).normalize_or(Vec3::Y);
        let air = Air::of(frame);
        Self { frame, models, lands, skins, geometry, air, to_sun, bounces: MOST_BOUNCES }
    }

    /// The same with light that bounces at most so many times, to find out how much an engine loses that
    /// stops there. 0 leaves only the light of the sun, the lamps and the sky.
    #[must_use]
    pub fn with_bounces(self, bounces: u32) -> Self {
        Self { bounces: bounces.min(MOST_BOUNCES), ..self }
    }

    /// Names of what `frame` has and the judge does not see. Leave it out of the fast picture too.
    /// `art` has its materials.
    pub fn leaves_out(frame: &Frame, art: &Art) -> Vec<String> {
        let skins = Skins::of(frame, art);
        let refused: BTreeSet<_> = coats_of(frame)
            .filter(|it| !skins.has(it))
            .map(|it| format!("the material {}", it.name))
            .collect();
        let all = [
            ("films", frame.look.as_ref().is_some_and(|it| !it.films.is_empty())),
            ("water", !frame.waters.is_empty()),
            ("pools", !frame.pools.is_empty()),
            ("particles", !frame.effects.is_empty()),
            ("smoke", !frame.smokes.is_empty()),
            ("sprites", !frame.sprites.is_empty()),
            ("puppets", !frame.puppets.is_empty()),
            ("maps", !frame.maps.is_empty()),
            ("hair", !frame.hairs.is_empty()),
            ("labels", !frame.labels.is_empty()),
            ("texts", !frame.texts.is_empty()),
        ];
        let all = all.into_iter().filter(|(_, is_there)| *is_there);
        refused.into_iter().chain(all.map(|(name, _)| name.to_string())).collect()
    }

    /// The same frame with only what the judge sees. What has a material that it cannot follow stays,
    /// because it gives shadow and light to the rest, and looks as it does without one.
    pub fn seen_part(frame: &Frame, art: &Art) -> Frame {
        let skins = Skins::of(frame, art);
        let (coats, plain): (Vec<PlacedCoat>, Vec<_>) =
            frame.coats.iter().cloned().partition(|it| skins.has(&it.coat));
        let uncoated = |it: &PlacedModel| PlacedModel {
            coat: it.coat.clone().filter(|it| skins.has(it)),
            ..it.clone()
        };
        let plain_cloth = |it: &PlacedCloth| PlacedCloth {
            coat: it.coat.clone().filter(|it| skins.has(it)),
            ..it.clone()
        };
        let plain_group = |it: &PlacedGroup| PlacedGroup {
            model: uncoated(&it.model),
            copies: it.copies.clone(),
        };
        Frame {
            items: frame.items.iter().copied().chain(plain.iter().map(|it| it.item)).collect(),
            coats,
            look: frame.look.clone().map(|look| Look { films: Vec::new(), ..look }),
            models: frame.models.iter().map(uncoated).collect(),
            groups: frame.groups.iter().map(plain_group).collect(),
            waters: Vec::new(),
            pools: Vec::new(),
            effects: Vec::new(),
            smokes: Vec::new(),
            smoke_holes: Vec::new(),
            sprites: Vec::new(),
            puppets: Vec::new(),
            maps: Vec::new(),
            cloths: frame.cloths.iter().map(plain_cloth).collect(),
            hairs: Vec::new(),
            labels: Vec::new(),
            texts: Vec::new(),
            ..frame.clone()
        }
    }

    /// How many triangles there are.
    pub fn triangles(&self) -> usize {
        self.geometry.count()
    }

    /// Follows `paths` paths of light from each pixel. Four times as many halve the noise.
    pub fn picture(&self, width: u32, height: u32, paths: u32) -> Reference {
        let rows: Vec<u32> = (0..height).collect();
        let rows = in_parallel(&rows, |row| {
            let pixel = |column| self.pixel((column, *row), (width, height), paths);
            (0..width).map(pixel).collect::<Vec<_>>()
        });
        let pixels = rows.concat();
        Reference {
            width,
            height,
            light: pixels.iter().map(|it| it.0 + it.1).collect(),
            direct: pixels.iter().map(|it| it.0).collect(),
            noise: pixels.iter().map(|it| it.2).collect(),
            points: pixels.iter().map(|it| it.3).collect(),
        }
    }

    /// The light from all sides that arrives at a surface without shine, as `light_around` of
    /// `light.wgsl` says it: a white surface would send it back as it is. What comes straight from the
    /// sun and the lamps is not in it.
    pub fn arriving(&self, place: Vec3, normal: Vec3, paths: u32, seed: u64) -> Vec3 {
        let start = place + normal * nudge(place);
        let one = |turn| {
            let mut chance = Chance::new(seed, turn);
            let toward = chance.around(normal);
            let (direct, around) = self.follow(start, toward, false, &mut chance);
            direct + around
        };
        (0..u64::from(paths)).map(one).sum::<Vec3>() / paths as f32
    }

    /// The first surface in a direction that receives light, and where it looks.
    pub(crate) fn seen_from(&self, start: Vec3, toward: Vec3) -> Option<(Vec3, Vec3)> {
        let hit = self.hit(start, toward, true, |opacity| opacity >= 0.5)?;
        (!hit.surface.is_unlit).then_some((hit.place, hit.smooth))
    }

    /// Whether the first surface in a direction is seen from behind, as from inside a thing.
    pub(crate) fn sees_a_back(&self, start: Vec3, toward: Vec3) -> bool {
        let touch = self.geometry.touch::<false>(start, toward, f32::INFINITY, |_| true);
        touch.is_some_and(|it| self.side_of(&it, toward) > 0.0)
    }

    /// Whether something is so near in a direction.
    pub(crate) fn is_near(&self, start: Vec3, toward: Vec3, far: f32) -> bool {
        self.geometry.touch::<true>(start, toward, far, |_| true).is_some()
    }

    /// What is in the middle of a pixel.
    pub fn point(&self, pixel: (u32, u32), size: (u32, u32)) -> Option<Point> {
        let (start, toward) = self.ray(pixel, size, [0.5; 2]);
        // What is almost clear is not what is seen.
        let hit = self.hit(start, toward, true, |opacity| opacity >= 0.5)?;
        let Hit { place, smooth: normal, surface, id, .. } = hit;
        Some(Point { place, normal, matt: surface.matt, reflection: surface.reflection, id })
    }

    fn pixel(
        &self,
        pixel: (u32, u32),
        size: (u32, u32),
        paths: u32,
    ) -> (Vec3, Vec3, f32, Option<Point>) {
        let place = u64::from(pixel.1) * u64::from(size.0) + u64::from(pixel.0);
        let (mut direct, mut around) = (Vec3::ZERO, Vec3::ZERO);
        let (mut mean, mut spread) = (0.0_f64, 0.0_f64);
        for turn in 0..paths {
            let mut chance = Chance::new(place, u64::from(turn));
            let part = [chance.part(), chance.part()];
            let (start, toward) = self.ray(pixel, size, part);
            let (a, b) = self.follow(start, toward, true, &mut chance);
            direct += a;
            around += b;
            let bright = f64::from(brightness(a + b));
            let step = bright - mean;
            mean += step / f64::from(turn + 1);
            spread += step * (bright - mean);
        }
        let count = f64::from(paths);
        let noise = (spread / (count * (count - 1.0)).max(1.0)).sqrt() as f32;
        (direct / paths as f32, around / paths as f32, noise, self.point(pixel, size))
    }

    /// The ray of a place in a pixel, from where the camera starts to see.
    fn ray(&self, pixel: (u32, u32), size: (u32, u32), part: [f32; 2]) -> (Vec3, Vec3) {
        let x = (pixel.0 as f32 + part[0]) / size.0 as f32 * 2.0 - 1.0;
        let y = 1.0 - (pixel.1 as f32 + part[1]) / size.1 as f32 * 2.0;
        ray_of(&self.frame.camera, [x, y], size.0 as f32 / size.1 as f32)
    }

    /// The light that arrives along a ray, against `toward`: what comes straight from a light to the
    /// first thing, and the rest.
    fn follow(
        &self,
        start: Vec3,
        toward: Vec3,
        is_seen: bool,
        chance: &mut Chance,
    ) -> (Vec3, Vec3) {
        let mut found = [Vec3::ZERO; 2];
        self.go(Way { start, toward, share: Vec3::ONE, bounce: 0, is_seen }, chance, &mut found);
        found.into()
    }

    /// Adds to `found` what a path finds from there on.
    fn go(&self, mut way: Way, chance: &mut Chance, found: &mut [Vec3; 2]) {
        while way.bounce <= self.bounces.saturating_add(1) {
            let Way { start, toward, bounce, .. } = way;
            let is_first = bounce == 0;
            let is_seen = is_first && way.is_seen;
            let drawn = |opacity: f32| chance.is_in(opacity);
            let hit = self.hit(start, toward, is_seen, drawn);
            let far = hit.as_ref().map(|it| it.distance);
            if let Crossed::Turns(turned) = self.cross(&mut way, far, chance, found) {
                let Some(turned) = turned else { break };
                way = turned;
                continue;
            }
            let sum = &mut found[usize::from(!is_first)];
            let Some(hit) = hit else {
                let light =
                    if is_seen { self.background(toward) } else { environment(self.frame, toward) };
                *sum += way.share * light;
                break;
            };
            *sum += way.share * hit.surface.glow;
            if hit.surface.is_unlit || bounce > self.bounces {
                break;
            }
            let eye = -toward;
            *sum += way.share * self.straight_light(&hit, eye);
            let Some(next) = self.next(&hit, eye, &mut way.share, bounce, chance) else { break };
            (way.start, way.toward) = next;
            way.bounce += 1;
        }
    }

    /// Takes a path through the fog, up to the thing that is so `far`.
    ///
    /// The light of the sun and the sky is what arrives at every place, so fog takes nothing from it.
    fn cross(
        &self,
        way: &mut Way,
        far: Option<f32>,
        chance: &mut Chance,
        found: &mut [Vec3; 2],
    ) -> Crossed {
        let is_seen = way.is_seen && way.bounce == 0;
        let Some(air) = &self.air else { return Crossed::Arrives };
        // Only fog with light covers what is behind everything, as in `sky.wgsl`.
        let covers = is_seen && air.is_lit;
        let Some(far) = far.or(covers.then_some(FAR_METRES)) else { return Crossed::Arrives };
        let crossed = air.crossed(way.start, way.toward, far);
        if !air.is_lit {
            found[usize::from(way.bounce > 0)] += way.share * air.color * (1.0 - crossed);
            way.share *= crossed;
            return Crossed::Arrives;
        }
        if !is_seen {
            let part = chance.part();
            if part < crossed {
                return Crossed::Arrives;
            }
            return Crossed::Turns(self.turn_in_air(air, way, part, chance, found));
        }
        // What the camera sees has much less noise with both.
        let part = 1.0 - chance.part() * (1.0 - crossed);
        let of_air = Way { share: way.share * (1.0 - crossed), ..*way };
        if let Some(turned) = self.turn_in_air(air, &of_air, part, chance, found) {
            self.go(turned, chance, found);
        }
        way.share *= crossed;
        Crossed::Arrives
    }

    /// Where a path goes on from the place in the fog that this share of the light gets to.
    fn turn_in_air(
        &self,
        air: &Air,
        way: &Way,
        part: f32,
        chance: &mut Chance,
        found: &mut [Vec3; 2],
    ) -> Option<Way> {
        let Way { toward, bounce, .. } = *way;
        if bounce > self.bounces {
            return None;
        }
        let start = way.start + toward * air.metres_to(way.start, toward, part).min(FAR_METRES);
        let mut share = way.share * air.color;
        found[usize::from(bounce > 0)] += share * self.straight_in_air(air, start, toward);
        goes_on(&mut share, bounce, chance).then(|| {
            let toward = from_before(toward, chance);
            Way { start, toward, share, bounce: bounce + 1, is_seen: false }
        })
    }

    /// The light straight from the sun and the lamps that the fog at a place sends against `toward`.
    fn straight_in_air(&self, air: &Air, place: Vec3, toward: Vec3) -> Vec3 {
        let Frame { sun, lamps, .. } = self.frame;
        let is_clear = |has_shadows: bool, to_light: Vec3, far: f32| {
            if has_shadows { self.clear_from(place, to_light, far) } else { 1.0 }
        };
        let mut sum = Vec3::from(sun.color)
            * (turned(toward.dot(self.to_sun)) * is_clear(sun.shadows, self.to_sun, f32::INFINITY));
        for placed in lamps {
            let Some((to_lamp, distance, light)) = reaches(placed, place) else { continue };
            let light = light * turned(toward.dot(to_lamp)) * air.crossed(place, to_lamp, distance);
            let far = distance * (1.0 - part_inside(placed, to_lamp, distance));
            let light = light * is_clear(placed.lamp.shadows, to_lamp, far);
            sum += Vec3::from(placed.lamp.color) * light;
        }
        sum * TO_EACH_SIDE
    }

    /// Where a path goes on after a thing, and what is left of its share. Nothing if it ends there.
    pub(crate) fn next(
        &self,
        hit: &Hit,
        eye: Vec3,
        share: &mut Vec3,
        bounce: u32,
        chance: &mut Chance,
    ) -> Option<(Vec3, Vec3)> {
        let (next, sent) = hit.surface.choose(eye, chance)?;
        // Relief may send light into the surface, where it is lost.
        let side = hit.flat.dot(next);
        if side * hit.surface.normal.dot(next) <= 0.0 {
            return None;
        }
        *share *= sent;
        if !goes_on(share, bounce, chance) {
            return None;
        }
        Some((hit.place + hit.flat * (nudge(hit.place) * side.signum()), next))
    }

    /// The light straight from the sun and the lamps that a surface sends to `eye`.
    fn straight_light(&self, hit: &Hit, eye: Vec3) -> Vec3 {
        let sun = Vec3::from(self.frame.sun.color);
        let mut sum = Vec3::ZERO;
        if sun.max_element() > 0.0 {
            sum += sun * self.sun_light(hit, eye, self.to_sun);
        }
        for placed in &self.frame.lamps {
            let color = Vec3::from(placed.lamp.color);
            if color.max_element() > 0.0 {
                let crossed = match &self.air {
                    Some(air) if air.is_lit => {
                        let away = Vec3::from(placed.item.position) - hit.place;
                        air.crossed(hit.place, away.normalize_or_zero(), away.length())
                    }
                    _ => 1.0,
                };
                sum += color * crossed * self.lamp_light(hit, eye, placed);
            }
        }
        sum
    }

    /// The share of the light of a sun in the direction `toward` that a surface sends to `eye`.
    pub(crate) fn sun_light(&self, hit: &Hit, eye: Vec3, toward: Vec3) -> Vec3 {
        if hit.spot.is_some() {
            let far = self.frame.sun.shadows.then_some(f32::INFINITY);
            return self.own_light(hit, eye, (toward, 0.0), far);
        }
        let sent = hit.surface.sends(toward, eye);
        if sent.max_element() <= 0.0 || !self.frame.sun.shadows {
            return sent;
        }
        sent * self.clear(hit, toward, f32::INFINITY)
    }

    /// The share of the light of a lamp that a surface sends to `eye`.
    pub(crate) fn lamp_light(&self, hit: &Hit, eye: Vec3, placed: &PlacedLamp) -> Vec3 {
        let Some((toward, distance, light)) = reaches(placed, hit.place) else { return Vec3::ZERO };
        let far = distance * (1.0 - part_inside(placed, toward, distance));
        let width = placed.width() / 2.0 / distance.max(0.1);
        if hit.spot.is_some() {
            let shaded = placed.lamp.shadows.then_some(far);
            return self.own_light(hit, eye, (toward, width), shaded) * light;
        }
        let sent = hit.surface.sends_wide(toward, eye, width) * light;
        if sent.max_element() <= 0.0 || !placed.lamp.shadows {
            return sent;
        }
        sent * self.clear(hit, toward, far)
    }

    /// The same for a surface whose material says how it takes light. The light has a `width`, as in
    /// [`Surface::sends_wide`], and what is up to `far` gives shadow.
    fn own_light(
        &self,
        hit: &Hit,
        eye: Vec3,
        (toward, width): (Vec3, f32),
        far: Option<f32>,
    ) -> Vec3 {
        let worn = self.geometry.thing(&hit.touch).worn.as_ref();
        let (Some(spot), Some(worn)) = (&hit.spot, worn) else { return Vec3::ZERO };
        let clear = far.map_or(1.0, |far| self.clear(hit, toward, far));
        let Surface { normal, .. } = hit.surface;
        let facing = normal.dot(toward);
        let taken = |facing| self.skins.skin(worn).light((worn, spot, normal), facing, clear);
        let (front, through) = hit.surface.parts(toward, eye, width);
        let behind = if through == Vec3::ZERO { through } else { through * taken(-facing) };
        front * taken(facing) + behind
    }

    /// The share of the light from `toward`, up to `far`, that nothing stops.
    fn clear(&self, hit: &Hit, toward: Vec3, far: f32) -> f32 {
        let side = hit.surface.normal.dot(toward).signum();
        let start = if side > 0.0 { hit.raised } else { hit.place };
        self.clear_from(start + hit.flat * (nudge(hit.place) * side), toward, far)
    }

    fn clear_from(&self, start: Vec3, toward: Vec3, far: f32) -> f32 {
        let mut clear = 1.0;
        let stopped = self.geometry.touch::<true>(start, toward, far, |touch| {
            clear *= 1.0 - self.surface(touch, toward).surface.opacity;
            clear <= 0.0
        });
        if stopped.is_some() { 0.0 } else { clear }
    }

    /// The first thing in the way of a ray. `is_drawn` says whether it stops at one of an opacity. The
    /// camera sees through the back of what has only one side.
    pub(crate) fn hit(
        &self,
        start: Vec3,
        toward: Vec3,
        is_seen: bool,
        mut is_drawn: impl FnMut(f32) -> bool,
    ) -> Option<Hit> {
        let accepts = |touch: &Touch| {
            let material = self.geometry.material(touch, self.models);
            let is_cloth = self.geometry.thing(touch).kind == Kind::Cloth;
            if is_seen && !is_cloth && !material.is_some_and(|it| it.1.double_sided) {
                let [a, b, c] = self.geometry.corners(touch).map(|it| it.place);
                if (b - a).cross(c - a).dot(toward) >= 0.0 {
                    return false;
                }
            }
            let worn = self.geometry.thing(touch).worn.as_ref();
            let has_holes = worn.is_some_and(|it| self.skins.skin(it).has_holes());
            let is_whole = material.is_none_or(|it| it.1.alpha == forja_assets::Alpha::Opaque);
            let is_whole = is_whole && !has_holes;
            is_whole || is_drawn(self.surface(touch, toward).surface.opacity)
        };
        let touch = self.geometry.touch::<false>(start, toward, f32::INFINITY, accepts)?;
        Some(self.surface_hit(&touch, start, toward))
    }

    fn surface_hit(&self, touch: &Touch, start: Vec3, toward: Vec3) -> Hit {
        let Seen { flat, surface, smooth, spot } = self.surface(touch, toward);
        // Many leaves look the other way than their triangles. Light comes to them from there, and nobody
        // sees the shine of that side.
        let is_turned = smooth.dot(flat) < 0.0;
        let (flat, surface) =
            if is_turned { (-flat, surface.without_shine()) } else { (flat, surface) };
        let corners = self.geometry.corners(touch);
        let place = start + toward * touch.distance;
        let [second, third] = touch.near;
        let shares = [1.0 - second - third, second, third];
        // The way of Johannes Hanika, "Hacking the Shadow Terminator".
        let raise = |(corner, share): (&crate::geometry::Corner, f32)| {
            let normal = corner.normal * self.side_of(touch, flat);
            let below = (place - corner.place).dot(normal).min(0.0);
            normal * (-below * share)
        };
        let raised = place + corners.iter().zip(shares).map(raise).sum::<Vec3>();
        let id = self.geometry.thing(touch).id;
        Hit {
            distance: touch.distance,
            place,
            raised,
            flat,
            smooth,
            surface,
            id,
            spot,
            touch: *touch,
        }
    }

    /// 1 if `flat` is on the front of the triangle, and -1 if not.
    fn side_of(&self, touch: &Touch, flat: Vec3) -> f32 {
        let [a, b, c] = self.geometry.corners(touch).map(|it| it.place);
        (b - a).cross(c - a).dot(flat).signum()
    }

    /// The direction of the triangle on the side that `toward` finds, its surface, and the smooth
    /// direction.
    fn surface(&self, touch: &Touch, toward: Vec3) -> Seen {
        let [a, b, c] = self.geometry.corners(touch);
        let [second, third] = touch.near;
        let first = 1.0 - second - third;
        let (across, down) = (b.place - a.place, c.place - a.place);
        let whole = across.cross(down);
        let flat = whole.normalize();
        let is_front = flat.dot(toward) < 0.0;
        let normal = (a.normal * first + b.normal * second + c.normal * third).normalize_or(flat);
        let color = a.color * first + b.color * second + c.color * third;
        let side = if is_front { 1.0 } else { -1.0 };
        let (flat, smooth) = (flat * side, normal * side);
        let material = self.geometry.material(touch, self.models);
        let thing = self.geometry.thing(touch);
        if matches!(thing.kind, Kind::Shape) && thing.worn.is_none() {
            return Seen { flat, surface: plain(color.truncate(), smooth), smooth, spot: None };
        }
        let uv = a.uv * first + b.uv * second + c.uv * third;
        let (uv_across, uv_down) = (b.uv - a.uv, c.uv - a.uv);
        let size = whole.length_squared();
        let (along_across, along_down) = (down.cross(whole) / size, whole.cross(across) / size);
        let slopes = [
            along_across * uv_across.x + along_down * uv_down.x,
            along_across * uv_across.y + along_down * uv_down.y,
        ];
        let looks = match material {
            Some(it) => of_material(it, (uv, color, thing.tint), (normal, slopes, is_front)),
            None if thing.kind == Kind::Cloth => Looks::cloth(color.truncate(), smooth),
            None => Looks::plain(color.truncate(), smooth),
        };
        let Some(worn) = &thing.worn else {
            return Seen { flat, surface: looks.surface(), smooth, spot: None };
        };
        let world = a.place + across * second + down * third;
        // The pixels beside, as those of a picture with far more of them than any screen.
        let apart = touch.distance.max(world.abs().max_element()).max(0.1) * PIXEL;
        let right = flat.any_orthonormal_vector();
        let spot = Spot {
            stand: self.geometry.stand(touch),
            world,
            uv,
            to_eye: -toward,
            seconds: (self.frame.tick as f64 * f64::from(self.frame.tick_seconds)) as f32,
            slopes,
            beside: [right * apart, right.cross(flat) * apart],
        };
        let skin = self.skins.skin(worn);
        let surface = skin.surface(worn, &spot, &looks).surface();
        Seen { flat, surface, smooth, spot: skin.has_light().then_some(spot) }
    }

    /// What the camera sees where there is nothing.
    fn background(&self, toward: Vec3) -> Vec3 {
        if self.frame.sky.is_none() {
            return self.frame.background.into();
        }
        let near = toward.dot(self.to_sun);
        let part = ((near - SUN_EDGE[0]) / (SUN_EDGE[1] - SUN_EDGE[0])).clamp(0.0, 1.0);
        let disc = if toward.y >= 0.0 { part * part * (3.0 - 2.0 * part) } else { 0.0 };
        let sun = Vec3::from(self.frame.sun.color) * (disc * SUN_BRIGHTNESS);
        environment(self.frame, toward) + sun
    }
}

/// Whether a path goes on after some bounces, and then its share counts for those that do not.
fn goes_on(share: &mut Vec3, bounce: u32, chance: &mut Chance) -> bool {
    if bounce < SURE_BOUNCES {
        return true;
    }
    let part = share.max_element().min(0.95);
    if chance.part() >= part {
        return false;
    }
    *share /= part;
    true
}

/// The way to a lamp that reaches a place, how far it is and the share of its light that arrives, as
/// `lamp_share` of `light.wgsl` says.
fn reaches(placed: &PlacedLamp, place: Vec3) -> Option<(Vec3, f32, f32)> {
    let away = Vec3::from(placed.item.position) - place;
    let distance = away.length();
    let end = 1.0 - (distance / placed.lamp.reach).powi(4);
    let light = end * end / distance.max(0.1).max(placed.width() / 2.0).powi(2);
    (distance < placed.lamp.reach).then(|| (away / distance.max(1e-4), distance, light))
}

/// The ray of a place in a picture, from -1 to 1 to the right and up, from where the camera starts to see.
pub(crate) fn ray_of(camera: &Camera, [x, y]: [f32; 2], aspect: f32) -> (Vec3, Vec3) {
    let eye = Vec3::from(camera.position);
    let front = (Vec3::from(camera.target) - eye).normalize();
    let right = front.cross(Vec3::Y).normalize();
    let up = right.cross(front);
    match camera.projection {
        Projection::Perspective { fov_degrees } => {
            let high = (fov_degrees.to_radians() / 2.0).tan();
            let ray = front + right * (x * high * aspect) + up * (y * high);
            (eye + ray * NEAR_METRES, ray.normalize())
        }
        Projection::Orthographic { height } => {
            let half = height / 2.0;
            let start = eye + right * (x * half * aspect) + up * (y * half);
            (start + front * NEAR_METRES, front)
        }
    }
}

/// How bright a light looks.
pub(crate) fn brightness(light: Vec3) -> f32 {
    light.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// Metres to leave a surface behind without missing what is near.
pub(crate) fn nudge(place: Vec3) -> f32 {
    place.abs().max_element().max(1.0) * 1e-4
}

/// The share of the way to a lamp that is inside the box of its entity, where nothing stops its light.
fn part_inside(placed: &PlacedLamp, toward: Vec3, distance: f32) -> f32 {
    let turn = Mat3::from_quat(Quat::from_array(placed.item.rotation));
    let half = Vec3::from(placed.item.size) / 2.0 * INSIDE;
    let ways = [0, 1, 2].map(|axis| {
        let far = turn.row(axis).abs().dot(half).clamp(0.02, placed.lamp.reach / 2.0);
        far / toward[axis].abs().max(1e-6)
    });
    (ways[0].min(ways[1]).min(ways[2]) / distance.max(1e-4)).min(1.0)
}
