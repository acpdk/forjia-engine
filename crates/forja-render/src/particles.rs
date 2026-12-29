use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash};
use std::ops::Range;

use forja_schema::{Effect, Matter, Wind};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::flames;
use crate::frame::{item_bytes, to_bytes};
use crate::images::{Image, Images};
use crate::ready::{Known, Layer, known};
use crate::shade::{Puff, shares_of_light};
use crate::sight::{Ball, Sight, mark_of};
use crate::smoke::may_hide;
use crate::view::{LatePipeline, Stage, Views};
use crate::{Art, Frame, Item, PlacedEffect, RenderError};

const VERTICES: u32 = 4;
const BYTES_PER_PARTICLE: u64 = 108;
/// How fast hot air climbs over a fire a metre high, in metres per second. It grows with the square root
/// of the height.
const CLIMBS: f32 = 2.2;
/// Most particles of one picture.
pub(crate) const MAX_PICTURE_PARTICLES: usize = 200_000;

/// Draws the effects that were loaded before. Nothing is kept from one picture to the next: where
/// each particle is depends only on the tick.
pub(crate) struct Particles {
    pipeline: LatePipeline,
    depths: wgpu::BindGroupLayout,
    images: Images,
    effects: BTreeMap<String, Known>,
}

/// The particles of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    count: u32,
    /// How many of them, the first, are drawn before the smoke that fills rooms.
    behind: u32,
    /// Those that follow one another with the same image, or without any.
    runs: Vec<(Range<u32>, wgpu::BindGroup)>,
    /// The ball around the particles of each effect, and a number that changes with them.
    effects: Vec<(Ball, u64)>,
}

/// A particle, whether it is before all the smoke that fills rooms, how far it is, and its image.
type Drawn<'a> = ((bool, f32), Particle, Option<&'a Image>);

/// One particle, in the order of the shader's vertex attributes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Particle {
    centre: Vec3,
    size: f32,
    color: [f32; 4],
    hides: f32,
    /// Where its noise is, the part of its life that has passed, how ragged it is and 1 when light
    /// falls on it.
    look: [f32; 4],
    /// The colour that a flame has where it is cold, or the fire of a blast.
    other: [f32; 3],
    /// What it is made of, as the shader counts it.
    matter: f32,
    /// The two cells of its image that are mixed and how much of the second, or -1 without image.
    cells: [f32; 3],
    /// How much it is turned in the picture, in radians.
    angle: f32,
    /// Its way, as long as the times that it is longer than wide, less 1.
    stretch: Vec3,
    /// How much of the light of the sun, of what is around and of the lamps reaches it through
    /// the others.
    reached: [f32; 3],
}

impl Particles {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let depths = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particles"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let images = Images::new(device);
        let pipeline = {
            let layouts = [&views.layout, &depths, &images.layout].map(Clone::clone);
            let device = device.clone();
            LatePipeline::new(Box::new(move || create_pipeline(&device, &layouts)))
        };
        Self { pipeline, depths, images, effects: BTreeMap::new() }
    }

    pub(crate) fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: &Art) {
        if !art.effects.is_empty() || !art.ready_effects.is_empty() {
            // Now and not with the first one, which may come in the middle of a game.
            LatePipeline::force(&self.pipeline);
        }
        self.effects = known(&art.effects, &art.ready_effects);
        self.images.load(device, queue, art);
        if self.effects.values().any(Known::has_flames) {
            self.images.load_flames(device, queue, &art.shapes);
        }
    }

    /// Refuses a picture that would keep the computer busy for too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let effects = frame.effects.iter().filter_map(|it| self.effects.get(&it.emitter.effect));
        let count = effects.fold(0_usize, |sum, effect| sum.saturating_add(effect.count()));
        if count > MAX_PICTURE_PARTICLES { Err(RenderError::TooManyParticles) } else { Ok(()) }
    }

    /// From far to near, because each one is mixed with what is behind.
    pub(crate) fn prepare(&self, device: &wgpu::Device, frame: &Frame) -> Prepared {
        let mut particles: Vec<Drawn<'_>> = Vec::new();
        let mut effects = Vec::new();
        for placed in &frame.effects {
            let Some(known) = self.effects.get(&placed.emitter.effect) else { continue };
            let ticks = frame.tick.checked_sub(placed.emitter.start);
            let Some(ticks) = ticks else { continue };
            let since = ticks as f64 * f64::from(frame.tick_seconds);
            let [width, _, depth] = placed.item.size;
            for (number, layer) in (0..).zip(known.layers(width.max(depth))) {
                let seconds = since - f64::from(layer.wait);
                let moment = Moment { seconds, tick: frame.tick, tick_seconds: frame.tick_seconds };
                let effect = &layer.effect;
                let placed = Placed::new(placed, &layer, number, frame.wind.as_ref());
                let mut born: Vec<Particle> = (0..effect.count)
                    .filter_map(|index| particle(effect, &placed, index, moment))
                    .collect();
                if effect.lit {
                    shade(&mut born, frame);
                }
                let bytes = item_bytes(&placed.item);
                let name = &placed.effect.emitter.effect;
                let mark = mark_of((name, number, placed.seed, bytes, seconds.to_bits()));
                effects.extend(ball_around(&born).map(|ball| (ball, mark)));
                let image = self.images.of(effect);
                if let Some(image) = image.filter(|_| effect.made_of != Matter::Flames) {
                    for particle in &mut born {
                        particle.cells = image.cells_at(particle.look[1]);
                    }
                }
                let away = |it: &Particle| frame.distance(it.centre.to_array());
                let is_clear = |it: &Particle| !may_hide(frame, it.centre);
                particles.extend(born.iter().map(|it| ((is_clear(it), away(it)), *it, image)));
            }
        }
        // Without smoke that fills rooms all are clear, so only the distance counts.
        particles.sort_by(|((a, far), ..), ((b, near), ..)| a.cmp(b).then(near.total_cmp(far)));
        let numbers: Vec<f32> = particles.iter().flat_map(|(_, it, _)| it.fields()).collect();
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particles"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let behind = particles.partition_point(|((is_clear, _), ..)| !is_clear);
        let [count, behind] =
            [particles.len(), behind].map(|it| u32::try_from(it).unwrap_or(u32::MAX));
        let same = |(.., a): &Drawn<'_>, (.., b): &Drawn<'_>| match (a, b) {
            (Some(a), Some(b)) => std::ptr::eq(*a, *b),
            (None, None) => true,
            _ => false,
        };
        let mut runs = Vec::new();
        let mut first = 0_u32;
        for run in particles.chunk_by(same) {
            let end = first.saturating_add(u32::try_from(run.len()).unwrap_or(u32::MAX));
            let image = run.first().and_then(|(.., image)| *image);
            runs.push((first..end, self.images.bindings_of(image).clone()));
            first = end;
        }
        Prepared { places, runs, count, behind, effects }
    }

    /// Draws some of them, or [`Prepared::all`]. The first group of bindings is already there.
    /// `depth` is that of the pass, which does not write it. Particles cast no shadow.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        (prepared, some): (&Prepared, Range<u32>),
        depth: &wgpu::TextureView,
    ) {
        if !some.is_empty() {
            let depth = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particles"),
                layout: &self.depths,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(depth),
                }],
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(1, &depth, &[]);
            pass.set_vertex_buffer(0, prepared.places.slice(..));
            for (places, image) in &prepared.runs {
                let places = places.start.max(some.start)..places.end.min(some.end);
                if !places.is_empty() {
                    pass.set_bind_group(2, image, &[]);
                    pass.draw(0..VERTICES, places);
                }
            }
        }
    }
}

impl Prepared {
    pub(crate) fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub(crate) fn all(&self) -> Range<u32> {
        0..self.count
    }

    /// Those that some smoke may hide, and those before all of it.
    pub(crate) fn around_smoke(&self) -> [Range<u32>; 2] {
        [0..self.behind, self.behind..self.count]
    }

    /// Whether some may be seen.
    pub(crate) fn are_seen(&self, sight: &Sight) -> bool {
        self.effects.iter().any(|(ball, _)| sight.sees(*ball))
    }

    /// Adds to `hasher` those in sight.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        for (_, mark) in self.effects.iter().filter(|(ball, _)| sight.sees(*ball)) {
            mark.hash(hasher);
        }
    }
}

/// The ball around some particles, or nothing without them.
fn ball_around(particles: &[Particle]) -> Option<Ball> {
    let first = particles.first()?.centre;
    let corners = particles.iter().fold((first, first), |(low, high), it| {
        let reach = it.size * (1.0 + it.stretch.length());
        (low.min(it.centre - reach), high.max(it.centre + reach))
    });
    let (low, high) = corners;
    Some(Ball { middle: (low + high) / 2.0, radius: low.distance(high) / 2.0 })
}

impl Particle {
    fn fields(&self) -> impl Iterator<Item = f32> {
        let place = self.centre.extend(self.size).to_array();
        place
            .into_iter()
            .chain(self.color)
            .chain([self.hides])
            .chain(self.look)
            .chain(self.stretch.to_array())
            .chain(self.reached)
            .chain(self.cells)
            .chain([self.angle])
            .chain(self.other)
            .chain([self.matter])
    }
}

/// Where the particles of a layer are born.
struct Placed<'a> {
    effect: &'a PlacedEffect,
    item: Item,
    seed: u64,
    /// The speed of the air that moves them, and how much it changes.
    air: Vec3,
    gusts: f32,
}

impl<'a> Placed<'a> {
    /// `number` is that of the layer.
    fn new(effect: &'a PlacedEffect, layer: &Layer, number: u64, wind: Option<&Wind>) -> Self {
        let mut item = effect.item;
        item.size = item.size.map(|it| it * layer.within);
        let air = wind.map_or(Vec3::ZERO, |wind| {
            Vec3::from(wind.direction).normalize_or_zero() * (wind.speed * layer.effect.wind)
        });
        if layer.above > 0.0 {
            // Over flames that lean, which are about twice as high.
            let up = Vec3::Y + air / (CLIMBS * (2.0 * layer.above).sqrt());
            item.position = (Vec3::from(item.position) + up * layer.above).into();
        }
        // The first one keeps the way that it always had.
        let seed = effect.seed ^ number.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        Self { effect, item, seed, air, gusts: wind.map_or(0.0, |wind| wind.gusts) }
    }

    /// The air at some seconds of the game. Gusts are some metres long and go with it.
    #[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
    fn air_at(&self, seconds: f64) -> Vec3 {
        if self.air == Vec3::ZERO {
            return Vec3::ZERO;
        }
        let along = self.air.normalize_or_zero().dot(Vec3::from(self.item.position));
        let gone = seconds * f64::from(self.air.length()) - f64::from(along);
        let wave = |metres: f64| (gone / metres).fract() as f32 * TAU;
        self.air * (1.0 + self.gusts * 0.4 * (wave(6.1).sin() + wave(3.7).sin()))
    }
}

/// When a picture is.
#[derive(Clone, Copy)]
struct Moment {
    /// Since the effect started.
    seconds: f64,
    tick: u64,
    tick_seconds: f32,
}

/// Each particle gives shade to those behind it. The one of the lamps is that of the strongest.
fn shade(particles: &mut [Particle], frame: &Frame) {
    let Some(ball) = ball_around(particles) else { return };
    let puffs: Vec<Puff> = particles
        .iter()
        .map(|it| Puff { centre: it.centre, size: it.size, hides: it.color[3] * it.hides })
        .collect();
    let lamps = frame.lamps.iter().map(|it| {
        let toward = Vec3::from(it.item.position) - ball.middle;
        let light = Vec3::from(it.lamp.color).max_element() / toward.length_squared().max(0.01);
        (light, toward)
    });
    let lamp = lamps.max_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, toward)| toward);
    let ways = [Vec3::from(frame.sun.direction), Vec3::Y, lamp.unwrap_or(Vec3::Y)];
    for (number, way) in ways.into_iter().enumerate() {
        let shares = shares_of_light(&puffs, way.normalize_or(Vec3::Y));
        for (particle, share) in particles.iter_mut().zip(shares) {
            if let Some(reached) = particle.reached.get_mut(number) {
                *reached = share;
            }
        }
    }
}

/// Where the item was `age` seconds before `moment`, and how it was turned.
fn place_at_birth(placed: &Placed<'_>, moment: Moment, age: f32) -> (Vec3, Quat) {
    let item = &placed.item;
    let now = (Vec3::from(item.position), Quat::from_array(item.rotation));
    let born = moment.tick as f64 - f64::from(age / moment.tick_seconds);
    let after = placed.effect.trail.partition_point(|it| it.tick as f64 <= born);
    let place = |at: usize| {
        let past = placed.effect.trail.get(at)?;
        Some((Vec3::from(past.position), Quat::from_array(past.rotation), past.tick as f64))
    };
    let Some(before) = after.checked_sub(1).and_then(place).or_else(|| place(0)) else {
        return now;
    };
    let Some(next) = place(after) else { return (before.0, before.1) };
    let part = ((born - before.2) / (next.2 - before.2).max(1.0)).clamp(0.0, 1.0) as f32;
    (before.0.lerp(next.0, part), before.1.slerp(next.1, part))
}

/// The way of a particle after `age` seconds, from where it was born with the speed `start`, in `air`
/// that moves.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn travel(effect: &Effect, (start, air): (Vec3, Vec3), age: f32) -> Vec3 {
    let gravity = Vec3::from(effect.gravity);
    let slowed = effect.drag * age;
    // Below this the exact formula loses its digits, and the air has done nothing yet.
    if slowed < 0.01 {
        return start * age + gravity * age * age / 2.0;
    }
    // How long it would take at its first speed.
    let as_if = (1.0 - (-slowed).exp()) / effect.drag;
    start * as_if + (gravity / effect.drag + air) * (age - as_if)
}

/// How much a particle is turned after `age` seconds. `chances` say how it starts and how fast it
/// turns, and to which side.
fn angle_of(effect: &Effect, age: f32, [start, turn]: [f32; 2]) -> f32 {
    let [slowest, fastest] = effect.spin;
    if fastest == 0.0 {
        return 0.0;
    }
    let speed = mix(slowest, fastest, (turn * 2.0).fract()).to_radians();
    start * TAU + if turn < 0.5 { speed * age } else { -speed * age }
}

/// How far the turns of the air take what would be at `place`, for a `swirl` of a metre. The same
/// air moves all the effects, so smoke follows its flames. It is a sum of waves that only move
/// things to their sides, and thus never brings them together in lumps.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn swirl(place: Vec3, seconds: f32) -> Vec3 {
    // The way of each wave, turns for each metre, how far it moves and turns for each second.
    const WAVES: [(Vec3, f32, f32, f32); 5] = [
        (Vec3::new(0.36, 0.48, 0.8), 0.13, 0.55, 0.11),
        (Vec3::new(-0.6, 0.64, 0.48), 0.22, 0.35, -0.17),
        (Vec3::new(0.8, 0.6, 0.0), 0.37, 0.22, 0.23),
        (Vec3::new(0.0, 0.8, -0.6), 0.61, 0.14, -0.31),
        (Vec3::new(-0.48, 0.36, 0.8), 1.03, 0.08, 0.43),
    ];
    let waves = WAVES.iter().map(|(way, turns, far, speed)| {
        let (sin, cos) = ((way.dot(place) * turns + seconds * speed) * TAU).sin_cos();
        let side = way.any_orthonormal_vector();
        (side * sin + way.cross(side) * cos) * *far
    });
    waves.sum()
}

/// Particle number `index` at `moment`, if it is alive.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn particle(effect: &Effect, placed: &Placed<'_>, index: u32, moment: Moment) -> Option<Particle> {
    let life = f64::from(effect.life);
    let wait = if effect.once { 0.0 } else { life * f64::from(index) / f64::from(effect.count) };
    let lives = (moment.seconds - wait) / life;
    if lives < 0.0 || (effect.once && lives >= 1.0) {
        return None;
    }
    // Each time that it is born again it takes another way.
    let mut random = Random::new([placed.seed, u64::from(index), lives.floor() as u64]);
    let part = lives.fract() as f32;
    let age = part * effect.life;
    let item = &placed.item;
    let (middle, turn) = place_at_birth(placed, moment, age);
    let within = Vec3::from_array([(); 3].map(|()| random.next() - 0.5)) * Vec3::from(item.size);

    let straight = Vec3::from(effect.direction).normalize_or(Vec3::Y);
    let up = mix(1.0, effect.spread.to_radians().cos(), random.next());
    let (sin, cos) = (random.next() * TAU).sin_cos();
    let aside = (1.0 - up * up).max(0.0).sqrt();
    let way = Quat::from_rotation_arc(Vec3::Y, straight) * Vec3::new(cos * aside, up, sin * aside);
    let [slowest, fastest] = effect.speed;
    let start = turn * way * mix(slowest, fastest, random.next());
    let from = middle + turn * within;
    // The air is the same again after an hour, or its waves would lose their digits.
    let seconds = (moment.tick as f64 * f64::from(moment.tick_seconds) % 3600.0) as f32;
    let air = placed.air_at(moment.tick as f64 * f64::from(moment.tick_seconds) - f64::from(age));
    let way_at = |age: f32| {
        let straight = travel(effect, (start, air), age);
        if effect.swirl == 0.0 {
            return straight;
        }
        // The air takes some time to move it.
        let part = age / effect.life;
        let air = swirl((from + straight) / effect.swirl, seconds);
        straight + air * effect.swirl * part * (2.0 - part)
    };
    let moved = way_at(age);
    let going = (way_at(age + 0.001 * effect.life) - moved).normalize_or_zero();

    let between = |[first, last]: [f32; 2]| mix(first, last, part);
    let [first, last] = effect.color.map(Vec3::from);
    let own = Vec3::from(item.color);
    let color = match effect.made_of {
        Matter::Puffs => first.lerp(last, part),
        Matter::Flames => first,
        Matter::Blast => last,
    };
    let puff = Particle {
        centre: from + moved,
        size: between(effect.size),
        color: (color * own).extend(between(effect.opacity)).to_array(),
        hides: if effect.adds_light { 0.0 } else { 1.0 },
        stretch: going * (effect.stretch - 1.0),
        angle: angle_of(effect, age, [random.next(), random.next()]),
        look: [random.next(), part, effect.ragged, if effect.lit { 1.0 } else { 0.0 }],
        reached: [1.0; 3],
        cells: [-1.0, -1.0, 0.0],
        other: (if effect.made_of == Matter::Blast { first } else { last } * own).to_array(),
        matter: f32::from(effect.made_of as u8),
    };
    if effect.made_of != Matter::Flames {
        return Some(puff);
    }
    let air = placed.air_at(f64::from(seconds));
    let tall = 2.0 * puff.size * effect.stretch;
    Some(flame(puff, (turn * way, air), tall, age))
}

/// A particle as a flame `tall` metres high that stands where it is and goes along `way`, in `air` that
/// moves. `puff.look` says from which picture it starts.
fn flame(puff: Particle, (way, air): (Vec3, Vec3), tall: f32, age: f32) -> Particle {
    // Pictures in a second of a flame a metre high.
    const PACE: f32 = 45.0;
    let slower = tall.max(0.001).sqrt();
    let along = (way + air / (CLIMBS * slower)).normalize_or(Vec3::Y);
    let count = flames::PICTURES as f32;
    let at = (puff.look[0] * 97.0).fract() * count + age * PACE / slower;
    let first = at.floor();
    Particle {
        centre: puff.centre + along * tall / 2.0,
        stretch: along * (tall / puff.size.max(0.0001) - 1.0),
        cells: [first % count, (first + 1.0) % count, at - first],
        ..puff
    }
}

fn mix(first: f32, last: f32, part: f32) -> f32 {
    first + (last - first) * part
}

/// SplitMix64: the same numbers for the same start, on every system.
struct Random(u64);

impl Random {
    fn new(parts: [u64; 3]) -> Self {
        parts.into_iter().fold(Self(0), |mut random, part| {
            random.0 ^= part;
            Self(random.next_bits())
        })
    }

    fn next_bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let bits = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ (bits >> 31)
    }

    /// From 0 to 1, without 1.
    fn next(&mut self) -> f32 {
        (self.next_bits() >> 40) as f32 / 16_777_216.0
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layouts: &[wgpu::BindGroupLayout; 3],
) -> wgpu::RenderPipeline {
    let shader = Stage::compile(
        device,
        "particles",
        concat!(include_str!("noise.wgsl"), include_str!("particle.wgsl")),
    );
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("particles"),
        bind_group_layouts: &layouts.each_ref().map(Some),
        immediate_size: 0,
    });
    let stage = Stage::Picture;
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("particles"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_PARTICLE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32, 2 => Float32x4, 3 => Float32, 4 => Float32x4, 5 => Float32x3,
                    6 => Float32x3, 7 => Float32x4, 8 => Float32x4
                ],
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: stage.depth(false),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: Default::default(),
            targets: &stage.targets(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use forja_schema::{Emitter, Shape};

    use super::*;
    use crate::PastPlace;

    fn effect() -> Effect {
        Effect {
            count: 100,
            life: 2.0,
            once: false,
            direction: [0.0, 1.0, 0.0],
            spread: 0.0,
            speed: [3.0, 3.0],
            gravity: [0.0; 3],
            size: [1.0, 3.0],
            color: [[1.0; 3], [0.0; 3]],
            opacity: [1.0, 0.0],
            adds_light: false,
            ragged: 0.0,
            stretch: 1.0,
            lit: false,
            drag: 0.0,
            swirl: 0.0,
            trail: false,
            image: None,
            spin: [0.0; 2],
            made_of: Matter::Puffs,
            wind: 0.0,
        }
    }

    fn placed(seed: u64) -> PlacedEffect {
        let item = Item {
            id: 0,
            shape: Shape::Box,
            position: [0.0; 3],
            rotation: Quat::IDENTITY.to_array(),
            size: [0.001; 3],
            color: [1.0; 3],
        };
        let emitter = Emitter { effect: "a".to_string(), start: 0 };
        PlacedEffect { emitter, item, seed, trail: Vec::new() }
    }

    fn alive(effect: &Effect, placed: &PlacedEffect, seconds: f64) -> Vec<Particle> {
        let tick = (seconds * 100.0).round() as u64;
        let moment = Moment { seconds, tick, tick_seconds: 0.01 };
        let layer = Layer { effect: effect.clone(), within: 1.0, above: 0.0, wait: 0.0 };
        let wind = Wind { direction: [1.0, 0.0, 0.0], speed: 2.0, gusts: 0.0 };
        let placed = Placed::new(placed, &layer, 0, Some(&wind));
        (0..effect.count).filter_map(|index| particle(effect, &placed, index, moment)).collect()
    }

    #[test]
    fn particles_are_born_one_after_another_without_end_or_all_at_once() {
        let mut effect = effect();
        let count = |effect: &Effect, seconds| alive(effect, &placed(1), seconds).len();
        assert_eq!([0.0, 0.999, 2.0, 1000.0].map(|it| count(&effect, it)), [1, 50, 100, 100]);
        effect.once = true;
        assert_eq!([0.0, 1.0, 1.99, 2.0].map(|it| count(&effect, it)), [100, 100, 100, 0]);
    }

    #[test]
    fn a_particle_moves_grows_and_fades_with_its_age() {
        let mut effect = Effect { count: 1, gravity: [0.0, -4.0, 0.0], ..effect() };
        let at = |effect: &Effect, seconds| alive(effect, &placed(1), seconds)[0];
        let half = at(&effect, 1.0);
        assert!(half.centre.distance(Vec3::Y) < 0.01, "3 up and 2 down: {half:?}");
        assert_eq!((half.size, half.color), (2.0, [0.5; 4]));
        effect.direction = [2.0, 0.0, 0.0];
        assert!(at(&effect, 1.0).centre.distance(Vec3::new(3.0, -2.0, 0.0)) < 0.01);
    }

    #[test]
    fn the_air_slows_a_particle_to_a_steady_speed() {
        let thrown = Effect { drag: 2.0, gravity: [4.0, 0.0, 0.0], life: 60.0, ..effect() };
        let at = |age| travel(&thrown, (Vec3::Y * 3.0, Vec3::ZERO), age);
        assert!(at(40.0).distance(Vec3::new(79.0, 1.5, 0.0)) < 0.01, "{}", at(40.0));
        // Almost no air is as none.
        let light = Effect { drag: 0.009, ..thrown.clone() };
        let none = Effect { drag: 0.0, ..thrown };
        let [a, b] = [&light, &none].map(|it| travel(it, (Vec3::Y * 3.0, Vec3::ZERO), 1.2));
        assert!(a.distance(b) < 0.03, "{a} {b}");
    }

    #[test]
    fn turns_of_the_air_take_away_the_old_and_not_the_young() {
        let still = Effect { once: true, spread: 20.0, ..effect() };
        let moved = Effect { swirl: 0.5, ..still.clone() };
        let away = |seconds| {
            let [a, b] = [&still, &moved].map(|it| alive(it, &placed(1), seconds));
            let pairs = a.iter().zip(&b).map(|(a, b)| a.centre.distance(b.centre));
            pairs.fold(0.0, f32::max)
        };
        assert_eq!(away(0.0), 0.0);
        assert!((0.1..1.0).contains(&away(1.9)), "{}", away(1.9));
        assert!(away(0.1) < away(1.9) / 3.0, "{}", away(0.1));
    }

    #[test]
    fn particles_turn_to_both_sides_at_their_speed() {
        let turning = Effect { spin: [90.0, 180.0], once: true, ..effect() };
        let [a, b] = [0.0, 1.0].map(|seconds| alive(&turning, &placed(1), seconds));
        let turned = a.iter().zip(&b).map(|(a, b)| (b.angle - a.angle).to_degrees());
        let (right, left): (Vec<f32>, Vec<f32>) = turned.partition(|it| *it > 0.0);
        assert!(right.len() > 30 && left.len() > 30);
        assert!(right.iter().chain(&left).all(|it| (89.9..180.1).contains(&it.abs())));
        assert!(alive(&effect(), &placed(1), 1.0).iter().all(|it| it.angle == 0.0));
    }

    #[test]
    fn a_trail_stays_where_the_entity_was() {
        let still = Effect { speed: [0.0; 2], count: 4, ..effect() };
        let mut placed = placed(1);
        placed.item.position = [8.0, 0.0, 0.0];
        // It goes a metre each half a second, and stops after four.
        let past =
            |tick, x| PastPlace { tick, position: [x, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] };
        placed.trail = vec![past(0, 4.0), past(200, 8.0)];
        let mut places: Vec<f32> =
            alive(&still, &placed, 2.0).iter().map(|it| it.centre.x).collect();
        places.sort_by(f32::total_cmp);
        assert_eq!(places.iter().map(|x| x.round()).collect::<Vec<_>>(), [5.0, 6.0, 7.0, 8.0]);
        let later = alive(&still, &placed, 3.9);
        assert!(later.iter().all(|it| it.centre.x > 7.7), "{later:?}");
    }

    #[test]
    fn particles_stay_within_their_spread_and_their_box() {
        let effect = Effect { once: true, count: 1000, spread: 30.0, ..effect() };
        let angles = alive(&effect, &placed(1), 1.0);
        let angles: Vec<f32> = angles.iter().map(|it| it.centre.angle_between(Vec3::Y)).collect();
        let widest = angles.iter().copied().fold(0.0, f32::max).to_degrees();
        assert!((28.0..30.1).contains(&widest), "{widest}");
        let mut wide = placed(1);
        wide.item.size = [4.0, 2.0, 0.0];
        let born = alive(&effect, &wide, 0.0);
        let most = born.iter().fold(Vec3::ZERO, |most, it| most.max(it.centre.abs()));
        assert!(most.cmple(Vec3::new(2.0, 1.0, 0.0)).all() && most.x > 1.9, "{most}");
    }

    #[test]
    fn the_same_tick_shows_the_same_particles_and_each_place_its_own() {
        let effect = Effect { spread: 180.0, ..effect() };
        let now = alive(&effect, &placed(1), 7.3);
        assert_eq!(now, alive(&effect, &placed(1), 7.3));
        assert_ne!(now, alive(&effect, &placed(2), 7.3));
        // Two seconds later all are at the same age, but went another way.
        assert_ne!(now[0].centre, alive(&effect, &placed(1), 9.3)[0].centre);
    }

    #[test]
    fn random_numbers_match_the_published_ones() {
        let mut random = Random(1_234_567);
        let found = [(); 2].map(|()| random.next_bits());
        assert_eq!(found, [6_457_827_717_110_365_317, 3_203_168_211_198_807_973]);
    }
}
