//! What a level may show later, drawn once where nobody sees it while the level loads.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_pieces::Piece;
use forja_schema::{
    Actor, Blend, Cloth, Coat, Emitter, Hair, Label, Lamp, Paint, Projection, Shape, Sprite,
    TileChanges, Water,
};
use glam::Vec3;

use crate::{
    Art, Frame, Item, PlacedCloth, PlacedCoat, PlacedEffect, PlacedHair, PlacedLabel, PlacedLamp,
    PlacedMap, PlacedModel, PlacedPool, PlacedPuppet, PlacedRipple, PlacedSmoke, PlacedSprite,
    PlacedWater,
};

/// The kinds of things that a level may show and that none of its files name.
#[derive(Clone, Debug, Default)]
pub struct Shows {
    pub water: Option<Water>,
    pub smoke: bool,
    pub cloth: bool,
    pub hair: Option<Hair>,
    pub lamps: bool,
    pub lamp_shadows: bool,
    pub flat_shadows: bool,
    pub rooms: bool,
}

/// How much of the height of the picture each thing takes.
const SHARE: f32 = 0.5;

/// Every kind of thing that may come later, in front of a camera. What is drawn is not seen, so they are
/// all in the same place.
#[derive(Clone, Debug, Default)]
pub(crate) struct FirstTime {
    shows: Shows,
    models: BTreeSet<(String, Option<String>)>,
    cloths: BTreeSet<String>,
    /// Each with whether it only goes on the whole picture or fills.
    materials: BTreeSet<String>,
    sprites: Vec<(String, String)>,
    puppets: Vec<String>,
    maps: Vec<String>,
    blends: Vec<Blend>,
    effects: Vec<String>,
    font: Option<String>,
}

impl FirstTime {
    pub(crate) fn of(art: &Art) -> Self {
        let plain = art.models.keys().map(|it| (it.clone(), None));
        let coated = art.coated_models.iter().map(|(model, it)| (model.clone(), Some(it.clone())));
        let first = |(name, sheet): (&String, &crate::SheetArt)| {
            Some((name.clone(), sheet.sheet.animations.keys().next()?.clone()))
        };
        Self {
            shows: art.shows.clone(),
            models: plain.chain(coated).collect(),
            cloths: art.coated_cloths.clone(),
            materials: art.materials.keys().cloned().collect(),
            sprites: art.sheets.iter().filter_map(first).collect(),
            puppets: art.puppets.keys().cloned().collect(),
            maps: art.maps.keys().cloned().collect(),
            blends: art.blends.clone(),
            effects: art.effects.keys().cloned().collect(),
            font: art.fonts.keys().next().cloned(),
        }
    }

    pub(crate) fn has_cloth(&self) -> (bool, bool) {
        (self.shows.cloth, !self.cloths.is_empty())
    }

    pub(crate) fn has_hair(&self) -> bool {
        self.shows.hair.is_some()
    }

    /// `frame` with one of each, moved by `step`, so that two of them show things that move.
    pub(crate) fn frames(&self, frame: &Frame, step: f32) -> Vec<Frame> {
        // One lamp with flat shadows changes how everything is drawn, so both ways are needed.
        let ways = if self.shows.flat_shadows { &[false, true][..] } else { &[false] };
        ways.iter().map(|is_flat| self.frame(frame, step, *is_flat)).collect()
    }

    fn frame(&self, frame: &Frame, step: f32, is_flat: bool) -> Frame {
        let eye = Vec3::from(frame.camera.position);
        let way = Vec3::from(frame.camera.target) - eye;
        let (away, height) = match frame.camera.projection {
            Projection::Perspective { fov_degrees } => {
                (5.0, 10.0 * (fov_degrees.to_radians() / 2.0).tan())
            }
            Projection::Orthographic { height } => (way.length(), height),
        };
        let middle = eye + way.normalize_or_zero() * away + Vec3::X * step * height * 0.05;
        let side = height * SHARE;
        let mut number = 1_u64 << 60;
        let mut item = |share: f32| {
            number += 1;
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
        let blends = if self.blends.is_empty() { &[Blend::default()][..] } else { &self.blends };
        for blend in blends {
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
        // Particles have been born some time ago.
        all.tick = all.tick.max(30);
        all.labels.extend(self.font.as_ref().map(|font| PlacedLabel {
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
        }));
        let Shows { water, smoke, cloth, hair, lamps, lamp_shadows, flat_shadows, rooms } =
            self.shows.clone();
        if let Some(water) = water {
            let item = Item { position: (middle - Vec3::Y * side * 0.5).into(), ..item(1.0) };
            all.waters.push(PlacedWater { water, item });
            all.ripples.push(PlacedRipple {
                position: item.position,
                radius: 0.1 * side,
                height: 0.1,
                age: 0.1,
            });
        }
        if smoke {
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
        let point = |column: usize, row: usize| {
            let at = |it: usize| (it as f32 / 3.0 - 0.5) * side * 0.5;
            (middle + Vec3::new(at(column), -at(row), 0.01 * (column * row) as f32)).to_array()
        };
        if cloth || !self.cloths.is_empty() {
            let coats = cloth.then_some(None).into_iter().chain(self.cloths.iter().map(Some));
            all.cloths.extend(coats.map(|name| PlacedCloth {
                cloth: Cloth::default(),
                coat: name.map(coat),
                item: item(0.5),
                points: (0..16).map(|it| point(it % 4, it / 4)).collect(),
                row: 4,
                on: None,
            }));
        }
        if let Some(hair) = hair {
            let roots = hair.roots();
            let ball = Item { shape: Shape::Ball, ..item(0.5) };
            let locks = roots.iter().flat_map(|root| {
                let root = middle + Vec3::from(*root) * side * 0.25;
                (0..4).map(move |it| (root - Vec3::Y * 0.05 * it as f32).to_array())
            });
            all.hairs.push(PlacedHair {
                points: locks.collect(),
                row: 4,
                hair,
                item: ball,
                on: None,
            });
        }
        if !is_flat {
            all.lamps.retain(|it| !it.lamp.flat_shadows);
        }
        let mut lamp = |shadows, flat_shadows| {
            let lamp = Lamp { reach: side * 2.0, shadows, flat_shadows, ..Lamp::default() };
            let item = Item { position: (middle + Vec3::Y * side * 0.7).into(), ..item(0.05) };
            all.lamps.push(PlacedLamp { lamp, item });
        };
        if lamps {
            lamp(false, false);
        }
        if lamp_shadows {
            lamp(true, false);
        }
        if flat_shadows && is_flat {
            lamp(false, true);
        }
        if rooms {
            all.rooms.push(item(4.0));
        }
        all
    }
}
