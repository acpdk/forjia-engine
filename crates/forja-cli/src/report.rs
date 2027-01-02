use std::collections::BTreeMap;

use forja_core::{Game, Ripple, SmokeCloud, SmokeHole, Status, World};
use forja_render::{
    Frame, Item, OnBone, PastPlace, PlacedCloth, PlacedCoat, PlacedEffect, PlacedGrid, PlacedGroup,
    PlacedHair, PlacedHole, PlacedLabel, PlacedLamp, PlacedMap, PlacedModel, PlacedPiece,
    PlacedPool, PlacedPuppet, PlacedRipple, PlacedSmoke, PlacedSprite, PlacedWater, Quality,
    RenderError,
};
use forja_schema::{Forces, Regions, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::menu::lines_of;

const EVENTS_SHOWN: usize = 50;
const LOOPS_SHOWN: usize = 50;

/// The game as it is now: ending, state, forces, sounds that last, last events and the entities asked for.
pub(crate) fn describe<S: Serialize>(
    world: &World<S>,
    status: Status,
    forces: &Forces,
    loops: &[SoundLoop],
    shown: &[String],
) -> Result<Value, Envelope> {
    let hash = world.hash().map_err(|error| unwritable_state(&error))?;
    let state = serde_json::to_value(&world.state).map_err(|error| unwritable_state(&error))?;
    let hidden = world.events().len().saturating_sub(EVENTS_SHOWN);
    let entities: serde_json::Map<String, Value> =
        shown.iter().map(|id| (id.clone(), entity(world, id))).collect();
    Ok(json!({
        "status": status,
        "tick": world.ticks_played(),
        "menu": world.open_menu_entry().map(|(name, entry)| describe_menu(world, name, entry)),
        "level": world.level(),
        "regions": world.regions().collect::<Vec<_>>(),
        "hash": format!("{hash:016x}"),
        "state": state,
        "forces": forces,
        "sound_loops": loops.iter().take(LOOPS_SHOWN).collect::<Vec<_>>(),
        "sound_loops_total": loops.len(),
        "events": world.events().skip(hidden).collect::<Vec<_>>(),
        "events_total": world.events_total(),
        "entities": entities,
    }))
}

/// The particles of each entity in the order of [`frame_of`], to check them without looking at the
/// picture, and a warning for each effect that nobody has.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn describe_effects<S>(
    world: &World<S>,
    shown: &[Option<(usize, f32)>],
) -> (Vec<Value>, Vec<String>) {
    let emitters = world.bodies.iter().filter_map(|(id, body)| Some((id, body.emitter.as_ref()?)));
    let (mut described, mut unknown) = (Vec::new(), Vec::new());
    for ((id, emitter), shown) in emitters.zip(shown) {
        let effect = &emitter.effect;
        match shown {
            Some((particles, covers)) => described.push(json!({
                "entity": id, "effect": effect, "particles": particles,
                "covers": (f64::from(*covers) * 1000.0).round() / 1000.0,
            })),
            None => unknown
                .push(format!("`{id}` shows nothing: `effects` of the scene has no `{effect}`")),
        }
    }
    (described, unknown)
}

/// The menu that is open, to choose in it without a picture.
pub(crate) fn describe_menu<S>(world: &World<S>, name: &str, entry: usize) -> Value {
    let entries = world.menus.get(name).map(|menu| &menu.entries);
    let names: Vec<_> = entries.into_iter().flatten().map(|entry| &entry.name).collect();
    json!({ "name": name, "chosen": names.get(entry), "entries": names })
}

/// An entity as the rules see it. One of cloth or hair also says how that is, and a puppet where its
/// bones are.
fn entity<S: Serialize>(world: &World<S>, id: &str) -> Value {
    let mut entity = json!(world.bodies.get(id).or_else(|| world.body_away(id)));
    if let (Some(fields), Some(soft)) = (entity.as_object_mut(), world.soft_thing(id)) {
        fields.insert("soft".into(), json!(soft.report()));
    }
    // The depth of every point of what was dug would fill the report.
    if let Some(dug) = entity.pointer_mut("/changed_tiles/dug")
        && let Some(body) = world.bodies.get(id)
    {
        let shares = body.changed_tiles.shares(body.map.as_deref().unwrap_or_default());
        *dug = shares
            .map(|it| json!([it.0, it.1, f64::from((it.2 * 100.0).round()) / 100.0]))
            .collect();
    }
    let bones = world.bones(id);
    if let Some(fields) = entity.as_object_mut().filter(|_| !bones.is_empty()) {
        fields.insert("bones".into(), json!(bones));
    }
    entity
}

pub(crate) fn with_warnings<S: Serialize>(envelope: Envelope, world: &World<S>) -> Envelope {
    let late = world.late_effects().iter().fold(envelope, |envelope, (effect, tick)| {
        envelope.with_warning(format!(
            "the rules turned on `{effect}` of `look` in tick {tick}, which may stop the picture for \
             a moment, leave models out of the light, or leave all dry: add a look with it to `other_looks` of the scene"
        ))
    });
    let late = world.late_things().iter().fold(late, |envelope, (thing, tick)| {
        let thing = thing.name();
        envelope.with_warning(format!(
            "the rules made `{thing}` appear in tick {tick}, which may stop the picture for a moment: \
             add \"{thing}\" to `may_show` of the scene"
        ))
    });
    let focus = world.look.as_ref().and_then(|look| look.focus.as_ref());
    let missing = focus.into_iter().flat_map(|focus| &focus.on);
    let missing = missing.filter(|id| !world.bodies.contains_key(*id));
    let late = missing.fold(late, |envelope, id| {
        envelope.with_warning(format!("`focus` of `look` names `{id}`, which is not in the level"))
    });
    match world.events_total().saturating_sub(world.events().len().min(EVENTS_SHOWN) as u64) {
        0 => late,
        hidden => late.with_warning(format!("{hidden} earlier event(s) are not shown")),
    }
}

/// Says which of the entities asked for are in a region that is not in the game now.
pub(crate) fn warn_of_regions_away<S: Serialize>(
    envelope: Envelope,
    world: &World<S>,
    shown: &[String],
) -> Envelope {
    let here: Vec<String> = world.regions().collect();
    let is_away = |id: &&String| {
        let region = id.split_once('.').map(|(region, _)| region);
        !world.bodies.contains_key(*id) && region.is_some_and(|it| here.iter().all(|at| at != it))
    };
    shown.iter().filter(is_away).fold(envelope, |envelope, id| {
        envelope.with_warning(format!(
            "`{id}` is far from the player, in a region that is not in the game now: it is shown as \
             it was left, or `null` when it is as its file says or was removed"
        ))
    })
}

/// How large the map of a scene is.
pub(crate) fn describe_regions(regions: &Regions) -> Value {
    let (columns, rows) = regions.size();
    let (most, cell) = regions.most_near(|entities| entities.len() as u64);
    json!({
        "columns": columns,
        "rows": rows,
        "files": regions.files().map(|(name, all)| (name, all.len())).collect::<BTreeMap<_, _>>(),
        "most_entities_at_once": most,
        "most_entities_around": cell,
    })
}

/// What the camera sees now.
pub(crate) fn frame_of<G: Game>(world: &World<G::State>) -> Frame {
    level_frame_of::<G>(world).measured_from_near()
}

/// The same with the places of the level, however far they are.
pub(crate) fn level_frame_of<G: Game>(world: &World<G::State>) -> Frame {
    let mut frame = Frame::new(world.camera.clone(), world.background);
    frame.sun = world.sun.clone();
    frame.sky = world.sky.clone();
    (frame.fog, frame.look) = (world.fog.clone(), world.look.clone());
    frame.wind = world.wind.clone();
    let focus = world.look.as_ref().and_then(|look| look.focus.as_ref());
    frame.texts = world.texts.values().cloned().collect();
    if let Some((name, entry)) = world.open_menu_entry() {
        frame
            .texts
            .extend(world.menus.get(name).map(|menu| lines_of(menu, entry)).unwrap_or_default());
    }
    (frame.tick, frame.tick_seconds) = (world.tick(), G::TICK_SECONDS);
    frame.ripples =
        world.ripples().map(|it| placed_ripple(it, world.tick(), G::TICK_SECONDS)).collect();
    frame.smokes = world.smoke_clouds().map(placed_smoke).collect();
    let holes = world.smoke_holes();
    let holes = holes.map(|SmokeHole { from, to, radius, .. }| (from.into(), to.into(), radius));
    frame.smoke_holes = holes.map(|(from, to, radius)| PlacedHole { from, to, radius }).collect();
    for (name, body) in &world.bodies {
        let id = number_of(name);
        let item = Item {
            id,
            shape: body.shape,
            position: body.position.into(),
            rotation: body.rotation.to_array(),
            size: body.size.into(),
            color: body.color,
        };
        if focus.is_some_and(|focus| focus.on.contains(name)) {
            frame.focused.push(item);
        }
        if let Some(lamp) = body.lamp.clone() {
            frame.lamps.push(PlacedLamp { lamp, item });
        }
        if let Some(label) = body.label.clone() {
            frame.labels.push(PlacedLabel { label, item, layer: body.paint.layer });
        }
        if let Some(water) = body.water.clone() {
            frame.waters.push(PlacedWater { water, item });
        }
        if let Some((pool, view)) = body.pool.as_ref().zip(world.pool(name)) {
            let points = view.points().map(|it| {
                // Neighbours have marks in steps, which would be seen as stripes.
                let mixed = (it.mark ^ (it.mark >> 7)).wrapping_mul(0x9E3B);
                let mark = f32::from(mixed ^ (mixed >> 9)) / f32::from(u16::MAX);
                [it.place.x, it.place.y, f32::from(it.substance), it.speed.length(), mark]
            });
            frame.pools.push(PlacedPool {
                item,
                cell: pool.cell,
                cells: view.cells,
                substances: view.substances.clone(),
                points: points.collect(),
                walls: view.walls().to_vec(),
            });
            continue;
        }
        if body.room {
            frame.rooms.push(item);
        }
        if let Some(emitter) = body.emitter.clone() {
            let trail = world.trail(name).map(|past| PastPlace {
                tick: past.tick,
                position: past.position.into(),
                rotation: past.rotation.to_array(),
            });
            frame.effects.push(PlacedEffect {
                emitter,
                item,
                layer: body.paint.layer,
                seed: id,
                trail: trail.collect(),
            });
        }
        let soft = world.soft_thing(name).map(|soft| {
            let worn = body.worn.as_ref();
            let bone = worn.and_then(|worn| Some((number_of(&worn.by), worn.bone.clone()?)));
            let on = bone.map(|(model, bone)| OnBone { model, bone });
            let points: Vec<[f32; 3]> = soft.points.iter().map(|it| it.to_array()).collect();
            (points, soft.row, on)
        });
        if let Some(((points, row, on), cloth)) = soft.clone().zip(body.cloth.clone()) {
            frame.cloths.push(PlacedCloth {
                cloth,
                coat: body.material.clone(),
                item,
                points,
                row,
                on,
            });
            continue;
        }
        let has_hair = body.hair.is_some();
        if let Some(((points, row, on), hair)) = soft.zip(body.hair.clone()) {
            frame.hairs.push(PlacedHair { hair, item, points, row, on });
        }
        if let Some(model) = body.model.clone() {
            let (animation, expression) = (body.animation.clone(), body.expression.clone());
            let coat = body.material.clone();
            let placed = PlacedModel { model, animation, expression, coat, item };
            match body.copies.as_ref().and_then(|it| world.copies(it)) {
                Some(copies) => {
                    frame.groups.push(PlacedGroup { model: placed, copies: copies.clone() });
                }
                None => frame.models.push(placed),
            }
        } else if let Some(land) = &body.land {
            let model = format!("land/{land}");
            let (animation, expression) = (None, BTreeMap::new());
            let coat = body.material.clone();
            frame.models.push(PlacedModel { model, animation, expression, coat, item });
        } else if let Some(piece) = body.piece {
            frame.pieces.push(PlacedPiece { piece, item });
        } else if let Some(sprite) = body.sprite.clone() {
            let blocks_light = body.blocks_light;
            frame.sprites.push(PlacedSprite { sprite, item, paint: body.paint, blocks_light });
        } else if let Some(actor) = body.puppet.clone() {
            let animation = body.animation.clone();
            frame.puppets.push(PlacedPuppet { actor, animation, item, paint: body.paint });
        } else if let Some(map) = body.map.clone() {
            frame.maps.push(PlacedMap {
                map,
                changes: body.changed_tiles.clone(),
                item,
                paint: body.paint,
                blocks_light: body.blocks_light,
            });
        } else if body.emitter.is_none()
            && body.lamp.is_none()
            && body.smoke.is_none()
            && body.water.is_none()
            && !body.room
            && !has_hair
        {
            match body.material.clone() {
                Some(coat) => {
                    let grid = body.grid.as_ref();
                    let grid =
                        grid.map(|it| PlacedGrid { size: it.size(), cells: it.cells().to_vec() });
                    frame.coats.push(PlacedCoat { coat, item, grid });
                }
                None => frame.items.push(item),
            }
        }
    }
    frame.quality = Quality::of(&frame);
    frame
}

/// The number of an entity by its name: FNV-1a.
pub(crate) fn number_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn placed_ripple(ripple: &Ripple, tick: u64, tick_seconds: f32) -> PlacedRipple {
    let Ripple { tick: start, position, flow, radius, height } = *ripple;
    let age = tick.saturating_sub(start) as f32 * tick_seconds;
    PlacedRipple { position: (position + flow * age).into(), radius, height, age }
}

fn placed_smoke(cloud: SmokeCloud) -> PlacedSmoke {
    let SmokeCloud { corner, side, size, amounts, strength, visibility, color } = cloud;
    let size = size.map(|places| u32::try_from(places).unwrap_or(u32::MAX));
    PlacedSmoke { corner: corner.into(), side, size, amounts, strength, visibility, color }
}

pub(crate) fn status_name(status: Status) -> &'static str {
    match status {
        Status::Playing => "Still playing",
        Status::Won => "Won",
        Status::Lost => "Lost",
    }
}

pub(crate) fn unwritable_state(error: &dyn std::error::Error) -> Envelope {
    Envelope::check_failed(format!("the game's own state cannot be shown: {error}"), Value::Null)
}

pub(crate) fn render_failure(error: RenderError) -> Envelope {
    let summary = error.to_string();
    match error {
        RenderError::NoAdapter(_) => Envelope::tool_missing(
            summary,
            if cfg!(target_arch = "wasm32") {
                "Update the browser or use another one, and open the page with https or from localhost."
            } else {
                "Install a graphics driver; on Linux without a graphics card, the package mesa-vulkan-drivers."
            },
        ),
        RenderError::BadSize(..)
        | RenderError::TooMuch
        | RenderError::TooManyParticles
        | RenderError::TooManyLetters => Envelope::bad_input(summary, Value::Null),
        RenderError::Gpu(_) => Envelope::check_failed(summary, Value::Null),
    }
}
