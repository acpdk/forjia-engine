use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use forja_schema::{Hair, HairGuide, even_directions};
use glam::{Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::PlacedHair;
use crate::device::Device;
use crate::frame::to_bytes;
use crate::past::Past;
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::view::{LatePipeline, Stage, Views};

/// How many hairs, one over another, cover what is under them.
const LAYERS: f32 = 5.0;
/// Metres around long hair: around a neck.
const AROUND: f32 = 0.5;
/// The narrowest hair in pixels. Thinner ones would be broken lines.
const NARROWEST: f32 = 1.3;
/// Fewest and most hairs drawn of an entity in shadows and reflections, which are coarser.
const FEW: u32 = 500;
const COARSE: u32 = 4_000;
/// Fewest and most pieces of a straight hair, about how many pixels each one takes, and the most in shadows and
/// reflections.
const FEW_PIECES: u32 = 6;
const PIECES: u32 = 16;
const PIXELS_OF_PIECE: f32 = 12.0;
const COARSE_PIECES: u32 = 12;
/// Most pieces of one with curls. A turn needs some to be round.
const MOST_PIECES: u32 = 64;
const TURN_PIECES: f32 = 7.0;
/// Turns in each metre of the loosest and the tightest curls, and metres from one side to the other.
const TURNS: [f32; 2] = [6.0, 45.0];
const CURLS: [f32; 2] = [0.024, 0.011];
/// Most places tried to find where the hairs of a small part of a ball grow.
const MOST_TRIED: f32 = 1_000_000.0;
/// Locks that a hair follows.
const FOLLOWED: usize = 3;
/// How far from each other the small locks are where hairs gather, as a share of how long the hair is, and at
/// least and at most in metres.
const SMALL_LOCK: f32 = 0.18;
const SMALL_LOCK_METRES: [f32; 2] = [0.004, 0.03];
/// The same for the locks inside them, as a share of theirs, and how many pixels one takes when what it has of
/// its own is seen whole: narrower it would only sparkle.
const INNER_LOCK: f32 = 0.25;
const PIXELS_OF_INNER_LOCK: f32 = 4.0;
/// Steps of how far those are from each other, as a share of the radius of the ball, so that hair whose length
/// changes little does not gather again.
const LOCK_STEP: f32 = 0.005;
const BYTES_PER_HAIR: u64 = 64;

/// Draws hair.
pub(crate) struct Hairs {
    layout: wgpu::PipelineLayout,
    of_hair: wgpu::BindGroupLayout,
    /// Made when a scene first has hair.
    pipelines: OnceCell<BTreeMap<Stage, LatePipeline>>,
    /// Where the hairs grow and what they follow, by the `mark_of_roots` and how many there are.
    /// Any number of the first ones are spread evenly.
    roots: RefCell<BTreeMap<(u64, u32), Roots>>,
}

/// How much of the hair of an entity is drawn.
struct Detail {
    count: u32,
    width: f32,
    /// Those of each straight hair.
    pieces: u32,
    /// How much alike the hairs are, from 0 to 1: from far each one stands for many, and has their mean.
    alike: f32,
    /// How much of what the smallest locks have of their own is seen, from 0 to 1.
    lock_seen: f32,
}

#[derive(Clone)]
struct Roots {
    buffer: wgpu::Buffer,
    count: u32,
    /// The part of the ball where they grow.
    share: f32,
}

/// The hair of one picture, ready to draw.
#[derive(Default)]
pub(crate) struct Prepared {
    pub(crate) things: Places,
    hairs: Vec<Ready>,
    /// The points of each one, to know in the next picture how they moved.
    pub(crate) points: Vec<(u64, Vec<Vec3>)>,
}

/// One entity with hair.
struct Ready {
    roots: Roots,
    fine: Drawn,
    /// For shadows and reflections.
    coarse: Drawn,
    has_moved: bool,
}

/// How many hairs are drawn, and how.
struct Drawn {
    count: u32,
    corners: u32,
    bindings: wgpu::BindGroup,
}

impl Prepared {
    pub(crate) fn have_moved(&self) -> bool {
        self.hairs.iter().any(|it| it.has_moved)
    }
}

impl Hairs {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let entry = |binding, ty, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let points = wgpu::BufferBindingType::Storage { read_only: true };
        let vertex = wgpu::ShaderStages::VERTEX;
        let of_hair = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hair"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform, wgpu::ShaderStages::VERTEX_FRAGMENT),
                entry(1, points, vertex),
                entry(2, points, vertex),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hairs"),
            bind_group_layouts: &[Some(&views.layout), Some(&of_hair)],
            immediate_size: 0,
        });
        Self { layout, of_hair, pipelines: OnceCell::new(), roots: RefCell::default() }
    }

    /// `sight` is that of the camera, and `carry` says what takes each hair from its points to where
    /// it is drawn.
    pub(crate) fn prepare(
        &self,
        device: &Device,
        hairs: &[PlacedHair],
        past: Option<&Past>,
        sight: &Sight,
        carry: impl Fn(&PlacedHair) -> Mat4,
    ) -> Prepared {
        let mut prepared = Prepared::default();
        let mut used = BTreeMap::new();
        for hair in hairs {
            let Some(points) = points_of(hair, &carry(hair)) else { continue };
            let key = (mark_of_roots(hair), hair.hair.strands);
            let roots = self.roots.borrow().get(&key).cloned();
            let roots = roots.unwrap_or_else(|| Roots::new(device, hair));
            used.insert(key, roots.clone());

            let ball = Ball::of(&points);
            let last = past.and_then(|past| past.points(hair.item.id, &points));
            let has_moved = last.is_some_and(|last| last != points);
            let buffers = [&points[..], last.unwrap_or(&points)].map(|points| {
                let rows: Vec<f32> =
                    points.iter().flat_map(|it| it.extend(1.0).to_array()).collect();
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("hair"),
                    contents: &to_bytes(&rows),
                    usage: wgpu::BufferUsages::STORAGE,
                })
            });

            let width = width_of(hair, &roots);
            let pixels = sight.pixels_of_metre(ball);
            let pieces = (hair.hair.length * pixels / PIXELS_OF_PIECE) as u32;
            let pieces = pieces.clamp(FEW_PIECES, PIECES);
            let lock_seen =
                smooth(lock_metres(&hair.hair) * INNER_LOCK * pixels / PIXELS_OF_INNER_LOCK);
            let detail = |count: u32, pieces: u32| {
                let wider = roots.count as f32 / count.max(1) as f32;
                let alike = 1.0 - 1.0 / wider.max(1.0).sqrt();
                let detail = Detail { count, width: width * wider, pieces, alike, lock_seen };
                self.drawn(device, hair, &detail, &buffers)
            };
            let (fine, _) = detail(share_of(roots.count, width * pixels / NARROWEST), pieces);
            let (coarse, bytes) = detail(roots.count.min(COARSE), pieces.min(COARSE_PIECES));
            let bits: Vec<[u32; 3]> =
                points.iter().map(|it| it.to_array().map(f32::to_bits)).collect();
            prepared.things.push(&bytes, ball, mark_of((key, bits)));
            prepared.hairs.push(Ready { roots, fine, coarse, has_moved });
            prepared.points.push((hair.item.id, points));
        }
        if !prepared.hairs.is_empty() {
            self.pipelines.get_or_init(|| self.create_pipelines(device));
        }
        *self.roots.borrow_mut() = used;
        prepared
    }

    /// Hairs with that detail, and the numbers that say how they are.
    fn drawn(
        &self,
        device: &wgpu::Device,
        placed: &PlacedHair,
        detail: &Detail,
        [now, last]: &[wgpu::Buffer; 2],
    ) -> (Drawn, Vec<u8>) {
        let hair = &placed.hair;
        let tight = |[loose, tight]: [f32; 2]| loose + (tight - loose) * hair.curl;
        let pieces = TURN_PIECES * tight(TURNS) * hair.length;
        let pieces = if hair.curl > 0.0 {
            (pieces as u32).clamp(PIECES, MOST_PIECES)
        } else {
            detail.pieces
        };
        // No more turns than the pieces can show.
        let turns = (tight(TURNS) * hair.length).min(pieces as f32 / TURN_PIECES);
        // Curls begin slowly: what is almost straight has almost none.
        let curls = tight(CURLS) / 2.0 * (hair.curl * 4.0).min(1.0);
        let [r, g, b] = placed.item.color;
        let [tip_r, tip_g, tip_b] = hair.tip_color.unwrap_or(placed.item.color);
        let numbers = [
            [r, g, b, detail.width],
            [tip_r, tip_g, tip_b, hair.length],
            [curls, turns, pieces as f32, placed.row as f32],
            [detail.alike, hair.clump, hair.messy, detail.lock_seen],
        ];
        let bytes = to_bytes(&numbers.concat());
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hair"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hair"),
            layout: &self.of_hair,
            entries: &[(0, &uniform), (1, now), (2, last)].map(|(binding, buffer)| {
                wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }
            }),
        });
        let corners = pieces.saturating_add(1).saturating_mul(2);
        (Drawn { count: detail.count, corners, bindings }, bytes)
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared,
        sight: &Sight,
    ) {
        let Some(pipeline) = self.pipelines.get().and_then(|it| it.get(&stage)) else { return };
        let is_fine = !matches!(stage, Stage::Room | Stage::Shadows);
        for place in prepared.things.seen(0..prepared.things.count(), sight).into_iter().flatten() {
            let Some(hair) = prepared.hairs.get(place as usize) else { continue };
            if stage == Stage::Moved && !hair.has_moved {
                continue;
            }
            let detail = if is_fine { &hair.fine } else { &hair.coarse };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &detail.bindings, &[]);
            pass.set_vertex_buffer(0, hair.roots.buffer.slice(..));
            pass.draw(0..detail.corners, 0..detail.count);
        }
    }

    fn create_pipelines(&self, device: &Device) -> BTreeMap<Stage, LatePipeline> {
        let shader = Stage::compile(
            device,
            "hairs",
            concat!(include_str!("moved.wgsl"), include_str!("hair.wgsl")),
        );
        // The shade of contact has too few pixels for something so thin.
        let stages = Stage::ALL
            .into_iter()
            .filter(|it| !matches!(it, Stage::First | Stage::Depth | Stage::Shiny));
        let late = |stage| {
            let (device, layout, shader) = (device.clone(), self.layout.clone(), shader.clone());
            LatePipeline::new(Box::new(move || create_pipeline(&device, &layout, &shader, stage)))
        };
        stages.map(|stage| (stage, late(stage))).collect()
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    let targets = stage.targets(None);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("hairs"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(stage.vertex_entry_point()),
            compilation_options: stage.options(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_HAIR,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x3, 2 => Uint8x4,
                    3 => Float32x4, 4 => Float32x4
                ],
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: stage.own_depth(true),
        multisample: stage.multisample(),
        fragment: (stage.is_lit() || stage == Stage::Moved).then_some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Roots {
    fn new(device: &wgpu::Device, placed: &PlacedHair) -> Self {
        let hair = &placed.hair;
        let small = lock_size(placed).map(|size| {
            let away = size as f32 * LOCK_STEP;
            [away, away * INNER_LOCK].map(SmallLocks::new)
        });
        let locks: Vec<Vec3> = hair.roots().into_iter().map(Vec3::from).collect();
        let (places, share) = places_of(hair, &locks);
        let grows = |(order, root): &(u64, [f32; 3])| {
            small.is_none() || part_of(*order, 32) < share_that_grows(&locks, (*root).into(), hair)
        };
        let mut roots: Vec<(u64, [f32; 3])> = (0..).map(mix).zip(places).filter(grows).collect();
        roots.sort_unstable_by_key(|(order, _)| *order);
        let bytes = roots.iter().flat_map(|(order, root)| {
            let own = Vec3::from(*root).extend(0.5);
            let (lock, inner) = small.as_ref().map_or((own, own), |[locks, inner]| {
                let inner = inner.nearest(own.truncate());
                (locks.nearest(inner.truncate()), inner)
            });
            // Those of a lock go the same way.
            let near = nearest(&locks, inner.truncate(), hair);
            // Another part of the same number, which has nothing to do with the order.
            let chance = (order & 0xffff) as f32 / 65_536.0;
            let numbers = near.map(|(_, weight)| weight);
            let [a, b, c] = near.map(|(lock, _)| lock);
            let mut bytes = to_bytes(&[&root[..], &[chance], &numbers].concat());
            bytes.extend([a, b, c, 0]);
            bytes.extend(to_bytes(&[lock.to_array(), inner.to_array()].concat()));
            bytes
        });
        let contents: Vec<u8> = bytes.collect();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("roots of hair"),
            contents: &contents,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Self { buffer, count: u32::try_from(roots.len()).unwrap_or(u32::MAX), share }
    }
}

/// Changes with whatever says where the hairs grow and which locks they follow.
fn mark_of_roots(placed: &PlacedHair) -> u64 {
    let hair = &placed.hair;
    let own = |it: &HairGuide| (it.root.map(f32::to_bits), it.radius.to_bits(), it.group);
    let own: Vec<_> = hair.guides.iter().map(own).collect();
    mark_of((own, lock_size(placed)))
}

/// Metres between the small locks of this hair.
fn lock_metres(hair: &Hair) -> f32 {
    let [least, most] = SMALL_LOCK_METRES;
    (hair.length * SMALL_LOCK).clamp(least, most)
}

/// The same as a share of the radius of its ball, in steps of [`LOCK_STEP`], when it gathers in locks.
fn lock_size(PlacedHair { hair, item, .. }: &PlacedHair) -> Option<u32> {
    let radius = item.size.iter().sum::<f32>() / 6.0;
    let gathers = hair.clump > 0.0 || hair.messy > 0.0;
    gathers.then(|| (lock_metres(hair) / radius / LOCK_STEP).round() as u32)
}

/// The middles of small locks on a ball of radius 1, each with a number from 0 to 1.
struct SmallLocks {
    /// By the cube of side `away` where they are.
    middles: BTreeMap<[i32; 3], Vec<Vec4>>,
    away: f32,
}

impl SmallLocks {
    /// Some `away` from each other, but without any order.
    fn new(away: f32) -> Self {
        /// How far each one is moved at most, as a share of `away`, from where they would be in order.
        const MOVED: f32 = 0.45;
        let away = away.clamp(0.01, 1.0);
        let count = 4.0 * std::f32::consts::PI / (away * away);
        let mut middles: BTreeMap<_, Vec<Vec4>> = BTreeMap::new();
        for (middle, order) in even_directions(count as u32).into_iter().zip((0..).map(mix)) {
            let moved = Vec3::from([0, 16, 32].map(|shift| part_of(order, shift))) * 2.0 - 1.0;
            let middle = (Vec3::from(middle) + moved * away * MOVED).normalize_or(Vec3::Y);
            middles
                .entry(cube_of(middle, away))
                .or_default()
                .push(middle.extend(part_of(order, 48)));
        }
        Self { middles, away }
    }

    fn nearest(&self, root: Vec3) -> Vec4 {
        let square = |it: &Vec4| it.truncate().distance_squared(root);
        let found = |reach| {
            let near = self.around(root, reach);
            near.min_by(|a, b| square(a).total_cmp(&square(b))).copied()
        };
        // One nearer than a cube cannot be out of those that touch the first.
        let near = found(1).filter(|it| square(it) <= self.away * self.away);
        near.or_else(|| found(2)).unwrap_or(root.extend(0.5))
    }

    /// Those in the cube of `root` and in `reach` more to each side.
    fn around(&self, root: Vec3, reach: i32) -> impl Iterator<Item = &Vec4> {
        let [x, y, z] = cube_of(root, self.away);
        let side = move |middle: i32| middle.saturating_sub(reach)..=middle.saturating_add(reach);
        let cubes =
            side(x).flat_map(move |x| side(y).flat_map(move |y| side(z).map(move |z| [x, y, z])));
        cubes.filter_map(|cube| self.middles.get(&cube)).flatten()
    }
}

fn cube_of(place: Vec3, side: f32) -> [i32; 3] {
    (place / side).floor().to_array().map(|it| it as i32)
}

/// Part of a number of `mix`, from 0 to 1.
fn part_of(order: u64, shift: u32) -> f32 {
    ((order >> shift) & 0xffff) as f32 / 65_536.0
}

/// The share of the hairs that grow at `root`, which may be above 1: fewer where the hair begins, for nobody has
/// an edge on the forehead.
fn share_that_grows(locks: &[Vec3], root: Vec3, hair: &Hair) -> f32 {
    /// What the guides around a place add up to where there is hair at every side.
    const INSIDE: f32 = 0.5;
    if hair.guides.is_empty() {
        return 1.0;
    }
    let near = |(at, guide): (&Vec3, &HairGuide)| (1.0 - at.distance(root) / guide.radius).max(0.0);
    locks.iter().zip(&hair.guides).map(near).sum::<f32>() / INSIDE
}

/// From 0 to 1, slowly at both ends.
fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Where the hairs of `hair` grow, and the share of the ball that they cover.
fn places_of(hair: &Hair, locks: &[Vec3]) -> (Vec<[f32; 3]>, f32) {
    /// Enough to know that share.
    const TRIED: u32 = 4_000;
    if hair.guides.is_empty() {
        return (even_directions(hair.strands), 1.0);
    }
    let of = |count: u32| {
        let is_near = |root: &[f32; 3]| {
            let mut near = locks.iter().zip(&hair.guides);
            near.any(|(at, lock)| {
                at.distance_squared(Vec3::from(*root)) < lock.radius * lock.radius
            })
        };
        even_directions(count).into_iter().filter(is_near).collect::<Vec<_>>()
    };
    let share = (of(TRIED).len() as f32 / TRIED as f32).max(0.001);
    // A small part of a ball would need too many tries for all of them.
    let tried = (hair.strands as f32 / share).min(MOST_TRIED);
    (of(tried as u32), share)
}

/// The locks nearest to `root`, all of one group, and how much a hair that grows there follows each one.
fn nearest(locks: &[Vec3], root: Vec3, hair: &Hair) -> [(u8, f32); FOLLOWED] {
    let mut near = [(0, f32::INFINITY); FOLLOWED];
    let closest = locks
        .iter()
        .zip(&hair.guides)
        .min_by(|(a, _), (b, _)| a.distance_squared(root).total_cmp(&b.distance_squared(root)));
    let group = closest.map(|(_, lock)| lock.group);
    for (index, lock) in (0..=u8::MAX).zip(locks) {
        if group.is_some() && hair.guides.get(usize::from(index)).map(|it| it.group) != group {
            continue;
        }
        let found = (index, lock.distance_squared(root));
        let place = near.iter().position(|(_, away)| found.1 < *away);
        if let Some(later) = place.and_then(|place| near.get_mut(place..)) {
            later.rotate_right(1);
            if let Some(first) = later.first_mut() {
                *first = found;
            }
        }
    }
    let weights = near.map(|(index, away)| (index, 1.0 / away.max(1e-6)));
    let all: f32 = weights.iter().map(|(_, weight)| weight).sum();
    weights.map(|(index, weight)| (index, weight / all))
}

/// The points of the locks once `carry` moves them, and then the ball where they grow: its middle
/// and its three radii. Nothing if they are not as many as the hairs follow.
fn points_of(hair: &PlacedHair, carry: &Mat4) -> Option<Vec<Vec3>> {
    let locks = hair.hair.roots().len();
    if hair.row < 2 || hair.points.len() != locks.saturating_mul(hair.row) {
        return None;
    }
    let (turn, size) = (Quat::from_array(hair.item.rotation), Vec3::from(hair.item.size) / 2.0);
    let middle = carry.transform_point3(hair.item.position.into());
    let radii =
        [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| carry.transform_vector3(turn.mul_vec3(axis * size)));
    let points = hair.points.iter().map(|it| carry.transform_point3(Vec3::from(*it)));
    Some(points.chain([middle]).chain(radii).collect())
}

/// Metres that each hair of `count` measures across for all of them to cover what is under them.
fn width_of(hair: &PlacedHair, roots: &Roots) -> f32 {
    let [width, height, depth] = hair.item.size;
    let ball = std::f32::consts::PI * (width * height + height * depth + depth * width) / 3.0;
    // What does not grow everywhere hangs around the rest.
    let around = if roots.share < 1.0 { AROUND.min(width.max(depth) * 3.0) } else { 0.0 };
    let length = hair.hair.length;
    LAYERS * (ball * roots.share + around * length) / (roots.count.max(1) as f32 * length)
}

/// This share of `count`, but not almost nothing.
fn share_of(count: u32, share: f32) -> u32 {
    ((count as f32 * share.min(1.0)) as u32).max(FEW).min(count)
}

/// Numbers without any order, always the same: `SplitMix64`.
fn mix(index: u64) -> u64 {
    let mut it = index.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    it = (it ^ (it >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    it = (it ^ (it >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    it ^ (it >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hair_follows_most_the_nearest_lock() {
        let fur: Hair = serde_json::from_str(r#"{"length": 0.1}"#).unwrap();
        let locks: Vec<Vec3> = fur.roots().into_iter().map(Vec3::from).collect();
        let near = nearest(&locks, locks[40], &fur);
        assert_eq!(near[0].0, 40);
        assert!(near[0].1 > 0.99);
        let root = Vec3::new(0.6, 0.0, 0.8);
        let near = nearest(&locks, root, &fur);
        let away = near.map(|(lock, _)| locks[lock as usize].distance(root));
        assert!(away[0] <= away[1] && away[1] <= away[2], "{away:?}");
        assert!(locks.iter().filter(|it| it.distance(root) < away[2]).count() == 2);
        assert!((near.iter().map(|it| it.1).sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn small_locks_are_everywhere_and_each_hair_goes_to_the_nearest() {
        let locks = SmallLocks::new(0.12);
        let all: Vec<Vec4> = locks.middles.values().flatten().copied().collect();
        for root in even_directions(500).into_iter().map(Vec3::from) {
            let away = |it: &Vec4| it.truncate().distance(root);
            let nearest = all.iter().map(away).fold(f32::MAX, f32::min);
            assert_eq!(away(&locks.nearest(root)), nearest);
            assert!(nearest < 0.2, "{nearest}");
        }
    }

    #[test]
    fn hair_gathers_again_only_when_its_locks_have_another_size() {
        let placed = |clump, length| {
            let hair = format!(r#"{{"length": {length}, "clump": {clump}}}"#);
            let hair = serde_json::from_str(&hair).unwrap();
            let item = crate::Item {
                id: 1,
                shape: forja_schema::Shape::Ball,
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                size: [0.2; 3],
                color: [1.0; 3],
            };
            PlacedHair { hair, item, points: Vec::new(), row: 1, on: None }
        };
        let mark = |clump, length| mark_of_roots(&placed(clump, length));
        assert_eq!(mark(0.0, 0.1), mark(0.0, 0.2), "without locks its length is all the same");
        assert_eq!(mark(0.5, 0.1), mark(0.9, 0.1001));
        assert_ne!(mark(0.5, 0.1), mark(0.5, 0.15));
        assert_ne!(mark(0.5, 0.1), mark(0.0, 0.1));
    }

    #[test]
    fn hairs_grow_around_the_locks_of_the_game_and_follow_those_of_one_group() {
        let hair = r#"{"length": 0.1, "strands": 1000, "guides": [
            {"root": [0, 2, 0], "points": [[0, 1, 0]], "radius": 0.4},
            {"root": [0.2, 1, 0], "points": [[0, 1, 0]], "radius": 0.4, "group": 1},
            {"root": [0.3, 1, 0], "points": [[0, 1, 0]], "radius": 0.4, "group": 1}]}"#;
        let hair: Hair = serde_json::from_str(hair).unwrap();
        let locks: Vec<Vec3> = hair.roots().into_iter().map(Vec3::from).collect();
        let (places, share) = places_of(&hair, &locks);
        assert!((900..1100).contains(&places.len()), "{}", places.len());
        assert!((0.03..0.1).contains(&share), "{share}");
        assert!(places.iter().all(|it| locks.iter().any(|at| at.distance((*it).into()) < 0.4)));
        let followed = |x: f32| {
            let near = nearest(&locks, Vec3::new(x, 1.0, 0.0).normalize(), &hair);
            near.into_iter().filter(|(_, weight)| *weight > 0.0).map(|it| it.0).collect::<Vec<_>>()
        };
        assert_eq!(followed(0.05), [0]);
        assert_eq!(followed(0.15), [1, 2]);
    }
}
