//! Copies of a mesh with fewer triangles, to draw it from far away.
//!
//! A corner is joined to one of its neighbours again and again, always where it is seen least, as
//! Garland and Heckbert do. No corner is made nor moved, so every copy uses the ones of the mesh.
// Each list has one entry for each corner, place or triangle, and the numbers that go around come
// from them. Reading them one by one with `get` takes a third longer in a mesh of a million.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use glam::{Vec2, Vec3};

use crate::layers::{Bits, Layers, bits};
use crate::rig::place_corner;
use crate::{Mesh, Model, Rig, Vertex};

/// A mesh with fewer triangles than this is always drawn whole.
const FEWEST_TRIANGLES: usize = 128;
/// A copy is worth its memory when it has at most this share of the triangles of the one before.
const WORTH_KEEPING: f32 = 0.8;
/// Largest mistake of a copy, as a share of the size of the model.
const LARGEST_MISTAKE: f32 = 0.1;
/// How far a surface seems to be from its place when its normal turns by one, as a share of the
/// side of the triangle that shows it.
const TURN: f32 = 0.25;
/// A triangle may turn this much when a corner moves: the cosine of 75 degrees.
const LEAST_TURN: f32 = 0.25;
/// How much more than planned the last corner joined in a round may cost.
const COST_MARGIN: f32 = 1.5;

/// A place in more triangles than these stays, because looking at what is around it takes their
/// square.
const MOST_AROUND: usize = 64;
/// How much of the gap to another surface each of both may use.
const SHARE_OF_GAP: f32 = 0.25;
/// Fewer places than these are not worth a thread.
const PLACES_PER_THREAD: usize = 4_096;

/// A copy of a mesh with fewer triangles.
#[derive(Clone, Debug, PartialEq)]
pub struct Simpler {
    /// As [`Mesh::indices`], for the same corners.
    pub indices: Vec<u32>,
    /// How far from its place its surface or its texture may be, in metres of the model.
    pub mistake: f32,
}

impl Model {
    /// For each mesh its copies with fewer triangles, each with about half of the one before.
    pub fn simpler(&self) -> Vec<Vec<Simpler>> {
        let at_rest = self.rig.as_ref().map(|rig| at_rest(&self.meshes, rig));
        let meshes = at_rest.as_deref().unwrap_or(&self.meshes);
        let layers = Layers::new(meshes, self.bounds);
        let [low, high] = self.bounds;
        let largest = low.distance(high) * LARGEST_MISTAKE;
        std::thread::scope(|scope| {
            let shared = &layers.shared;
            let work = meshes.iter().zip(&layers.gaps);
            let work = work
                .map(|(mesh, gaps)| scope.spawn(move || simpler(mesh, (shared, gaps), largest)));
            let work: Vec<_> = work.collect();
            // A mesh without copies is drawn whole, which is only slower.
            work.into_iter().map(|it| it.join().unwrap_or_default()).collect()
        })
    }
}

/// The meshes with their corners where the bones put them, in metres of the model. Before that they
/// may be in any measure.
fn at_rest(meshes: &[Mesh], rig: &Rig) -> Vec<Mesh> {
    let bones = rig.pose(&[]);
    let mut meshes = meshes.to_vec();
    for vertex in meshes.iter_mut().flat_map(|mesh| &mut mesh.vertices) {
        let position = place_corner(vertex, &bones);
        let tip = Vertex { position: vertex.position + vertex.normal, ..*vertex };
        let normal = (place_corner(&tip, &bones) - position).normalize_or(vertex.normal);
        (vertex.position, vertex.normal) = (position, normal);
    }
    meshes
}

fn simpler(mesh: &Mesh, layers: (&[Bits], &[f32]), largest: f32) -> Vec<Simpler> {
    let mut found = Vec::new();
    let whole = mesh.indices.len() / 3;
    if whole < FEWEST_TRIANGLES * 2 {
        return found;
    }
    let mut work = Work::new(mesh, layers);
    let mut last = whole;
    let mut can_go_on = true;
    while can_go_on && last >= FEWEST_TRIANGLES * 2 {
        let goal = last / 2;
        while can_go_on && work.triangles.len() > goal {
            can_go_on = work.round(goal, largest);
        }
        let count = work.triangles.len();
        if count as f32 > last as f32 * WORTH_KEEPING {
            break;
        }
        last = count;
        let indices = work.triangles.as_flattened().to_vec();
        found.push(Simpler { indices, mistake: work.mistake });
    }
    found
}

/// A mesh while its corners are joined.
struct Work<'a> {
    vertices: &'a [Vertex],
    /// Several corners may be in one place, with other normals or another part of the texture.
    place_of: Vec<u32>,
    points: Vec<Vec3>,
    /// Places that stay.
    fixed: Vec<bool>,
    /// How far the surface may go around each place without crossing another one.
    room: Vec<f32>,
    /// The surfaces that each place stands for.
    planes: Vec<Planes>,
    /// How far the texture and the light around each place already are from theirs.
    moved: Vec<f32>,
    triangles: Vec<[u32; 3]>,
    mistake: f32,
}

/// The place that goes, the one it is joined to, and how much it is seen, in metres.
struct Join {
    cost: f32,
    from: u32,
    to: u32,
    moved: f32,
}

/// What is around one place. Kept to not ask for memory each time.
#[derive(Default)]
struct Ring {
    /// Each neighbour and how many triangles have both.
    neighbours: Vec<(u32, u32)>,
    /// Which corner takes the place of each one.
    corners: Vec<(u32, u32)>,
}

/// The triangles of each place, one place after another.
struct Around {
    starts: Vec<u32>,
    triangles: Vec<u32>,
}

impl Around {
    fn new(triangles: &[[u32; 3]], place_of: &[u32], places: usize) -> Self {
        let mut starts = vec![0_u32; places + 2];
        for corner in triangles.as_flattened() {
            starts[place_of[*corner as usize] as usize + 2] += 1;
        }
        for index in 2..starts.len() {
            starts[index] += starts[index - 1];
        }
        let mut found = vec![0; triangles.len() * 3];
        for (index, triangle) in (0..).zip(triangles) {
            for corner in triangle {
                let next = &mut starts[place_of[*corner as usize] as usize + 1];
                found[*next as usize] = index;
                *next += 1;
            }
        }
        Self { starts, triangles: found }
    }

    fn of(&self, place: u32) -> &[u32] {
        let place = place as usize;
        &self.triangles[self.starts[place] as usize..self.starts[place + 1] as usize]
    }
}

impl<'a> Work<'a> {
    fn new(mesh: &'a Mesh, (shared, gaps): (&[Bits], &[f32])) -> Self {
        let vertices = &mesh.vertices[..];
        let mut order: Vec<(Bits, u32)> =
            vertices.iter().map(|it| bits(it.position)).zip(0..).collect();
        order.sort_unstable();
        let mut place_of = vec![0; vertices.len()];
        let (mut points, mut fixed, mut room) = (Vec::new(), Vec::new(), Vec::new());
        let mut last = None;
        for (place, corner) in order {
            if last != Some(place) {
                last = Some(place);
                points.push(vertices[corner as usize].position);
                // Where two materials meet, both keep their corners, so that no hole opens there.
                fixed.push(shared.binary_search(&place).is_ok());
                room.push(f32::INFINITY);
            }
            let room: &mut f32 = &mut room[points.len() - 1];
            *room = room.min(gaps[corner as usize] * SHARE_OF_GAP);
            place_of[corner as usize] = points.len() as u32 - 1;
        }
        let mut work = Self {
            vertices,
            planes: vec![Planes::default(); points.len()],
            moved: vec![0.0; points.len()],
            place_of,
            points,
            fixed,
            room,
            triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
            mistake: 0.0,
        };
        work.leave_out_empty();
        work.add_planes();
        work
    }

    /// Leaves out the triangles with two corners in one place.
    fn leave_out_empty(&mut self) {
        let place_of = &self.place_of;
        self.triangles.retain(|triangle| {
            let [a, b, c] = triangle.map(|corner| place_of[corner as usize]);
            a != b && b != c && c != a
        });
    }

    fn add_planes(&mut self) {
        for triangle in &self.triangles {
            let places = triangle.map(|corner| self.place_of[corner as usize] as usize);
            let [a, b, c] = places.map(|place| self.points[place]);
            let across = (b - a).cross(c - a);
            let size = across.length();
            if size > 0.0 {
                for place in places {
                    self.planes[place].add(across / size, a, size);
                }
            }
        }
        let around = Around::new(&self.triangles, &self.place_of, self.points.len());
        let mut ring = Ring::default();
        for place in 0..self.points.len() as u32 {
            if around.of(place).len() > MOST_AROUND {
                self.fixed[place as usize] = true;
                continue;
            }
            self.read_neighbours(&around, place, &mut ring);
            for (other, count) in &ring.neighbours {
                // Three sheets that meet in a line have no simpler form.
                self.fixed[place as usize] |= *count > 2;
                if *count != 1 {
                    continue;
                }
                // The end of a sheet: a wall that stands on it keeps its line.
                let (a, b) = (self.points[place as usize], self.points[*other as usize]);
                let has_both = |index: &&u32| {
                    let places =
                        self.triangles[**index as usize].map(|it| self.place_of[it as usize]);
                    places.contains(&place) && places.contains(other)
                };
                let triangle = around.of(place).iter().find(has_both);
                let Some(triangle) = triangle.map(|it| self.triangles[*it as usize]) else {
                    continue;
                };
                let [p, q, r] = triangle.map(|it| self.points[self.place_of[it as usize] as usize]);
                let wall = (b - a).cross((q - p).cross(r - p)).normalize_or_zero();
                self.planes[place as usize].add(wall, a, a.distance_squared(b));
            }
        }
    }

    fn read_neighbours(&self, around: &Around, place: u32, ring: &mut Ring) {
        let found = &mut ring.neighbours;
        found.clear();
        for index in around.of(place) {
            for other in self.triangles[*index as usize].map(|it| self.place_of[it as usize]) {
                if other == place {
                    continue;
                }
                match found.iter_mut().find(|(it, _)| *it == other) {
                    Some((_, count)) => *count += 1,
                    None => found.push((other, 1)),
                }
            }
        }
    }

    /// The best way to join each place to another, among several threads: in a large mesh this is
    /// almost all the work.
    fn joins(&self, around: &Around, largest: f32) -> Vec<Join> {
        let count = self.points.len();
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let share = count.div_ceil(threads).max(PLACES_PER_THREAD);
        let work = |start: usize| {
            let places = start as u32..count.min(start + share) as u32;
            let can_go =
                |place: &u32| !self.fixed[*place as usize] && !around.of(*place).is_empty();
            let mut ring = Ring::default();
            let joins =
                places.filter(can_go).filter_map(|it| self.best_join(around, it, &mut ring));
            joins.filter(|it| it.cost <= largest).collect::<Vec<_>>()
        };
        std::thread::scope(|scope| {
            let begin = |start| scope.spawn(move || work(start));
            let shares: Vec<_> = (share..count).step_by(share).map(begin).collect();
            let mut joins = work(0);
            // What a thread could not do is not joined.
            joins.extend(shares.into_iter().flat_map(|it| it.join().unwrap_or_default()));
            joins
        })
    }

    /// Joins places that are not next to each other until `goal` triangles are left. False when
    /// nothing else can be joined.
    fn round(&mut self, goal: usize, largest: f32) -> bool {
        let around = Around::new(&self.triangles, &self.place_of, self.points.len());
        let mut joins = self.joins(&around, largest);
        joins.sort_unstable_by(|a, b| a.cost.total_cmp(&b.cost).then(a.from.cmp(&b.from)));
        // Joining two places takes away two triangles.
        let needed = (self.triangles.len() - goal).div_ceil(2);
        let planned = joins.get(needed.min(joins.len().saturating_sub(1)));
        let dearest = planned.map_or(0.0, |it| it.cost * COST_MARGIN);
        let mut is_near = vec![false; self.points.len()];
        let mut becomes: Vec<u32> = (0..self.vertices.len() as u32).collect();
        let mut ring = Ring::default();
        let mut done = 0;
        for join in joins {
            if done >= needed || join.cost > dearest {
                break;
            }
            if is_near[join.from as usize] || is_near[join.to as usize] {
                continue;
            }
            self.read_neighbours(&around, join.from, &mut ring);
            self.read_corners(&around, join.from, join.to, &mut ring);
            is_near[join.from as usize] = true;
            for (other, _) in &ring.neighbours {
                is_near[*other as usize] = true;
            }
            for (from, to) in &ring.corners {
                becomes[*from as usize] = *to;
            }
            let planes = self.planes[join.from as usize];
            self.planes[join.to as usize].join(&planes);
            let room = self.room[join.from as usize];
            let left = &mut self.room[join.to as usize];
            *left = left.min(room);
            let moved = &mut self.moved[join.to as usize];
            *moved = moved.max(join.moved);
            self.mistake = self.mistake.max(join.cost);
            done += 1;
        }
        for corner in self.triangles.as_flattened_mut() {
            *corner = becomes[*corner as usize];
        }
        self.leave_out_empty();
        done > 0
    }

    /// Which corner takes the place of each one of `from`, when `from` is joined to `to`: the one
    /// at the other end of their side. False when a corner has none, or two.
    fn read_corners(&self, around: &Around, from: u32, to: u32, ring: &mut Ring) -> bool {
        ring.corners.clear();
        let place = |corner: &&u32| self.place_of[**corner as usize];
        for index in around.of(from) {
            let triangle = &self.triangles[*index as usize];
            let Some(b) = triangle.iter().find(|it| place(it) == to) else { continue };
            let Some(a) = triangle.iter().find(|it| place(it) == from) else { continue };
            match ring.corners.iter().find(|(it, _)| it == a) {
                Some((_, other)) if other != b => return false,
                Some(_) => {}
                None => ring.corners.push((*a, *b)),
            }
        }
        true
    }

    /// The neighbour of `from` that is seen least when both become one.
    fn best_join(&self, around: &Around, from: u32, ring: &mut Ring) -> Option<Join> {
        self.read_neighbours(around, from, ring);
        let is_at_end = ring.neighbours.iter().any(|(_, count)| *count == 1);
        let mut best: Option<Join> = None;
        for index in 0..ring.neighbours.len() {
            let (to, count) = ring.neighbours[index];
            // The end of a sheet only moves along itself.
            if is_at_end && count != 1 || around.of(to).len() > MOST_AROUND {
                continue;
            }
            let planes = &self.planes[from as usize];
            let far = planes.distance(self.points[to as usize]);
            if far > self.room[from as usize] || best.as_ref().is_some_and(|best| best.cost <= far)
            {
                continue;
            }
            // Other shared neighbours would leave two triangles back to back.
            if self.shared_neighbours(around, to, ring) != count
                || !self.read_corners(around, from, to, ring)
            {
                continue;
            }
            let Some(moved) = self.moves(around, (from, to), ring) else { continue };
            let moved = self.moved[from as usize] + moved;
            let cost = far.max(moved);
            if best.as_ref().is_none_or(|best| cost < best.cost) {
                best = Some(Join { cost, from, to, moved });
            }
        }
        best
    }

    /// How many neighbours of the place in `ring` are neighbours of `other` too.
    fn shared_neighbours(&self, around: &Around, other: u32, ring: &Ring) -> u32 {
        let is_shared = |place: u32| {
            around.of(other).iter().any(|index| {
                self.triangles[*index as usize]
                    .iter()
                    .any(|it| self.place_of[*it as usize] == place)
            })
        };
        let neighbours = ring.neighbours.iter().map(|(place, _)| *place);
        neighbours.filter(|place| *place != other && is_shared(*place)).count() as u32
    }

    /// How far the texture and the light go from their place when `from` is joined to `to`; nothing
    /// when a triangle would turn over or a corner has nowhere to go.
    fn moves(&self, around: &Around, (from, to): (u32, u32), ring: &Ring) -> Option<f32> {
        let (a, b) = (self.points[from as usize], self.points[to as usize]);
        let far = a.distance(b);
        let mut moved = 0.0_f32;
        for index in around.of(from) {
            let triangle = self.triangles[*index as usize];
            let places = triangle.map(|corner| self.place_of[corner as usize]);
            if places.contains(&to) {
                continue;
            }
            let at = places.iter().position(|place| *place == from)?;
            let [corner, second, third] = [0, 1, 2].map(|step| triangle[(at + step) % 3]);
            let next = ring.corners.iter().find(|(it, _)| *it == corner)?.1;
            let point = |corner: u32| self.points[self.place_of[corner as usize] as usize];
            let (p, q) = (point(second), point(third));
            let (before, after) = ((p - a).cross(q - a), (p - b).cross(q - b));
            if before.dot(after) <= LEAST_TURN * before.length() * after.length() {
                return None;
            }
            let corners = [corner, second, third, next].map(|it| &self.vertices[it as usize]);
            moved = moved.max(slide(corners, (a, b, p, q), (before, after)));
        }
        for (corner, next) in &ring.corners {
            let (old, new) = (&self.vertices[*corner as usize], &self.vertices[*next as usize]);
            moved = moved.max(far * other_bones(old, new));
        }
        Some(moved)
    }
}

/// How far the texture slides, the light turns and the colour changes, in metres, when the first
/// corner of a triangle goes from `a` to `b`: the difference between what the triangle had there and
/// what the corner at `b` has. `across` is the normal of the triangle before and after, as long as
/// twice its area.
fn slide(
    [old, second, third, new]: [&Vertex; 4],
    (a, b, p, q): (Vec3, Vec3, Vec3, Vec3),
    (across, after): (Vec3, Vec3),
) -> f32 {
    let size = across.length_squared();
    let along = (b - a).cross(q - a).dot(across) / size;
    let up = (p - a).cross(b - a).dot(across) / size;
    let uv = |vertex: &Vertex| Vec2::from(vertex.uv);
    let (to_p, to_q) = (uv(second) - uv(old), uv(third) - uv(old));
    let area = to_p.perp_dot(to_q).abs();
    let slid = (uv(old) + to_p * along + to_q * up).distance(uv(new));
    // How many metres one turn of the texture takes.
    let slid = if area > 0.0 { slid * (size.sqrt() / area).sqrt() } else { 0.0 };
    let normal =
        old.normal + (second.normal - old.normal) * along + (third.normal - old.normal) * up;
    let turned = normal.normalize_or(old.normal).distance(new.normal);
    let mut stained = 0.0_f32;
    for channel in 0..4 {
        let color = |vertex: &Vertex| f32::from(vertex.color[channel]) / f32::from(u16::MAX);
        let first = color(old);
        let there = first + (color(second) - first) * along + (color(third) - first) * up;
        stained = stained.max((there - color(new)).abs());
    }
    // Both are seen on the whole triangle, however little its corner moves.
    let side = after.length().max(across.length()).sqrt();
    slid.max(turned.max(stained) * TURN * side)
}

/// How differently two corners follow the bones, from 0 to 1.
fn other_bones(a: &Vertex, b: &Vertex) -> f32 {
    let weight_in = |vertex: &Vertex, bone: u16| {
        let found = vertex.bones.iter().zip(vertex.weights).filter(|(it, _)| **it == bone);
        found.map(|(_, weight)| u32::from(weight)).sum::<u32>()
    };
    let same = |index: usize| {
        let is_new = !a.bones[..index].contains(&a.bones[index]);
        let bone = a.bones[index];
        if is_new { weight_in(a, bone).min(weight_in(b, bone)) } else { 0 }
    };
    let same: u32 = (0..4).map(same).sum();
    1.0 - same as f32 / f32::from(u16::MAX)
}

/// The sum of the squares of the distances to many planes, each with its weight.
#[derive(Clone, Copy, Default)]
struct Planes {
    /// The products of their normals: xx, yy, zz, xy, xz and yz.
    square: [f32; 6],
    /// Their normals, by how far they are from `origin`.
    line: Vec3,
    rest: f32,
    weight: f32,
    origin: Vec3,
}

impl Planes {
    /// Adds a plane that goes through `point`.
    fn add(&mut self, normal: Vec3, point: Vec3, weight: f32) {
        if self.weight == 0.0 {
            self.origin = point;
        }
        let far = normal.dot(self.origin - point);
        let Vec3 { x, y, z } = normal;
        let square = [x * x, y * y, z * z, x * y, x * z, y * z];
        for (sum, more) in self.square.iter_mut().zip(square) {
            *sum += more * weight;
        }
        self.line += normal * (far * weight);
        self.rest += far * far * weight;
        self.weight += weight;
    }

    fn times(&self, by: Vec3) -> Vec3 {
        let [xx, yy, zz, xy, xz, yz] = self.square;
        Vec3::new(
            Vec3::new(xx, xy, xz).dot(by),
            Vec3::new(xy, yy, yz).dot(by),
            Vec3::new(xz, yz, zz).dot(by),
        )
    }

    /// The sum at `point`.
    fn at(&self, point: Vec3) -> f32 {
        let from = point - self.origin;
        self.times(from).dot(from) + 2.0 * self.line.dot(from) + self.rest
    }

    /// How far from the planes `point` is, on average.
    fn distance(&self, point: Vec3) -> f32 {
        if self.weight > 0.0 { (self.at(point).max(0.0) / self.weight).sqrt() } else { 0.0 }
    }

    fn join(&mut self, other: &Self) {
        if self.weight == 0.0 {
            *self = *other;
            return;
        }
        // Around another origin, near its planes, so that no digits are lost far from the centre.
        let shift = self.origin - other.origin;
        self.rest += other.at(self.origin);
        self.line += other.line + other.times(shift);
        for (sum, more) in self.square.iter_mut().zip(other.square) {
            *sum += more;
        }
        self.weight += other.weight;
    }
}
