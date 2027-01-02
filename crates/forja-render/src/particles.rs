use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash};
use std::ops::Range;

use forja_assets::in_parallel;
use forja_schema::{Effect, Matter, NEAR_METRES, Wind};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::coarse::Coarse;
use crate::device::Device;
use crate::flames;
use crate::frame::{item_bytes, to_bytes};
use crate::images::{Image, Images};
use crate::late::{LatePipeline, Shader};
use crate::layers::{Layers, layers};
use crate::order::Turn;
use crate::picture_device::PictureDevice;
use crate::shade::{Puff, shares_of_light};
use crate::sight::{Ball, Sight, mark_of};
use crate::view::{Stage, Views};
use crate::{Art, Frame, Item, PlacedEffect, RenderError};

const VERTICES: u32 = 4;
const BYTES_PER_PARTICLE: u64 = 108;
/// How fast hot air climbs over a fire a metre high, in metres per second. It grows with the square root
/// of the height.
const CLIMBS: f32 = 2.2;
/// Most particles of one picture.
pub(crate) const MAX_PICTURE_PARTICLES: usize = 200_000;

/// The alpha of the picture ends with the share of light that what is drawn over things lets through:
/// `steady.wgsl` keeps less of the last picture where that is little, and `clean.wgsl` less of the samples.
pub(crate) const LEAVES: wgpu::BlendState = wgpu::BlendState {
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    ..wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
};
/// Particles that a core of the processor computes at a time.
const BATCH: u32 = 2048;
/// The number that sorts the particles has their place in its lowest bits, then how near they are, then
/// whether they are small in a picture with [`Coarse`], and in the highest bit whether they are before
/// all the smoke that fills rooms.
const PLACE_BITS: u32 = 30;
const PLACES: u64 = (1 << PLACE_BITS) - 1;
const SMALL: u64 = 1 << 62;
const CLEAR: u64 = 1 << 63;
/// When all the large particles together cover the picture more times than this, the large ones are drawn with
/// a quarter of the pixels. It depends on the picture and never on the device.
const HEAVY: f32 = 6.0;
/// The share of the height of the picture under which a particle is small, and keeps every pixel.
const SMALL_SHARE: f32 = 0.03;
/// The same for those that count in [`HEAVY`]: with smaller ones, fewer pixels would be seen.
const LARGE_SHARE: f32 = 0.12;

/// Draws the effects that were loaded before. Nothing is kept from one picture to the next: where
/// each particle is depends only on the tick.
pub(crate) struct Particles {
    pipeline: LatePipeline,
    flat: LatePipeline,
    coarse: OnceCell<Coarse>,
    depths: wgpu::BindGroupLayout,
    images: Images,
    effects: BTreeMap<String, Layers>,
}

/// The particles of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    count: u32,
    /// When each one is drawn, in order.
    pub(crate) turns: Vec<Turn>,
    /// If the large ones are drawn with a quarter of the pixels, the large and the small ones before the
    /// smoke that fills rooms, and those after it.
    sides: Option<[[Range<u32>; 2]; 2]>,
    /// Those that follow one another with the same image, or without any.
    runs: Vec<(Range<u32>, wgpu::BindGroup)>,
    /// The ball around the particles of each effect, and a number that changes with them.
    effects: Vec<(Ball, u64)>,
}

/// What [`Particles::draw_coarse`] drew before the smoke that fills rooms and after it.
pub(crate) struct Drawn([Option<wgpu::BindGroup>; 2]);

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
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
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
        let source = concat!(include_str!("noise.wgsl"), include_str!("particle.wgsl"));
        let shader = Shader::new(device, "particles", Stage::source(source));
        let late = |stage| {
            let layouts = [&views.layout, &depths, &images.layout].map(Clone::clone);
            let device = device.clone();
            LatePipeline::new(&shader, move |shader| {
                create_pipeline(&device, &layouts, shader, stage)
            })
        };
        let (pipeline, flat) = (late(Stage::Around), late(Stage::Flat));
        let coarse = OnceCell::new();
        Self { pipeline, flat, coarse, depths, images, effects: BTreeMap::new() }
    }

    pub(crate) fn load(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        (art, views): (&Art, &Views),
    ) {
        if !art.effects.is_empty() {
            // Now and not with the first one, which may come in the middle of a game.
            LatePipeline::force(&self.pipeline);
            self.coarse.get_or_init(|| Coarse::new(device, views));
        }
        self.effects = layers(&art.effects);
        self.images.load(device, queue, art);
        if self.effects.values().any(Layers::has_flames) {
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
    /// With `sight`, that of the picture from the scene and its width over its height, those that cover
    /// much of it may be drawn with a quarter of the pixels.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        frame: &Frame,
        sight: Option<(Mat4, f32)>,
    ) -> Prepared {
        // Something that is not a particle may go between two of layer 0, but not between layers.
        let sight = sight.filter(|_| frame.effects.iter().all(|it| it.layer == 0));
        let mut shown = self.shown(&frame.effects, frame);
        shown.sort_by_key(|it| it.placed.effect.layer);
        let batches: Vec<(&Shown<'_>, Range<u32>)> = shown
            .iter()
            .flat_map(|it| {
                let count = it.effect.count;
                let starts = (0..count).step_by(BATCH as usize);
                starts.map(move |first| (it, first..first.saturating_add(BATCH).min(count)))
            })
            .collect();
        let born = in_parallel(&batches, |(it, some)| it.born(frame, some.clone(), sight));
        let covered: f32 = born.iter().map(|(_, covered)| covered).sum();
        let heavy = covered > HEAVY;
        let mut born = born.into_iter();
        let mut particles: Vec<Particle> = Vec::new();
        let mut order: Vec<u64> = Vec::new();
        let mut effects = Vec::new();
        // The layer of each one of `shown`, and how many particles it has.
        let mut in_layers: Vec<(i32, usize)> = Vec::new();
        // The place in `particles` after the last one of each layer, and its image.
        let mut ends: Vec<(usize, Option<&Image>)> = Vec::new();
        for it in &shown {
            let effect = &it.effect;
            let start = particles.len();
            for (batch, _) in born.by_ref().take(effect.count.div_ceil(BATCH) as usize) {
                let first = particles.len();
                let places = (first as u64..).zip(&batch);
                order.extend(places.map(|(place, (_, from_far))| from_far | place));
                particles.extend(batch.into_iter().map(|(particle, _)| particle));
            }
            let own = particles.get_mut(start..).unwrap_or_default();
            if effect.lit {
                shade(own, frame);
            }
            let image = self.images.of(effect);
            if let Some(image) = image.filter(|_| effect.made_of != Matter::Flames) {
                for particle in &mut *own {
                    particle.cells = image.cells_at(particle.look[1]);
                }
            }
            effects.extend(ball_around(own).map(|ball| (ball, it.mark())));
            ends.push((particles.len(), image));
            let count = particles.len().saturating_sub(start);
            match in_layers.last_mut() {
                Some((layer, all)) if *layer == it.placed.effect.layer => {
                    *all = all.saturating_add(count);
                }
                _ => in_layers.push((it.placed.effect.layer, count)),
            }
        }
        if !heavy {
            order.iter_mut().for_each(|it| *it &= !SMALL);
        }
        let place_of = |it: &u64| (it & PLACES) as usize;
        // Those of a layer are together, and go after those of the layers below.
        let mut turns = Vec::with_capacity(order.len());
        let mut left = order.as_mut_slice();
        for (layer, count) in in_layers {
            let (own, others) = left.split_at_mut(count.min(left.len()));
            own.sort_unstable();
            turns.extend(own.iter().map(|it| turn_of(*it, layer)));
            left = others;
        }
        let parts: Vec<&[u64]> = order.chunks(BATCH as usize).collect();
        let bytes = in_parallel(&parts, |part| {
            let sorted = part.iter().filter_map(|it| particles.get(place_of(it)));
            to_bytes(&sorted.flat_map(Particle::fields).collect::<Vec<f32>>())
        });
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particles"),
            contents: &bytes.concat(),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let small = |it: usize| u32::try_from(it).unwrap_or(u32::MAX);
        let count = small(order.len());
        let sides = heavy.then(|| {
            let until = |bits: u64| small(order.partition_point(|it| *it < bits));
            let [first, second, third] = [SMALL, CLEAR, CLEAR | SMALL].map(until);
            [[0..first, first..second], [second..third, third..count]]
        });
        let image_of = |it: &u64| {
            let layer = ends.partition_point(|(end, _)| *end <= place_of(it));
            ends.get(layer).and_then(|(_, image)| *image)
        };
        let has_images = ends.iter().any(|(_, image)| image.is_some());
        let same = |a: &u64, b: &u64| match (image_of(a), image_of(b)) {
            (Some(a), Some(b)) => std::ptr::eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let mut runs = Vec::new();
        let mut first = 0_u32;
        for run in order.chunk_by(|a, b| !has_images || same(a, b)) {
            let end = first.saturating_add(small(run.len()));
            let image = run.first().and_then(image_of);
            runs.push((first..end, self.images.bindings_of(image).clone()));
            first = end;
        }
        Prepared { places, runs, count, turns, sides, effects }
    }

    /// How many particles each effect of `frame` has alive, and the share of a picture with this `aspect`
    /// that they cover if nothing hides them, less if they are seen through. Nothing for one that was not
    /// loaded.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn count(&self, frame: &Frame, aspect: f32) -> Vec<Option<(usize, f32)>> {
        let matrix = crate::frame::view_projection(&frame.camera, aspect);
        let of = |placed: &PlacedEffect| {
            self.effects.get(&placed.emitter.effect)?;
            let alone = [placed.clone()];
            let shown = self.shown(&alone, frame);
            let born = shown.iter().flat_map(|it| {
                let all = 0..it.effect.count;
                all.filter_map(|index| particle(&it.effect, &it.placed, index, it.moment))
            });
            let shares = born.map(|it| it.share_of(matrix, aspect).0 * it.color[3].clamp(0.0, 1.0));
            let (count, seen_through) = shares.fold((0_usize, 1.0), |(count, left), share| {
                (count.saturating_add(1), left * (1.0 - share))
            });
            Some((count, 1.0 - seen_through))
        };
        frame.effects.iter().map(of).collect()
    }

    /// Each layer of `effects` that has started, with where it is.
    fn shown<'a>(&self, effects: &'a [PlacedEffect], frame: &Frame) -> Vec<Shown<'a>> {
        let mut shown = Vec::new();
        for placed in effects {
            let Some(layers) = self.effects.get(&placed.emitter.effect) else { continue };
            let Some(ticks) = frame.tick.checked_sub(placed.emitter.start) else { continue };
            let since = ticks as f64 * f64::from(frame.tick_seconds);
            let [width, _, depth] = placed.item.size;
            for (number, effect) in (0..).zip(layers.of_box(width.max(depth))) {
                let was_there = effect.begun && placed.emitter.start == 0;
                let before = if was_there { effect.life } else { -effect.wait };
                let seconds = since + f64::from(before);
                let moment = Moment { seconds, tick: frame.tick, tick_seconds: frame.tick_seconds };
                let placed = Placed::new(placed, &effect, number, frame.wind.as_ref());
                shown.push(Shown { effect, placed, moment });
            }
        }
        shown
    }

    /// Draws the large ones apart, if they cover much of a picture of `size`. `depth` has everything else.
    pub(crate) fn draw_coarse(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (view, stage): (&wgpu::BindGroup, Stage),
        prepared: &Prepared,
        (depth, size): (&wgpu::TextureView, (u32, u32)),
    ) -> Option<Drawn> {
        let (coarse, sides) = (self.coarse.get()?, prepared.sides.as_ref()?);
        let small = coarse.shrink(device, encoder, view, (depth, size));
        Some(Drawn(sides.each_ref().map(|[large, _]| {
            let draw = |pass: &mut wgpu::RenderPass<'_>| {
                pass.set_bind_group(0, view, &[]);
                self.draw(device, (pass, stage), (prepared, large.clone()), &small);
            };
            let sources = (depth, &small, size);
            (!large.is_empty()).then(|| coarse.draw(device, encoder, sources, draw))
        })))
    }

    /// Draws some that go together, a whole side of the smoke that fills rooms if [`Self::draw_coarse`]
    /// has `drawn` the large ones. The first group of bindings is already there.
    pub(crate) fn draw_part(
        &self,
        device: &wgpu::Device,
        (pass, stage): (&mut wgpu::RenderPass<'_>, Stage),
        (prepared, some): (&Prepared, Range<u32>),
        depth: &wgpu::TextureView,
        drawn: Option<&Drawn>,
    ) {
        let (Some(Drawn(drawn)), Some(coarse), Some(sides)) =
            (drawn, self.coarse.get(), &prepared.sides)
        else {
            return self.draw(device, (pass, stage), (prepared, some), depth);
        };
        for ([large, small], drawn) in sides.iter().zip(drawn) {
            if large.start >= some.start && small.end <= some.end {
                if let Some(drawn) = drawn {
                    coarse.join(pass, drawn);
                }
                self.draw(device, (pass, stage), (prepared, small.clone()), depth);
            }
        }
    }

    /// Draws some of them, or [`Prepared::all`]. The first group of bindings is already there.
    /// `depth` is that of the pass, which does not write it. Particles cast no shadow.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        (pass, stage): (&mut wgpu::RenderPass<'_>, Stage),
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
            pass.set_pipeline(if stage == Stage::Flat { &self.flat } else { &self.pipeline });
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
    /// The share of the picture that it covers, and that of its height that its width takes.
    fn share_of(&self, matrix: Mat4, aspect: f32) -> (f32, f32) {
        let middle = matrix.mul_vec4(self.centre.extend(1.0));
        // The second row says how much larger things are seen.
        let tall = self.size * matrix.row(1).truncate().length() / middle.w.max(NEAR_METRES) / 2.0;
        let longer = 1.0 + self.stretch.length();
        let [x, y] = [middle.x, middle.y].map(|it| (it / middle.w).abs());
        let half = tall * longer;
        if middle.w < -self.size || x > 1.0 + half * 2.0 / aspect || y > 1.0 + half * 2.0 {
            return (0.0, tall);
        }
        ((tall / aspect).min(1.0) * (tall * longer).min(1.0), tall)
    }

    /// In the order of the vertex attributes.
    fn fields(&self) -> [f32; 27] {
        let Self { centre, size, color, hides, look, other, matter, .. } = *self;
        let ([r, g, b, a], [noise, part, ragged, lit]) = (color, look);
        let ([sun, around, lamps], [cell, next, mixed]) = (self.reached, self.cells);
        let (Vec3 { x, y, z }, way) = (centre, self.stretch);
        let [red, green, blue] = other;
        [
            x, y, z, size, r, g, b, a, hides, noise, part, ragged, lit, way.x, way.y, way.z, sun,
            around, lamps, cell, next, mixed, self.angle, red, green, blue, matter,
        ]
    }
}

/// Sorts the particles of a layer by their turns. It has room for the place of each one.
fn number_of(turn: &Turn) -> u64 {
    let far = turn.away.to_bits();
    // The bits of a number grow with it, and shrink when it is negative.
    let near_last = if far >> 31 == 0 { !(far | 1 << 31) } else { far };
    let clear = if turn.is_clear { CLEAR } else { 0 };
    clear | u64::from(near_last) << PLACE_BITS
}

/// The turn of a particle, from the number that sorts it.
fn turn_of(number: u64, layer: i32) -> Turn {
    let near_last = (number >> PLACE_BITS) as u32;
    let far = if near_last >> 31 == 0 { !near_last & !(1 << 31) } else { near_last };
    Turn { layer, is_clear: number & CLEAR != 0, away: f32::from_bits(far) }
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
    fn new(from: &'a PlacedEffect, effect: &Effect, number: u64, wind: Option<&Wind>) -> Self {
        let mut item = from.item;
        item.size = item.size.map(|it| it * effect.within);
        let air = wind.map_or(Vec3::ZERO, |wind| {
            Vec3::from(wind.direction).normalize_or_zero() * (wind.speed * effect.wind)
        });
        if effect.above > 0.0 {
            // Over flames that lean, which are about twice as high.
            let up = Vec3::Y + air / (CLIMBS * (2.0 * effect.above).sqrt());
            item.position = (Vec3::from(item.position) + up * effect.above).into();
        }
        // The first one keeps the way that it always had.
        let seed = from.seed ^ number.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        Self { effect: from, item, seed, air, gusts: wind.map_or(0.0, |wind| wind.gusts) }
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

/// An effect in a picture.
struct Shown<'a> {
    effect: Effect,
    placed: Placed<'a>,
    moment: Moment,
}

impl Shown<'_> {
    /// Those of `some` that are alive, each with its number to sort them from far to near, which has room
    /// for its place, and how many times they cover the picture, if they have a `sight` of it.
    fn born(
        &self,
        frame: &Frame,
        some: Range<u32>,
        sight: Option<(Mat4, f32)>,
    ) -> (Vec<(Particle, u64)>, f32) {
        let mut covered = 0.0;
        let (effect, layer) = (&self.effect, self.placed.effect.layer);
        let born = some.filter_map(|index| particle(effect, &self.placed, index, self.moment));
        let numbered = born.map(|it| {
            let mut number = number_of(&Turn::new(frame, it.centre, layer));
            if let Some((matrix, aspect)) = sight {
                let (share, tall) = it.share_of(matrix, aspect);
                covered += if tall < LARGE_SHARE { 0.0 } else { share };
                number |= if tall < SMALL_SHARE { SMALL } else { 0 };
            }
            (it, number)
        });
        (numbered.collect(), covered)
    }

    /// A number that changes with its particles.
    fn mark(&self) -> u64 {
        let PlacedEffect { emitter, item, .. } = self.placed.effect;
        mark_of((
            &emitter.effect,
            self.placed.seed,
            item_bytes(item),
            self.moment.seconds.to_bits(),
        ))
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
    // The share of its height that its air climbs in each.
    const CLIMBED: f32 = 0.035;
    let slower = tall.max(0.001).sqrt();
    let along = (way + air / (CLIMBS * slower)).normalize_or(Vec3::Y);
    let count = flames::PICTURES as f32;
    let at = (puff.look[0] * 97.0).fract() * count + age * PACE / slower;
    let first = at.floor();
    Particle {
        centre: puff.centre + along * tall / 2.0,
        stretch: along * (tall / puff.size.max(0.0001) - 1.0),
        cells: [first % count, (first + 1.0) % count, at - first],
        reached: [at * CLIMBED, tall / puff.size.max(0.0001), 0.0],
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
    device: &Device,
    layouts: &[wgpu::BindGroupLayout; 3],
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("particles"),
        bind_group_layouts: &layouts.each_ref().map(Some),
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("particles"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: stage.options(),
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
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &stage.targets(Some(LEAVES)),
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

    #[test]
    fn particles_are_sorted_as_their_turns() {
        let near = [9.0, 2.5, 0.0, -0.5, -7.0];
        let turns = [false, true]
            .map(|is_clear| near.map(|away| Turn { layer: 3, is_clear, away }))
            .concat();
        let numbers: Vec<u64> = turns.iter().map(number_of).collect();
        assert!(numbers.is_sorted(), "{numbers:x?}");
        let again: Vec<Turn> = numbers.iter().map(|it| turn_of(it | SMALL | PLACES, 3)).collect();
        assert_eq!(again, turns);
    }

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
            with: Vec::new(),
            above: 0.0,
            within: 1.0,
            wait: 0.0,
            grows: false,
            begun: false,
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
        PlacedEffect { emitter, item, layer: 0, seed, trail: Vec::new() }
    }

    fn alive(effect: &Effect, placed: &PlacedEffect, seconds: f64) -> Vec<Particle> {
        let tick = (seconds * 100.0).round() as u64;
        let moment = Moment { seconds, tick, tick_seconds: 0.01 };
        let wind = Wind { direction: [1.0, 0.0, 0.0], speed: 2.0, gusts: 0.0 };
        let placed = Placed::new(placed, effect, 0, Some(&wind));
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
