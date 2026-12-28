use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash};
use std::ops::Range;

use forja_schema::Effect;
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::frame::{item_bytes, to_bytes};
use crate::sight::{Ball, Sight, mark_of};
use crate::smoke::may_hide;
use crate::view::{Stage, Views};
use crate::{Art, Frame, PlacedEffect, RenderError};

const VERTICES: u32 = 4;
const BYTES_PER_PARTICLE: u64 = 64;
/// Most particles of one picture.
pub(crate) const MAX_PICTURE_PARTICLES: usize = 200_000;

/// Draws the effects that were loaded before. Nothing is kept from one picture to the next: where
/// each particle is depends only on the tick.
pub(crate) struct Particles {
    pipeline: wgpu::RenderPipeline,
    depths: wgpu::BindGroupLayout,
    effects: BTreeMap<String, Effect>,
}

/// The particles of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    count: u32,
    /// How many of them, the first, are drawn before the smoke that fills rooms.
    behind: u32,
    /// The ball around the particles of each effect, and a number that changes with them.
    effects: Vec<(Ball, u64)>,
}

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
    /// Its way, as long as the times that it is longer than wide, less 1.
    stretch: Vec3,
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
        Self { pipeline: create_pipeline(device, views, &depths), depths, effects: BTreeMap::new() }
    }

    pub(crate) fn load(&mut self, art: &Art) {
        self.effects = art.effects.clone();
    }

    /// Refuses a picture that would keep the computer busy for too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let effects = frame.effects.iter().filter_map(|it| self.effects.get(&it.emitter.effect));
        let count = effects.fold(0_usize, |sum, effect| sum.saturating_add(effect.count as usize));
        if count > MAX_PICTURE_PARTICLES { Err(RenderError::TooManyParticles) } else { Ok(()) }
    }

    /// From far to near, because each one is mixed with what is behind.
    pub(crate) fn prepare(&self, device: &wgpu::Device, frame: &Frame) -> Prepared {
        let mut particles = Vec::new();
        let mut effects = Vec::new();
        for placed in &frame.effects {
            let Some(effect) = self.effects.get(&placed.emitter.effect) else { continue };
            let ticks = frame.tick.checked_sub(placed.emitter.start);
            let Some(ticks) = ticks else { continue };
            let seconds = ticks as f64 * f64::from(frame.tick_seconds);
            let born: Vec<Particle> = (0..effect.count)
                .filter_map(|index| particle(effect, placed, index, seconds))
                .collect();
            let bytes = item_bytes(&placed.item);
            let mark = mark_of((&placed.emitter.effect, placed.seed, bytes, seconds.to_bits()));
            effects.extend(ball_around(&born).map(|ball| (ball, mark)));
            particles.extend(born.iter().map(|it| {
                let is_clear = !may_hide(frame, it.centre);
                (is_clear, frame.distance(it.centre.to_array()), *it)
            }));
        }
        // Without smoke all are clear, so only the distance counts.
        particles.sort_by(|(a, far, _), (b, near, _)| a.cmp(b).then(near.total_cmp(far)));
        let numbers: Vec<f32> = particles.iter().flat_map(|(.., it)| it.fields()).collect();
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particles"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let behind = particles.partition_point(|(is_clear, ..)| !is_clear);
        let [count, behind] =
            [particles.len(), behind].map(|it| u32::try_from(it).unwrap_or(u32::MAX));
        Prepared { places, count, behind, effects }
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
            pass.draw(0..VERTICES, some);
        }
    }
}

impl Prepared {
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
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
    }
}

/// Particle number `index` when the effect has lasted `seconds`, if it is alive.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn particle(effect: &Effect, placed: &PlacedEffect, index: u32, seconds: f64) -> Option<Particle> {
    let life = f64::from(effect.life);
    let wait = if effect.once { 0.0 } else { life * f64::from(index) / f64::from(effect.count) };
    let lives = (seconds - wait) / life;
    if lives < 0.0 || (effect.once && lives >= 1.0) {
        return None;
    }
    // Each time that it is born again it takes another way.
    let mut random = Random::new([placed.seed, u64::from(index), lives.floor() as u64]);
    let part = lives.fract() as f32;
    let age = part * effect.life;
    let item = &placed.item;
    let turn = Quat::from_array(item.rotation);
    let within = Vec3::from_array([(); 3].map(|()| random.next() - 0.5)) * Vec3::from(item.size);

    let straight = Vec3::from(effect.direction).normalize_or(Vec3::Y);
    let up = mix(1.0, effect.spread.to_radians().cos(), random.next());
    let (sin, cos) = (random.next() * std::f32::consts::TAU).sin_cos();
    let aside = (1.0 - up * up).max(0.0).sqrt();
    let way = Quat::from_rotation_arc(Vec3::Y, straight) * Vec3::new(cos * aside, up, sin * aside);
    let [slowest, fastest] = effect.speed;
    let start = turn * way * mix(slowest, fastest, random.next());
    let gravity = Vec3::from(effect.gravity);
    let (moved, fallen) = (start * age, gravity * age * age / 2.0);
    let going = (start + gravity * age).normalize_or_zero();

    let between = |[first, last]: [f32; 2]| mix(first, last, part);
    let [first, last] = effect.color.map(Vec3::from);
    let color = first.lerp(last, part) * Vec3::from(item.color);
    Some(Particle {
        centre: Vec3::from(item.position) + turn * within + moved + fallen,
        size: between(effect.size),
        color: color.extend(between(effect.opacity)).to_array(),
        hides: if effect.adds_light { 0.0 } else { 1.0 },
        stretch: going * (effect.stretch - 1.0),
        look: [random.next(), part, effect.ragged, if effect.lit { 1.0 } else { 0.0 }],
    })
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
    views: &Views,
    depths: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = Stage::compile(device, "particles", include_str!("particle.wgsl"));
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("particles"),
        bind_group_layouts: &[Some(&views.layout), Some(depths)],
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
                    0 => Float32x3, 1 => Float32, 2 => Float32x4, 3 => Float32, 4 => Float32x4, 5 => Float32x3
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
    use crate::Item;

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
        PlacedEffect { emitter, item, seed }
    }

    fn alive(effect: &Effect, placed: &PlacedEffect, seconds: f64) -> Vec<Particle> {
        (0..effect.count).filter_map(|index| particle(effect, placed, index, seconds)).collect()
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
