use forja_schema::{Backdrop, Camera, Follow, Projection, ViewLimits};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::{Body, World};

/// Strongest shake, as a share of the height of the picture.
pub const MAX_SHAKE: f32 = 0.25;
/// How often a shake goes to another place, in times per second.
const SHAKES_PER_SECOND: f64 = 25.0;
/// A camera at most this much behind is where it should be, in seconds.
const AT_ONCE: f32 = 0.001;
/// Pixels that the camera waits for the entity to go to its next one, so that both go together.
const WAIT: f64 = 1.25;
/// The same as in the pictures: what falls right between two pixels always takes the same one.
const TIE: f64 = 0.501;
/// Most copies of a backdrop to each side, however large the picture is.
const MAX_COPIES: i64 = 128;

/// How the camera follows, besides where it is.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Follower {
    velocity: Vec3,
    /// Only in pixel art.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steps: Option<Steps>,
}

/// In pixel art the camera is drawn on a whole pixel, and so is the entity. If each one went to its
/// next pixel at its own moment, the entity would shake in the picture, so the camera takes its step
/// when the entity takes one.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Steps {
    /// The pixel of the camera, to the right and up.
    camera: [f64; 2],
    /// The pixel of the entity in the last tick.
    entity: [f64; 2],
}

/// The shake that goes on.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shaking {
    strength: f32,
    seconds: f32,
    left: f32,
}

/// For what a picture is made.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Its width divided by its height. A pixel art level has its own.
    pub aspect: f32,
    /// Seconds of a tick of the game.
    pub tick_seconds: f32,
    /// How much of each shake the player wants, from 0 to 1.
    pub shake: f32,
}

/// What a picture shows, inside the limits of [`Follow`] and with the shake.
#[derive(Clone, Debug)]
pub struct Seen {
    /// From where it is drawn.
    pub camera: Camera,
    /// What it looks at without the shake, to the right and up in metres.
    middle: [f64; 2],
    /// Half of the width and height that it shows, with room for the shake, in metres.
    half: [f64; 2],
    grid: Option<PixelGrid>,
    seconds: f64,
}

/// The pixels of a pixel art level.
#[derive(Clone, Copy, Debug)]
struct PixelGrid {
    per_metre: f64,
    /// Width and height of the picture.
    size: [f64; 2],
}

/// The directions of a picture.
struct Axes {
    right: Vec3,
    up: Vec3,
    front: Vec3,
}

impl Axes {
    fn of(camera: &Camera) -> Self {
        let front = Vec3::from(camera.target) - Vec3::from(camera.position);
        let front = front.normalize_or(Vec3::NEG_Z);
        let right = front.cross(Vec3::Y).normalize_or(Vec3::X);
        Self { right, up: right.cross(front), front }
    }

    /// Metres to the right and up.
    fn place_of(&self, point: Vec3) -> [f64; 2] {
        [self.right, self.up].map(|axis| point.as_dvec3().dot(axis.as_dvec3()))
    }

    fn metres(&self, [right, up]: [f64; 2]) -> Vec3 {
        self.right * right as f32 + self.up * up as f32
    }
}

impl PixelGrid {
    fn new(small_picture: Option<(u32, u32)>, camera: &Camera) -> Option<Self> {
        let Projection::Orthographic { height: metres } = camera.projection else { return None };
        let (width, height) = small_picture?;
        let size = [f64::from(width), f64::from(height)];
        Some(Self { per_metre: f64::from(height) / f64::from(metres), size })
    }

    /// The pixel in which a picture shows the top left corner of `body`.
    fn pixel_of(&self, body: &Body, axes: &Axes) -> [f64; 2] {
        let corner = body.rotation * Vec3::new(-body.size.x / 2.0, body.size.y / 2.0, 0.0);
        let place = axes.place_of(body.position + corner);
        both(place, self.size, |place, size| (place * self.per_metre + size / 2.0 + TIE).floor())
    }

    /// Moves a corner, in metres, to the pixel where a picture shows it.
    fn snap(&self, corner: f64, size: f64) -> f64 {
        let middle = size / 2.0;
        ((corner * self.per_metre + middle + TIE).floor() - middle) / self.per_metre
    }
}

impl Follower {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Steps {
    /// `camera` is its exact place in pixels, and `entity` the pixel of the entity now.
    fn next(self, camera: [f64; 2], entity: [f64; 2]) -> Self {
        let moved = both(entity, self.entity, |now, before| now - before);
        let together =
            both(moved, both(camera, self.camera, |now, drawn| now - drawn), |moved, behind| {
                let ahead = behind * moved.signum();
                let steps =
                    if moved != 0.0 && ahead > 0.0 { ahead.ceil().min(moved.abs()) } else { 0.0 };
                steps * moved.signum()
            });
        let drawn = both(self.camera, together, |drawn, steps| drawn + steps);
        let alone = |camera: f64, drawn: f64| {
            if (camera - drawn).abs() < WAIT { drawn } else { (camera + TIE).floor() }
        };
        Self { camera: both(camera, drawn, alone), entity }
    }
}

fn both<A: Copy, B: Copy, C>([a, b]: [A; 2], [c, d]: [B; 2], join: impl Fn(A, B) -> C) -> [C; 2] {
    [join(a, c), join(b, d)]
}

impl<S: Serialize> World<S> {
    /// Puts the camera at once where [`follow`](Self::follow) takes it, as at the start of a level.
    /// For an entity that appears somewhere else; without this the camera crosses the level.
    pub fn center_camera(&mut self) {
        self.follower = Follower::default();
        self.go_after_entity(None);
    }

    /// Follows the entity after a tick, and lets the shake pass.
    pub(crate) fn move_camera(&mut self, seconds: f32) {
        if let Some(shaking) = &mut self.shaking {
            shaking.left -= seconds;
        }
        self.shaking = self.shaking.filter(|it| it.left > 0.0);
        self.go_after_entity(Some(seconds));
    }

    /// `seconds` are those of a tick, or nothing to go at once.
    fn go_after_entity(&mut self, seconds: Option<f32>) {
        let Some(follow) = &self.follow else {
            self.follower = Follower::default();
            return;
        };
        let Some(body) = self.bodies.get(&follow.entity) else { return };
        let axes = Axes::of(&self.camera);
        let target = Vec3::from(self.camera.target);
        let goal = target + way_to(follow, &axes, body.position - target, seconds.is_none());
        let velocity = &mut self.follower.velocity;
        let next = match seconds {
            Some(seconds) if follow.smooth > AT_ONCE => {
                approach(target, goal, velocity, follow.smooth, seconds)
            }
            _ => {
                *velocity = Vec3::ZERO;
                goal
            }
        };
        self.camera.position = (Vec3::from(self.camera.position) + (next - target)).into();
        self.camera.target = next.into();
        self.follower.steps = PixelGrid::new(self.small_picture, &self.camera).map(|grid| {
            let camera = axes.place_of(next).map(|it| it * grid.per_metre);
            let entity = grid.pixel_of(body, &axes);
            match self.follower.steps {
                Some(steps) => steps.next(camera, entity),
                None => Steps { camera: camera.map(|it| (it + TIE).floor()), entity },
            }
        });
    }

    /// Shakes the picture, for a hit or an explosion. `strength` is how far it moves at the start, as a
    /// share of the height of the picture up to [`MAX_SHAKE`]: 0.01 is a tap and 0.05 an explosion. It
    /// ends little by little in `seconds`. Of several shakes the strongest is seen; for one that lasts,
    /// such as an earthquake, call it in every tick.
    ///
    /// Nothing else changes: not the [`camera`](Self::camera), nor what the rules see. A player may
    /// turn it off with `--shake 0`, and the game is the same.
    pub fn shake(&mut self, strength: f32, seconds: f32) {
        assert!(
            strength.is_finite() && seconds.is_finite(),
            "the rules shake the picture with strength {strength} during {seconds} seconds"
        );
        let new = Shaking { strength: strength.clamp(0.0, MAX_SHAKE), seconds, left: seconds };
        if seconds > 0.0 && new.now() > 0.0 && new.now() >= self.shake_now() {
            self.shaking = Some(new);
        }
    }

    /// How far the picture may be moved now, as a share of its height; 0 when nothing shakes it.
    pub fn shake_now(&self) -> f32 {
        self.shaking.as_ref().map_or(0.0, Shaking::now)
    }

    /// What a picture shows now.
    pub fn seen(&self, view: &View) -> Seen {
        let axes = Axes::of(&self.camera);
        let grid = PixelGrid::new(self.small_picture, &self.camera);
        let height = match self.camera.projection {
            Projection::Orthographic { height } => f64::from(height),
            Projection::Perspective { .. } => 0.0,
        };
        let aspect = grid
            .map_or(view.aspect.into(), |PixelGrid { size: [width, height], .. }| width / height);
        let half = [height * aspect / 2.0, height / 2.0];

        let exact = axes.place_of(self.camera.target.into());
        let steps = self.follower.steps.filter(|_| self.follow.is_some());
        let mut middle = match (grid, steps) {
            (Some(grid), Some(steps)) => steps.camera.map(|it| it / grid.per_metre),
            (Some(grid), None) => {
                exact.map(|it| (it * grid.per_metre + TIE).floor() / grid.per_metre)
            }
            (None, _) => exact,
        };
        let limits = self.follow.as_ref().and_then(|follow| follow.limits);
        if let Some(limits) = limits.filter(|_| self.camera.is_flat()) {
            middle = inside(limits, middle, half, grid.map(|grid| grid.per_metre));
        }

        let seconds = self.tick() as f64 * f64::from(view.tick_seconds);
        let strength = f64::from(self.shake_now() * view.shake.clamp(0.0, 1.0));
        let shake =
            [0, 1].map(|axis| if strength > 0.0 { strength * noise(seconds, axis) } else { 0.0 });
        let mut camera = self.camera.clone();
        let mut go = both(middle, exact, |middle, exact| middle - exact);
        if let Projection::Perspective { fov_degrees } = camera.projection {
            // The camera turns, so that what is far moves as much as what is near.
            let target = Vec3::from(camera.target);
            let distance = (target - Vec3::from(camera.position)).length();
            let edge = Quat::from_rotation_x(fov_degrees.to_radians() / 2.0) * Vec3::Z;
            let height = f64::from(distance * 2.0 * edge.y.abs() / edge.z);
            camera.target = (target + axes.metres(shake.map(|it| it * height))).into();
        } else {
            go = both(go, shake, |go, shake| go + shake * height);
        }
        if go != [0.0; 2] {
            let go = axes.metres(go);
            camera.position = (Vec3::from(camera.position) + go).into();
            camera.target = (Vec3::from(camera.target) + go).into();
        }
        Seen { camera, middle, half: half.map(|it| it + strength * height), grid, seconds }
    }
}

impl Shaking {
    fn now(&self) -> f32 {
        let left = (self.left / self.seconds).clamp(0.0, 1.0);
        self.strength * left * left
    }
}

/// From what the camera looks at to what it should look at, when the entity is `to_entity` away.
fn way_to(follow: &Follow, axes: &Axes, to_entity: Vec3, is_at_once: bool) -> Vec3 {
    let way = to_entity + Vec3::from(follow.offset);
    if is_at_once {
        return way;
    }
    let [width, height] = follow.free.map(|side| side.max(0.0) / 2.0);
    let beyond = |along: f32, half: f32| along - along.clamp(-half, half);
    axes.right * beyond(way.dot(axes.right), width)
        + axes.up * beyond(way.dot(axes.up), height)
        + axes.front * way.dot(axes.front)
}

/// Goes from `from` towards `goal` as a spring that never passes it: `smooth` seconds behind one that
/// moves at a steady speed. Without the exponential of a computer, which is not the same in all of them.
fn approach(from: Vec3, goal: Vec3, velocity: &mut Vec3, smooth: f32, seconds: f32) -> Vec3 {
    let pull = 2.0 / smooth;
    let time = pull * seconds;
    let decay = 1.0 / (1.0 + time + 0.48 * time * time + 0.235 * time * time * time);
    let behind = from - goal;
    let push = (*velocity + behind * pull) * seconds;
    *velocity = (*velocity - push * pull) * decay;
    goal + (behind + push) * decay
}

/// Moves the middle of a picture so that it does not leave `limits`, to a whole pixel if there are any.
fn inside(
    limits: ViewLimits,
    middle: [f64; 2],
    half: [f64; 2],
    per_metre: Option<f64>,
) -> [f64; 2] {
    let sides = both(limits.low, limits.high, |low, high| (f64::from(low), f64::from(high)));
    both(both(middle, half, |middle, half| (middle, half)), sides, |(middle, half), (low, high)| {
        let (first, last) = (low + half, high - half);
        let Some(per_metre) = per_metre else {
            return if first < last { middle.clamp(first, last) } else { (low + high) / 2.0 };
        };
        // A little less, so that a number that is almost whole does not take the next pixel.
        let first = (first * per_metre - TIE + 0.5).ceil();
        let last = (last * per_metre + TIE - 0.5).floor();
        let pixel = middle * per_metre;
        let pixel = if first < last {
            pixel.clamp(first, last)
        } else {
            ((low + high) / 2.0 * per_metre + TIE).floor()
        };
        pixel / per_metre
    })
}

impl Seen {
    /// Where a backdrop of `size` at `position` is drawn, with a number for each copy that stays the
    /// same while it is seen.
    pub fn copies(&self, backdrop: &Backdrop, position: Vec3, size: Vec3) -> Vec<(u64, Vec3)> {
        if !self.camera.is_flat() {
            return vec![(0, position)];
        }
        let [across, down] = [0, 1].map(|axis| self.along(axis, backdrop, position, size));
        let rows = down.iter().flat_map(|(row, y)| {
            across.iter().map(move |(column, x)| {
                let number = column.cast_unsigned() ^ row.cast_unsigned().rotate_left(32);
                (number, Vec3::new(*x as f32, *y as f32, position.z))
            })
        });
        rows.collect()
    }

    /// The number and the middle of each copy along x or y.
    fn along(
        &self,
        axis: usize,
        backdrop: &Backdrop,
        position: Vec3,
        size: Vec3,
    ) -> Vec<(i64, f64)> {
        let of = |[x, y]: [f64; 2]| if axis == 0 { x } else { y };
        let of_small = |[x, y]: [f32; 2]| f64::from(if axis == 0 { x } else { y });
        let place = of_small([position.x, position.y]);
        let side = of_small([size.x, size.y]);
        let speed = of_small(backdrop.speed);
        let (middle, half) = (of(self.middle), of(self.half));
        let first =
            place + (middle - place) * (1.0 - speed) + of_small(backdrop.drift) * self.seconds;
        let first = self.grid.map_or(first, |grid| {
            // The corner that a picture moves to a whole pixel: the top left one.
            let corner = if axis == 0 { -side / 2.0 } else { side / 2.0 };
            middle + grid.snap(first + corner - middle, of(grid.size)) - corner
        });
        let [repeats_across, repeats_down] = backdrop.repeat;
        if !(if axis == 0 { repeats_across } else { repeats_down }) || side <= 0.0 {
            return vec![(0, first)];
        }
        // One more than those seen would be waste, one less a hole.
        let low = ((middle - half - first) / side + 0.5).floor() as i64;
        let high = ((middle + half - first) / side - 0.5).ceil() as i64;
        let high = high.min(low.saturating_add(MAX_COPIES));
        (low..=high).map(|copy| (copy, first + copy as f64 * side)).collect()
    }
}

/// A number from -1 to 1 that goes from one place to another without jumps, the same in every computer.
fn noise(seconds: f64, axis: u64) -> f64 {
    let time = seconds * SHAKES_PER_SECOND;
    let (moment, part) = (time.floor(), time.fract());
    let moment = moment as u64;
    let place = |moment: u64| {
        // SplitMix64.
        let mixed = moment.wrapping_mul(2).wrapping_add(axis).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    };
    let (from, to) = (place(moment), place(moment.wrapping_add(1)));
    from + (to - from) * part * part * (3.0 - 2.0 * part)
}
