//! What a level may show later, drawn once where nobody sees it while the level loads. Nothing here is a
//! list of things to keep up to date with the shaders: it is drawn as in the game, so whatever that needs is
//! made, also by drivers that leave work for when a pipeline is first used.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_schema::{
    Actor, Blend, Cloth, Coat, Emitter, Fog, Hair, Label, Lamp, Paint, Projection, Shape,
    SlowThing, Sprite, Substance, TileChanges, Water,
};
use glam::Vec3;

use crate::{
    Art, Frame, Item, PlacedCloth, PlacedCoat, PlacedEffect, PlacedHair, PlacedLabel, PlacedLamp,
    PlacedMap, PlacedModel, PlacedPool, PlacedPuppet, PlacedRipple, PlacedSmoke, PlacedSprite,
    PlacedWater, SheetArt,
};

/// How much of the height of the picture each thing takes.
const SHARE: f32 = 0.5;
/// Metres to them with perspective.
const AWAY: f32 = 5.0;
/// Ticks since the effects began, so that they have particles.
const AGE: u64 = 30;

/// One of each kind of thing that may come later, in front of a camera. What is drawn is not seen, so they
/// are all in the same place.
#[derive(Clone, Debug)]
pub(crate) struct FirstTime {
    things: BTreeSet<SlowThing>,
    /// Each with its material, if it has one.
    models: Vec<(String, Option<String>)>,
    cloths: BTreeSet<String>,
    materials: Vec<String>,
    /// Each with one of its animations.
    sprites: Vec<(String, String)>,
    puppets: Vec<String>,
    maps: Vec<String>,
    blends: Vec<Blend>,
    effects: Vec<String>,
    font: Option<String>,
}

impl FirstTime {
    /// What the game said in `art` that may come, drawn with `models`.
    pub(crate) fn of(art: &Art, models: Vec<(String, Option<String>)>) -> Option<Self> {
        let first = |(name, sheet): (&String, &SheetArt)| {
            Some((name.clone(), sheet.sheet.animations.keys().next()?.clone()))
        };
        Some(Self {
            things: art.may_show.clone()?,
            models,
            cloths: art.coated_cloths.clone(),
            materials: art.materials.keys().cloned().collect(),
            sprites: art.sheets.iter().filter_map(first).collect(),
            puppets: art.puppets.keys().cloned().collect(),
            maps: art.maps.keys().cloned().collect(),
            blends: art
                .blends
                .iter()
                .copied()
                .chain([Blend::Over])
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            effects: art.effects.keys().cloned().collect(),
            font: art.fonts.keys().next().cloned(),
        })
    }

    pub(crate) fn has(&self, thing: SlowThing) -> bool {
        self.things.contains(&thing)
    }

    pub(crate) fn has_coated_cloth(&self) -> bool {
        !self.cloths.is_empty()
    }

    /// `frame` with one of each, moved by `step` so that the second picture has things that moved.
    pub(crate) fn frames(&self, frame: &Frame, step: f32) -> Vec<Frame> {
        // One lamp with flat shadows changes how everything is drawn, so both ways are needed.
        let ways = if self.has(SlowThing::FlatShadows) { &[false, true][..] } else { &[false] };
        ways.iter().map(|is_flat| self.frame(frame, step, *is_flat)).collect()
    }

    fn frame(&self, frame: &Frame, step: f32, is_flat: bool) -> Frame {
        let eye = Vec3::from(frame.camera.position);
        let way = Vec3::from(frame.camera.target) - eye;
        let (away, height) = match frame.camera.projection {
            // An arc is a little shorter than its height.
            Projection::Perspective { fov_degrees } => (AWAY, AWAY * fov_degrees.to_radians()),
            Projection::Orthographic { height } => (way.length(), height),
        };
        let middle = eye + way.normalize_or_zero() * away + Vec3::X * step * height * 0.05;
        let side = height * SHARE;
        let mut number = 1_u64 << 60;
        let mut item = |share: f32| {
            number = number.saturating_add(1);
            Item {
                id: number,
                shape: Shape::Box,
                position: middle.into(),
                rotation: [0.0, 0.0, 0.0, 1.0],
                size: [side * share; 3],
                color: [0.5; 3],
            }
        };
        let coat = |name: &String| Coat { name: name.clone(), numbers: BTreeMap::new() };
        let mut all = frame.clone();
        // What the level shows now comes with its own picture.
        all.models.clear();
        all.groups.clear();
        all.items.truncate(1);
        all.items.extend([item(0.3), Item { shape: Shape::Ball, ..item(0.3) }]);
        all.models.extend(self.models.iter().map(|(model, material)| PlacedModel {
            model: model.clone(),
            animation: None,
            expression: BTreeMap::new(),
            coat: material.as_ref().map(coat),
            item: item(1.0),
        }));
        all.coats.extend(self.materials.iter().map(|name| PlacedCoat {
            coat: coat(name),
            item: item(0.8),
            grid: None,
        }));
        for blend in &self.blends {
            let paint = Paint { blend: *blend, ..Paint::default() };
            all.sprites.extend(self.sprites.iter().map(|(sheet, animation)| PlacedSprite {
                sprite: Sprite {
                    sheet: sheet.clone(),
                    animation: animation.clone(),
                    start: 0,
                    flipped: false,
                },
                item: item(0.5),
                paint,
                blocks_light: false,
            }));
            all.maps.extend(self.maps.iter().map(|map| PlacedMap {
                map: map.clone(),
                changes: TileChanges::default(),
                item: item(0.5),
                paint,
                blocks_light: false,
            }));
            all.puppets.extend(self.puppets.iter().map(|name| PlacedPuppet {
                actor: Actor { name: name.clone(), flipped: false, turn: BTreeMap::new() },
                animation: None,
                item: item(0.5),
                paint,
            }));
        }
        all.effects.extend(self.effects.iter().map(|effect| PlacedEffect {
            emitter: Emitter { effect: effect.clone(), start: 0 },
            item: item(0.3),
            layer: 0,
            seed: 1,
            trail: Vec::new(),
        }));
        all.tick = all.tick.max(AGE);
        all.labels.extend(self.font.as_ref().filter(|_| self.has(SlowThing::Labels)).map(|font| {
            PlacedLabel {
                label: Label {
                    text: "A".to_string(),
                    font: font.clone(),
                    place: Default::default(),
                    size: side * 0.3,
                    color: [1.0; 3],
                    outline: None,
                },
                item: item(0.5),
                layer: 0,
            }
        }));
        if self.has(SlowThing::Fog) {
            all.fog.get_or_insert(Fog { visibility: 50.0, color: None, height: None, lit: true });
        }
        all.sun.shadows |= self.has(SlowThing::SunShadows);
        if self.has(SlowThing::Water) {
            let item = Item { position: (middle - Vec3::Y * side * 0.5).into(), ..item(1.0) };
            let water = Water {
                waves: 0.02,
                direction: [1.0, 0.0],
                flow: [0.0; 2],
                clarity: 5.0,
                foam: 0.5,
            };
            let ring =
                PlacedRipple { position: item.position, radius: 0.1 * side, height: 0.1, age: 0.1 };
            all.waters.push(PlacedWater { water, item });
            all.ripples.push(ring);
        }
        if self.has(SlowThing::Pools) {
            all.pools.push(pool(item(0.5)));
        }
        if self.has(SlowThing::Smoke) {
            all.smokes.push(PlacedSmoke {
                corner: (middle - side * 0.5).into(),
                side: side / 8.0,
                size: [8; 3],
                amounts: vec![120; 512],
                strength: 1.0,
                visibility: 1.0,
                color: [0.5; 3],
            });
        }
        let plain = self.has(SlowThing::Cloth).then_some(None);
        for name in plain.into_iter().chain(self.cloths.iter().map(Some)) {
            let point = |index: u8| {
                let [column, row] = [index % 4, index / 4].map(f32::from);
                let at = Vec3::new(column / 3.0 - 0.5, 0.5 - row / 3.0, 0.1 * column * row);
                (middle + at * side * 0.5).to_array()
            };
            all.cloths.push(PlacedCloth {
                cloth: Cloth::default(),
                coat: name.map(coat),
                item: item(0.5),
                points: (0..16).map(point).collect(),
                row: 4,
                on: None,
            });
        }
        if self.has(SlowThing::Hair) {
            let hair = Hair {
                length: 0.1,
                strands: 100,
                stiffness: 0.3,
                curl: 0.0,
                tip_color: None,
                guides: Vec::new(),
            };
            let lock = |root: [f32; 3]| {
                let root = middle + Vec3::from(root) * side * 0.25;
                [0.0, 1.0, 2.0, 3.0].map(|it| (root - Vec3::Y * 0.05 * it).to_array())
            };
            all.hairs.push(PlacedHair {
                points: hair.roots().into_iter().flat_map(lock).collect(),
                row: 4,
                hair,
                item: Item { shape: Shape::Ball, ..item(0.5) },
                on: None,
            });
        }
        all.lamps.retain(|it| is_flat || !it.lamp.flat_shadows);
        let lamps = [
            (self.has(SlowThing::Lamps), false, false),
            (self.has(SlowThing::LampShadows), true, false),
            (is_flat, false, true),
        ];
        for (_, shadows, flat_shadows) in lamps.into_iter().filter(|(is_there, ..)| *is_there) {
            let lamp = Lamp { reach: side * 2.0, shadows, flat_shadows, ..Lamp::default() };
            let item = Item { position: (middle + Vec3::Y * side * 0.7).into(), ..item(0.05) };
            all.lamps.push(PlacedLamp { lamp, item });
        }
        if self.has(SlowThing::Rooms) {
            all.rooms.push(item(4.0));
        }
        all
    }
}

/// A pool of four cells with a drop of something.
fn pool(item: Item) -> PlacedPool {
    let substance = Substance {
        density: 1_000.0,
        friction: 0.0,
        cohesion: 0.0,
        viscosity: 0.0,
        color: [0.5; 3],
        clarity: 1.0,
        grain: 0.5,
        shine: 0.5,
        light: 0.0,
        foam: 0.5,
        turns_into: BTreeMap::new(),
    };
    let cell = item.size[0] / 2.0;
    PlacedPool {
        item,
        cell,
        cells: [2; 2],
        substances: Arc::new(BTreeMap::from([(String::new(), substance)])),
        points: vec![[cell, cell, 0.0, 0.0, 0.5]],
        walls: vec![1.0; 16],
    }
}
