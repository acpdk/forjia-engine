//! Hair: some locks that fall, for all the hairs that are drawn to follow.

use forja_schema::{Cover, Hair, HairGuide};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::air::Air;
use super::solids::Solids;
use super::threads::{Hold, Place, Rules, Thread, Threads, stretch};

/// Points of a lock.
pub(super) const POINTS: usize = 12;
/// How strongly hair comes back to its shape at its root, without stiffness and with all of it, as
/// accelerations for each metre.
const LOOSE: f32 = 30.0;
const STIFF: f32 = 4_000.0;
/// How strongly a lock stays straight, in the same way.
const STRAIGHT: f32 = 400.0;
/// How much of the speed of the air hair takes in a second, in times.
const DRAG: f32 = 2.5;
/// Metres between the ball and the lowest hair, and from there to the highest, which covers it. The
/// second is less in short hair: this share of its length.
const UNDER: f32 = 0.004;
const OVER: f32 = 0.02;
const OVER_SHARE: f32 = 0.1;
/// How much the hair in the middle of a head is combed to a side, so that it does not fall on the
/// face.
const SIDEWAYS: f32 = 0.7;
/// How fast combed hair turns down, in each metre.
const TURNS_DOWN: f32 = 60.0;
/// Longest step, in seconds. A lock needs fewer than a cloth.
const STEP: f32 = 1.0 / 480.0;
/// Ticks that new hair falls before anybody sees it, and how long each one is.
const FALLS: u32 = 90;
const FALL_SECONDS: f32 = 1.0 / 120.0;

/// What says how the locks are joined. Changing it combs the hair again.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hairdo {
    cover: Cover,
    length: f32,
    /// Of the ball where it grows.
    radii: Vec3,
    /// Those of a hairstyle of the game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    guides: Vec<HairGuide>,
}

/// How the hair moves in a tick: its settings, the way of its entity and the seconds.
type Tick<'a> = (&'a Hair, (Place, Place), f32);

impl Hairdo {
    pub(super) fn new(hair: &Hair, size: Vec3) -> Self {
        Self {
            cover: hair.cover,
            length: hair.length,
            radii: size / 2.0,
            guides: hair.guides.clone(),
        }
    }

    /// The points of all its locks.
    pub(super) fn count(&self) -> usize {
        self.roots().len().saturating_mul(POINTS)
    }

    /// Where each lock grows.
    fn roots(&self) -> Vec<[f32; 3]> {
        self.cover.roots_with(&self.guides)
    }

    /// Metres between two points of the lock with that number.
    fn step(&self, lock: usize) -> f32 {
        let long = self.guides.get(lock).map_or(1.0, |it| it.length_scale);
        self.length * long / POINTS.saturating_sub(1) as f32
    }

    /// How far from the ball the hair that grows at `root` stays. What grows higher lies over the
    /// rest.
    fn above(&self, root: Vec3) -> f32 {
        UNDER + OVER.min(self.length * OVER_SHARE) * (root.y * 0.5 + 0.5)
    }

    /// Each lock as it is combed, before it falls, seen from the entity.
    fn combed(&self, hair: &Hair) -> Vec<Vec3> {
        if !self.guides.is_empty() {
            return self.combed_through();
        }
        let step = self.step(0);
        let lock = |root: Vec3| {
            let out = (root / self.radii).normalize_or(Vec3::Y);
            let (mut way, comb) = match self.cover {
                // Away from the face, to both sides of it.
                Cover::Head => {
                    let back = Vec3::new(
                        root.x + SIDEWAYS.copysign(root.x),
                        -0.5,
                        -0.6 - root.z.max(0.0) * 1.5,
                    );
                    let back = back.normalize_or(Vec3::NEG_Y);
                    ((out * 0.5 + back).normalize_or(out), back)
                }
                Cover::All => ((out + Vec3::NEG_Y * 0.3).normalize_or(out), Vec3::NEG_Y),
            };
            let down = TURNS_DOWN * (1.0 - hair.stiffness) * step;
            let mut point = root * self.radii;
            (0..POINTS).map(move |_| {
                let now = self.outside(point, self.above(root));
                point = now + way * step;
                way = (way + (comb * 0.1 + Vec3::NEG_Y * 0.9) * down).normalize_or(way);
                now
            })
        };
        self.roots().into_iter().map(Vec3::from).flat_map(lock).collect()
    }

    /// Those of the game, each through the places that it says.
    fn combed_through(&self) -> Vec<Vec3> {
        let lock = |(index, (root, lock)): (usize, (Vec3, &HairGuide))| {
            let step = self.step(index);
            let mut point = root * self.radii;
            let mut way = (root / self.radii).normalize_or(Vec3::Y);
            let mut places = lock.points.iter().map(|it| Vec3::from(*it)).peekable();
            let points = std::array::from_fn::<_, POINTS, _>(|_| {
                let now = self.outside(point, self.above(root));
                let mut left = step;
                while let Some(place) = places.peek() {
                    let away = point.distance(*place);
                    way = (*place - point).normalize_or(way);
                    if away > left {
                        break;
                    }
                    (point, left) = (*place, left - away);
                    places.next();
                }
                point += way * left;
                now
            });
            points.into_iter()
        };
        let roots = self.roots().into_iter().map(Vec3::from).zip(&self.guides);
        roots.enumerate().flat_map(lock).collect()
    }

    /// `point`, seen from the entity, no nearer to the ball than `above`.
    fn outside(&self, point: Vec3, above: f32) -> Vec3 {
        let radii = self.radii + above;
        let share = (point / radii).length();
        if share >= 1.0 || share <= f32::MIN_POSITIVE { point } else { point / share }
    }

    fn threads(&self, count: usize) -> Vec<Thread> {
        let of = |index: usize| {
            let part = index.checked_rem(POINTS).unwrap_or_default();
            let step = self.step(index.checked_div(POINTS).unwrap_or_default());
            let to = |away: usize, strength| {
                let is_inside = part.saturating_add(away) < POINTS;
                let length = step * away as f32;
                let to = index.saturating_add(away);
                is_inside.then_some(Thread { from: index, to, length, strength })
            };
            [to(1, f32::INFINITY), to(2, STRAIGHT)].into_iter().flatten()
        };
        (0..count).flat_map(of).collect()
    }

    pub(super) fn stretch(&self, points: &[Vec3]) -> f32 {
        stretch(&self.threads(points.len()), points)
    }

    /// New hair, that has already fallen.
    pub(super) fn comb(&self, place: &Place, hair: &Hair, gravity: Vec3) -> Threads {
        let points = self.combed(hair).into_iter().map(|it| place.point(it)).collect();
        let mut threads = Threads::at_rest(points);
        let tick = (hair, (*place, *place), FALL_SECONDS);
        for _ in 0..FALLS {
            self.advance(&mut threads, tick, (gravity, &Air::still()), &Solids::none());
        }
        Threads::at_rest(threads.points)
    }

    pub(super) fn advance(
        &self,
        threads: &mut Threads,
        (hair, way, seconds): Tick<'_>,
        (gravity, air): (Vec3, &Air),
        solids: &Solids,
    ) {
        let combed = self.combed(hair);
        let part_of = |index: usize| index.checked_rem(POINTS).unwrap_or_default();
        let holds = combed.iter().enumerate().map(|(index, at)| match part_of(index) {
            0 => Hold::At(*at),
            part => {
                let step = self.step(index.checked_div(POINTS).unwrap_or_default());
                Hold::Near { point: index.saturating_sub(part), length: step * part as f32 }
            }
        });
        let drag = DRAG / (1.0 + DRAG * seconds);
        let moving = threads.points.iter().zip(&threads.speeds);
        let pushes = moving.map(|(point, speed)| gravity + (air.at(*point) - *speed) * drag);
        let pushes: Vec<Vec3> = pushes.collect();
        // Strong at the root, and less and less towards the end.
        let strength = LOOSE + STIFF * hair.stiffness * hair.stiffness;
        let strengths = (0..POINTS).map(|part| {
            let left = 1.0 - part as f32 / POINTS.saturating_sub(1) as f32;
            let left = left.max(hair.stiffness * hair.stiffness);
            strength * left * left
        });
        let strengths: Vec<f32> = strengths.collect();
        let aboves: Vec<f32> = combed.chunks(POINTS).map(|lock| self.height_of(lock)).collect();
        let shape = |points: &mut [Vec3], place: &Place, seconds: f32| {
            let locks = points.chunks_mut(POINTS).zip(combed.chunks(POINTS)).zip(&aboves);
            for (index, ((lock, combed), above)) in locks.enumerate() {
                let tied = self.guides.get(index).map_or(0.0, |it| it.pinned_fraction);
                let points = lock.iter_mut().zip(combed).zip(&strengths);
                for (part, ((point, combed), strength)) in points.enumerate() {
                    if part as f32 <= tied * POINTS.saturating_sub(1) as f32 {
                        *point = place.point(*combed);
                        continue;
                    }
                    let pull = strength * seconds * seconds;
                    let at = place.rotation.conjugate() * (*point - place.position);
                    let at = at.lerp(*combed, pull / (1.0 + pull));
                    *point = place.point(self.outside(at, *above));
                }
            }
        };
        let rules = Rules {
            threads: &self.threads(threads.points.len()),
            holds: &holds.collect::<Vec<_>>(),
            pushes: &pushes,
            way,
            seconds,
            step: STEP,
            solids,
        };
        threads.advance(&rules, shape);
    }

    /// [`above`](Self::above) of a lock.
    fn height_of(&self, lock: &[Vec3]) -> f32 {
        let root = lock.first().copied().unwrap_or(Vec3::Y);
        self.above((root / self.radii).normalize_or(Vec3::Y))
    }
}
