use std::collections::BTreeMap;

use forja_render::{Frame, RenderError, Renderer};
use forja_schema::{Colors, Look};
use glam::{Mat3, Vec3};

use crate::Reference;
use crate::paths::brightness;

/// The look with which light is shown, and what [`used_to_light_of`](forja_render::used_to_light_of)
/// says for its frame. Without it, the light as it is.
pub type Seen<'a> = Option<(&'a Look, Mat3)>;

/// How far a fast picture is from the right one. Levels are those of a screen, from 0 to 255; the eye
/// begins to see about 2 in a smooth surface.
#[derive(Clone, Debug)]
pub struct Difference {
    /// The mean brightness of the fast light, divided by that of the right one.
    pub brightness: f32,
    /// The root of the mean square of the difference of every pixel, in levels.
    pub pixels: f32,
    /// The same with the mean of each tile, which neither the noise of the paths nor the edges of things
    /// change much: this is the number to make smaller.
    pub tiles: f32,
    /// What `tiles` would be with a perfect fast picture, only because paths are few.
    pub noise: f32,
    /// Every tile, the worst first.
    pub worst: Vec<Tile>,
    /// The same for all the pixels of each thing, by the `id` of its item.
    pub things: BTreeMap<u64, Tile>,
}

/// Some pixels of a picture.
#[derive(Clone, Debug, Default)]
pub struct Tile {
    /// Left, top, right and bottom in pixels, without the last ones.
    pub pixels: [u32; 4],
    /// How many there are.
    pub count: u32,
    /// Levels that it is off, with the mean of its colours.
    pub levels: f32,
    /// Mean light that is right: straight from the lights, and from all sides.
    pub right: [Vec3; 2],
    /// The same in the fast picture.
    pub fast: [Vec3; 2],
    /// The `id` of the thing that has most of its pixels.
    pub thing: Option<u64>,
    /// The mean of its points, in metres.
    pub place: Option<Vec3>,
    shown: [Vec3; 2],
    noise: f32,
    points: u32,
}

impl Tile {
    /// Whether it is off because of the light straight from the sun and the lamps, and their shadows, and
    /// not because of the light from all sides.
    pub fn is_direct(&self) -> bool {
        let off = |part: usize| brightness((self.fast[part] - self.right[part]).abs());
        off(0) > off(1)
    }

    /// The brightness of the fast light, divided by that of the right one.
    pub fn ratio(&self) -> f32 {
        let all = |it: &[Vec3; 2]| brightness(it[0] + it[1]);
        all(&self.fast) / all(&self.right).max(1e-6)
    }

    fn add(&mut self, reference: &Reference, fast: [&[Vec3]; 2], look: Seen<'_>, at: usize) {
        let (light, direct) = (reference.light[at], reference.direct[at]);
        let parts = [[direct, light - direct], [fast[1][at], fast[0][at] - fast[1][at]]];
        for part in 0..2 {
            self.right[part] += parts[0][part];
            self.fast[part] += parts[1][part];
        }
        let right = shown(light, look);
        self.shown[0] += right;
        self.shown[1] += shown(fast[0][at], look);
        let more = shown(light + reference.noise[at], look) - right;
        self.noise += more.length_squared() / 3.0;
        self.count += 1;
        if let Some(point) = reference.points[at] {
            *self.place.get_or_insert_default() += point.place;
            self.points += 1;
        }
    }

    fn end(&mut self) {
        let count = self.count as f32;
        for part in 0..2 {
            self.right[part] /= count;
            self.fast[part] /= count;
            self.shown[part] /= count;
        }
        self.place = self.place.map(|it| it / self.points as f32);
        self.levels = ((self.shown[1] - self.shown[0]).length_squared() / 3.0).sqrt();
        self.noise /= count * count;
    }
}

/// The light that the engine gives to each pixel of a frame, whole and only what comes straight from the
/// lights, for [`compare`]. `renderer` has its models.
///
/// # Errors
/// Those of [`Renderer::render`].
pub fn engine_light(
    renderer: &Renderer,
    frame: &Frame,
    (width, height): (u32, u32),
) -> Result<[Vec<Vec3>; 2], RenderError> {
    let light = |frame: &Frame| {
        let light = renderer.light(frame, width, height)?;
        Ok::<_, RenderError>(light.into_iter().map(Vec3::from).collect())
    };
    let look = frame.look.clone().map(|look| Look { bounced_light: false, mirrors: false, ..look });
    let mut direct = Frame { sky: None, rooms: Vec::new(), look, ..frame.clone() };
    direct.sun.ambient = [0.0; 3];
    let whole = light(frame)?;
    Ok([whole, light(&direct)?])
}

/// Compares the light of a fast picture of the same frame and size, whole and only what comes straight from
/// the lights, in tiles of `side` pixels.
pub fn compare(reference: &Reference, fast: [&[Vec3]; 2], look: Seen<'_>, side: u32) -> Difference {
    let (width, height) = (reference.width, reference.height);
    let columns = width.div_ceil(side);
    let mut worst = vec![Tile::default(); (columns * height.div_ceil(side)) as usize];
    let mut owners = vec![BTreeMap::<u64, u32>::new(); worst.len()];
    let mut things: BTreeMap<u64, Tile> = BTreeMap::new();
    let mut squares = 0.0_f64;
    for (at, light) in reference.light.iter().enumerate() {
        let (x, y) = (at as u32 % width, at as u32 / width);
        let tile = (y / side * columns + x / side) as usize;
        worst[tile].add(reference, fast, look, at);
        if let Some(point) = reference.points[at] {
            *owners[tile].entry(point.id).or_default() += 1;
            let thing = things.entry(point.id).or_insert_with(|| Tile {
                pixels: [x, y, x + 1, y + 1],
                thing: Some(point.id),
                ..Tile::default()
            });
            let [left, top, right, bottom] = thing.pixels;
            thing.pixels = [left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)];
            thing.add(reference, fast, look, at);
        }
        let off = shown(fast[0][at], look) - shown(*light, look);
        squares += f64::from(off.length_squared() / 3.0);
    }
    for (index, tile) in (0..).zip(&mut worst) {
        let [left, top] = [index % columns * side, index / columns * side];
        tile.pixels = [left, top, (left + side).min(width), (top + side).min(height)];
        let owner = owners[index as usize].iter().max_by_key(|(_, count)| **count);
        tile.thing = owner.map(|(id, _)| *id);
        tile.end();
    }
    things.values_mut().for_each(Tile::end);
    let sum = |light: &[Vec3]| light.iter().map(|it| f64::from(brightness(*it))).sum::<f64>();
    let brightness = sum(fast[0]) / sum(&reference.light).max(1e-9);
    let root = |of: fn(&Tile) -> f32| {
        let of_all: f64 = worst.iter().map(|it| f64::from(of(it)) * f64::from(it.count)).sum();
        (of_all / f64::from(width * height)).sqrt() as f32
    };
    let tiles = root(|it| it.levels * it.levels);
    let noise = root(|it| it.noise);
    worst.sort_by(|a, b| b.levels.total_cmp(&a.levels));
    Difference {
        brightness: brightness as f32,
        pixels: (squares / f64::from(width * height)).sqrt() as f32,
        tiles,
        noise,
        worst,
        things,
    }
}

/// The levels of a screen, from 0 to 255, that show a light with a look, as `finish.wgsl` does but for the
/// glow and for the detail of what is very bright, which read the pixels around.
pub fn shown(light: Vec3, look: Seen<'_>) -> Vec3 {
    let light = look.map_or(light, |(look, eye)| {
        let is_natural = is_natural(look);
        let light = graded(eye * light, look, is_natural);
        if is_natural { tone_naturally(light) } else { tone(light) }
    });
    Vec3::from(light.clamp(Vec3::ZERO, Vec3::ONE).to_array().map(encoded)) * 255.0
}

fn encoded(light: f32) -> f32 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

/// Pixel art, which is also vivid without `colors`, has to say so.
fn is_natural(look: &Look) -> bool {
    look.colors.unwrap_or(Colors::Natural) == Colors::Natural
}

fn graded(light: Vec3, look: &Look, is_natural: bool) -> Vec3 {
    let mut color = light * look.exposure * Vec3::from(look.tint);
    if look.contrast != 1.0 {
        if is_natural {
            let bright = brightness(color).max(0.000_001);
            color *= (bright / 0.18).powf(look.contrast - 1.0);
        } else {
            color = 0.18 * (color.max(Vec3::ZERO) / 0.18).powf(look.contrast);
        }
    }
    Vec3::splat(brightness(color)).lerp(color, look.saturation).max(Vec3::ZERO)
}

/// The curve of natural colours, with the numbers of `finish.wgsl`.
fn tone_naturally(light: Vec3) -> Vec3 {
    let shared = 0.12;
    let joined = light.lerp(Vec3::splat(brightness(light)), shared);
    let curved = joined.map(below_white);
    let apart = (curved - brightness(curved) * shared) / (1.0 - shared);
    let peak = light.max_element();
    let kept = light * (below_white(peak) / peak.max(0.0001));
    apart.lerp(kept, 0.6 / (1.0 + peak * peak / 16.0)).max(Vec3::ZERO)
}

fn below_white(light: f32) -> f32 {
    let (shoulder, most) = (0.7, 1.02);
    let room = most - shoulder;
    if light < shoulder {
        return light;
    }
    (most - room * room / (light + most - 2.0 * shoulder)).min(1.0)
}

/// The Khronos PBR Neutral tone curve.
fn tone(light: Vec3) -> Vec3 {
    let start = 0.8 - 0.04;
    let low = light.min_element();
    let base = light - if low < 0.08 { low - 6.25 * low * low } else { 0.04 };
    let peak = base.max_element();
    if peak < start {
        return base;
    }
    let room = 1.0 - start;
    let new_peak = 1.0 - room * room / (peak + room - start);
    let white = 1.0 - 1.0 / (0.15 * (peak - new_peak) + 1.0);
    (base * new_peak / peak).lerp(Vec3::splat(new_peak), white)
}
