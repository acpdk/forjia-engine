use std::collections::BTreeMap;

use forja_render::{Frame, Image, Item};
use forja_schema::{Camera, Projection};
use glam::{Quat, Vec2, Vec3};

use crate::letters;
use crate::tell::Seen;
use crate::thing::Thing;

/// Larger groups of things that touch are parted.
const LARGEST: f32 = 6.0;
const NEAR: f32 = 0.03;
/// Pixels of a side of the whole picture, and of the room of the letters under each group.
const WIDTH: u32 = 1536;
const TALLEST: u32 = 1536;
const LETTERS: u32 = 20;

/// A picture for an agent: the things of a kind side by side, each group of things that touch apart from
/// the rest of the level, at the same scale and seen from the same side of it.
pub struct Lineup {
    /// What to draw.
    pub frame: Frame,
    /// Pixels.
    pub size: (u32, u32),
    marks: Vec<([i32; 4], String, bool)>,
}

struct Group {
    members: Vec<usize>,
    leader: usize,
}

fn volume(thing: &Thing) -> f32 {
    let [low, high] = thing.bounds();
    (high - low).max(Vec3::splat(0.02)).element_product()
}

fn groups_of(things: &[Thing], beside: &BTreeMap<usize, usize>) -> Vec<Group> {
    let bounds: Vec<[Vec3; 2]> = things.iter().map(Thing::bounds).collect();
    let drawn: Vec<usize> = (0..things.len())
        .filter(|it| !things[*it].triangles.is_empty() && !things[*it].moves)
        .collect();
    let touch = |a: usize, b: usize| {
        let is_near = (bounds[a][0] - NEAR).cmple(bounds[b][1]).all()
            && (bounds[b][0] - NEAR).cmple(bounds[a][1]).all();
        is_near || beside.get(&a) == Some(&b) || beside.get(&b) == Some(&a)
    };
    let mut waiting = vec![drawn];
    let mut found = Vec::new();
    while let Some(mut open) = waiting.pop() {
        while let Some(first) = open.pop() {
            let mut group = vec![first];
            let mut next = 0;
            while next < group.len() {
                let (joins, rest): (Vec<usize>, Vec<usize>) =
                    open.iter().copied().partition(|it| touch(group[next], *it));
                group.extend(joins);
                open = rest;
                next += 1;
            }
            let ends = group.iter().flat_map(|it| bounds[*it]);
            let [low, high] = crate::thing::around(ends);
            if group.len() > 1 && (high - low).max_element() > LARGEST {
                // The largest one is what the others stand on.
                group.sort_by(|a, b| volume(&things[*a]).total_cmp(&volume(&things[*b])));
                group.pop();
                waiting.push(group);
                continue;
            }
            let leader = group
                .iter()
                .copied()
                .max_by(|a, b| volume(&things[*a]).total_cmp(&volume(&things[*b])));
            group.sort_unstable();
            found.push(Group { leader: leader.unwrap_or(first), members: group });
        }
    }
    found.sort_by(|a, b| {
        let key = |it: &Group| (things[it.leader].kind().to_string(), it.leader);
        key(a).cmp(&key(b))
    });
    found
}

/// The groups of a level side by side, in one or more pictures. With `only_marked`, only the ones with
/// something that breaks a rule, framed in red, and beside each one another of its kind.
pub fn line_up(
    frame: &Frame,
    ids: &BTreeMap<u64, usize>,
    things: &[Thing],
    seen: &Seen,
    only_marked: bool,
) -> Vec<Lineup> {
    let groups = groups_of(things, &seen.beside);
    let marked =
        |it: &Group| it.members.iter().any(|it| seen.breaks.iter().any(|found| found.0 == *it));
    let alike = |a: &Group, b: &Group| things[a.leader].kind() == things[b.leader].kind();
    let single = |it: &Group| it.members.len() == 1;
    let look = |it: &Group| {
        let thing = &things[it.leader];
        (format!("{:.2} {:.2}", thing.size, thing.turn), thing.model.clone(), thing.traits.clone())
    };
    let mut rows: Vec<Vec<(&Group, bool)>> = Vec::new();
    if only_marked {
        for it in groups.iter().filter(|it| marked(it)) {
            let kin = groups.iter().filter(|other| alike(it, other) && !marked(other));
            let kin = kin.min_by_key(|other| other.members.len().abs_diff(it.members.len()));
            rows.push(std::iter::once((it, true)).chain(kin.map(|it| (it, false))).collect());
        }
    } else {
        let mut shown: Vec<&Group> = Vec::new();
        for it in &groups {
            // One that is the same as another and touches nothing shows nothing new.
            if single(it)
                && shown
                    .iter()
                    .any(|other| single(other) && alike(it, other) && look(it) == look(other))
            {
                continue;
            }
            shown.push(it);
            match rows.last_mut().filter(|row| alike(row[0].0, it)) {
                Some(row) => row.push((it, false)),
                None => rows.push(vec![(it, false)]),
            }
        }
    }
    pages(frame, ids, things, seen, rows, if only_marked { 250.0 } else { 185.0 })
}

struct Tile<'a> {
    group: &'a Group,
    /// Its corner in the picture and its size, in pixels.
    at: Vec2,
    side: Vec2,
    /// Pixels of a metre.
    scale: f32,
    /// The middle of the group on the picture before it moves, in metres.
    middle: Vec2,
    is_marked: bool,
}

struct View {
    turn: Quat,
    right: Vec3,
    up: Vec3,
    back: Vec3,
}

impl View {
    fn flat(&self, place: Vec3) -> Vec2 {
        Vec2::new(place.dot(self.right), -place.dot(self.up))
    }
}

fn pages(
    frame: &Frame,
    ids: &BTreeMap<u64, usize>,
    things: &[Thing],
    seen: &Seen,
    rows: Vec<Vec<(&Group, bool)>>,
    tall: f32,
) -> Vec<Lineup> {
    let back = Vec3::new(0.55, 0.45, 0.85).normalize();
    let right = Vec3::Y.cross(back).normalize();
    let up = back.cross(right);
    let view = |group: &Group| {
        let turn = Quat::from_rotation_y(-things[group.leader].heading().to_radians());
        View { turn, right, up, back }
    };
    let flat = |group: &Group, members: &[usize]| {
        let view = view(group);
        let points = members.iter().flat_map(|it| things[*it].triangles.iter().flatten());
        let points = points.map(|it| view.flat(view.turn * *it).extend(0.0));
        let [low, high] = crate::thing::around(points);
        [low.truncate(), high.truncate()]
    };
    let mut done: Vec<Lineup> = Vec::new();
    let mut tiles: Vec<Tile<'_>> = Vec::new();
    let (mut x, mut y, mut deep) = (0.0_f32, 0.0_f32, 0.0_f32);
    for row in rows {
        let sizes: Vec<[Vec2; 2]> = row.iter().map(|it| flat(it.0, &it.0.members)).collect();
        let most = sizes.iter().map(|it| it[1] - it[0]).fold(Vec2::splat(0.05), Vec2::max);
        let scale = ((tall - 16.0) / most.y).min((tall * 1.5 - 16.0) / most.x);
        for ((group, is_marked), [low, high]) in row.into_iter().zip(sizes) {
            let name = (things[group.leader].id.len() + if group.members.len() > 1 { 3 } else { 0 })
                as f32
                * 12.0;
            let side = Vec2::new((most.x * scale + 16.0).max(name + 10.0), most.y * scale + 16.0);
            if x + side.x > WIDTH as f32 {
                (x, y, deep) = (0.0, y + deep, 0.0);
            }
            if y + side.y + LETTERS as f32 > TALLEST as f32 {
                done.push(page(frame, ids, things, seen, &tiles, y + deep, &view, &flat));
                tiles.clear();
                (x, y, deep) = (0.0, 0.0, 0.0);
            }
            tiles.push(Tile {
                group,
                at: Vec2::new(x, y),
                side,
                scale,
                middle: (low + high) / 2.0,
                is_marked,
            });
            x += side.x;
            deep = deep.max(side.y + LETTERS as f32);
        }
    }
    if !tiles.is_empty() {
        done.push(page(frame, ids, things, seen, &tiles, y + deep, &view, &flat));
    }
    done
}

#[allow(clippy::too_many_arguments)]
fn page(
    whole: &Frame,
    ids: &BTreeMap<u64, usize>,
    things: &[Thing],
    seen: &Seen,
    tiles: &[Tile<'_>],
    height: f32,
    view: &impl Fn(&Group) -> View,
    flat: &impl Fn(&Group, &[usize]) -> [Vec2; 2],
) -> Lineup {
    /// Metres of a pixel of the picture.
    const PIXEL: f32 = 0.01;
    let size = (WIDTH, (height.ceil() as u32).next_multiple_of(2));
    let mut frame = Frame::new(whole.camera.clone(), [0.55, 0.57, 0.6]);
    frame.tick = whole.tick;
    frame.tick_seconds = whole.tick_seconds;
    frame.sun.direction = [0.35, 0.8, 0.6];
    frame.sun.color = [0.75; 3];
    frame.sun.ambient = [0.35; 3];
    frame.sun.shadows = false;
    let mut marks = Vec::new();
    let mut eye = None;
    for tile in tiles {
        let view = view(tile.group);
        eye.get_or_insert(view.back);
        let to_pixel = |it: Vec2| (it - tile.middle) * tile.scale + tile.at + tile.side / 2.0;
        let grow = tile.scale * PIXEL;
        let place = |item: &Item| {
            let turned = view.turn * Vec3::from(item.position);
            let pixel = to_pixel(view.flat(turned)) - Vec2::new(size.0 as f32, size.1 as f32) / 2.0;
            let deep = turned - view.right * turned.dot(view.right) - view.up * turned.dot(view.up);
            let leader = view.turn * things[tile.group.leader].place;
            let deep = deep - view.back * leader.dot(view.back);
            Item {
                position: ((view.right * pixel.x - view.up * pixel.y) * PIXEL + deep * grow)
                    .to_array(),
                rotation: (view.turn * Quat::from_array(item.rotation)).to_array(),
                size: (Vec3::from(item.size) * grow).to_array(),
                ..*item
            }
        };
        let is_in =
            |item: &Item| ids.get(&item.id).is_some_and(|it| tile.group.members.contains(it));
        frame.items.extend(whole.items.iter().filter(|it| is_in(it)).map(place));
        for model in whole.models.iter().filter(|it| is_in(&it.item)) {
            let mut model = model.clone();
            model.item = place(&model.item);
            frame.models.push(model);
        }
        let corner = tile.at.as_ivec2();
        let end = (tile.at + tile.side).as_ivec2();
        let count = tile.group.members.len();
        let more = if count > 1 { format!("+{}", count - 1) } else { String::new() };
        marks.push((
            [corner.x, corner.y, end.x, end.y],
            format!("{}{more}", things[tile.group.leader].id),
            false,
        ));
        if tile.is_marked {
            for it in seen.breaks.iter().map(|it| it.0).filter(|it| tile.group.members.contains(it))
            {
                let [low, high] = flat(tile.group, &[it]).map(|it| to_pixel(it).as_ivec2());
                marks.push((
                    [low.x - 4, low.y - 4, high.x + 4, high.y + 4],
                    things[it].id.clone(),
                    true,
                ));
            }
        }
    }
    let back = eye.unwrap_or(Vec3::Z);
    frame.camera = Camera {
        position: (back * 40.0).to_array(),
        target: [0.0; 3],
        projection: Projection::Orthographic { height: size.1 as f32 * PIXEL },
    };
    Lineup { frame, size, marks }
}

impl Lineup {
    /// Writes the names on the finished picture.
    pub fn sign(&self, image: &mut Image) {
        for (at, text, is_break) in &self.marks {
            if *is_break {
                letters::frame(image, *at, [230, 20, 20]);
            } else {
                for x in at[0]..at[2] {
                    letters::dot(image, x, at[3] + LETTERS as i32 - 1, [90, 94, 100]);
                }
                for y in at[1]..at[3] + LETTERS as i32 {
                    letters::dot(image, at[2] - 1, y, [90, 94, 100]);
                }
                letters::write(image, (at[0] + 4, at[3] + 2), text, [0, 0, 0]);
            }
        }
    }
}
