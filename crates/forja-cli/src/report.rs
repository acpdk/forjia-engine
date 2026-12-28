use std::collections::BTreeMap;

use forja_core::{Game, SmokeCloud, SmokeHole, Status, Vec3, World};
use forja_render::{
    Frame, Item, OnBone, PastPlace, PlacedCloth, PlacedEffect, PlacedHair, PlacedHole, PlacedLabel,
    PlacedLamp, PlacedMap, PlacedModel, PlacedSmoke, PlacedSprite, PlacedWater, RenderError,
};
use forja_schema::{Fog, Forces, Regions, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::menu::lines_of;

const EVENTS_SHOWN: usize = 50;
const LOOPS_SHOWN: usize = 50;
/// The graphics card loses the millimetres farther than this from the origin.
const ORIGIN_METRES: f32 = 4_096.0;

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

/// The menu that is open, to choose in it without a picture.
pub(crate) fn describe_menu<S>(world: &World<S>, name: &str, entry: usize) -> Value {
    let entries = world.menus.get(name).map(|menu| &menu.entries);
    let names: Vec<_> = entries.into_iter().flatten().map(|entry| &entry.name).collect();
    json!({ "name": name, "chosen": names.get(entry), "entries": names })
}

/// An entity as the rules see it. One of cloth or hair also says how that is.
fn entity<S: Serialize>(world: &World<S>, id: &str) -> Value {
    let mut entity = json!(world.bodies.get(id).or_else(|| world.body_away(id)));
    if let (Some(fields), Some(soft)) = (entity.as_object_mut(), world.soft_thing(id)) {
        fields.insert("soft".into(), json!(soft.report()));
    }
    entity
}

pub(crate) fn warn_of_hidden_events<S: Serialize>(
    envelope: Envelope,
    world: &World<S>,
) -> Envelope {
    match world.events_total().saturating_sub(world.events().len().min(EVENTS_SHOWN) as u64) {
        0 => envelope,
        hidden => envelope.with_warning(format!("{hidden} earlier event(s) are not shown")),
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

/// The middle of the picture, from which its places are measured: a multiple of [`ORIGIN_METRES`]
/// near the camera, and 0 around the origin of the level.
fn origin_of([x, y, z]: [f32; 3], fog: Option<&Fog>) -> Vec3 {
    let nearest = |at: f32| (at / ORIGIN_METRES).round() * ORIGIN_METRES;
    let has_heights = fog.is_some_and(|fog| fog.height.is_some());
    Vec3::new(nearest(x), if has_heights { 0.0 } else { nearest(y) }, nearest(z))
}

/// What the camera sees now.
pub(crate) fn frame_of<G: Game>(world: &World<G::State>) -> Frame {
    let mut camera = world.camera.clone();
    let origin = origin_of(camera.position, world.fog.as_ref());
    for place in [&mut camera.position, &mut camera.target] {
        *place = (Vec3::from(*place) - origin).into();
    }
    let mut frame = Frame::new(camera, world.background);
    frame.sun = world.sun.clone();
    frame.sky = world.sky.clone();
    (frame.fog, frame.look) = (world.fog.clone(), world.look.clone());
    frame.texts = world.texts.values().cloned().collect();
    if let Some((name, entry)) = world.open_menu_entry() {
        frame
            .texts
            .extend(world.menus.get(name).map(|menu| lines_of(menu, entry)).unwrap_or_default());
    }
    (frame.tick, frame.tick_seconds) = (world.tick(), G::TICK_SECONDS);
    frame.smokes = world.smoke_clouds().map(|it| placed_smoke(it, origin)).collect();
    let holes = world.smoke_holes();
    let holes = holes.map(|SmokeHole { from, to, radius, .. }| {
        ((from - origin).into(), (to - origin).into(), radius)
    });
    frame.smoke_holes = holes.map(|(from, to, radius)| PlacedHole { from, to, radius }).collect();
    for (name, body) in &world.bodies {
        let id = number_of(name);
        let item = Item {
            id,
            shape: body.shape,
            position: (body.position - origin).into(),
            rotation: body.rotation.to_array(),
            size: body.size.into(),
            color: body.color,
        };
        if let Some(lamp) = body.lamp.clone() {
            frame.lamps.push(PlacedLamp { lamp, item });
        }
        if let Some(label) = body.label.clone() {
            frame.labels.push(PlacedLabel { label, item });
        }
        if let Some(water) = body.water.clone() {
            frame.waters.push(PlacedWater { water, item });
        }
        if body.room {
            frame.rooms.push(item);
        }
        if let Some(emitter) = body.emitter.clone() {
            let trail = world.trail(name).map(|past| PastPlace {
                tick: past.tick,
                position: (past.position - origin).into(),
                rotation: past.rotation.to_array(),
            });
            frame.effects.push(PlacedEffect { emitter, item, seed: id, trail: trail.collect() });
        }
        let soft = world.soft_thing(name).map(|soft| {
            let worn = body.worn.as_ref();
            let bone = worn.and_then(|worn| Some((number_of(&worn.by), worn.bone.clone()?)));
            let on = bone.map(|(model, bone)| OnBone { model, bone });
            let points: Vec<[f32; 3]> =
                soft.points.iter().map(|it| (*it - origin).into()).collect();
            (points, soft.row, on)
        });
        if let Some(((points, row, on), cloth)) = soft.clone().zip(body.cloth.clone()) {
            frame.cloths.push(PlacedCloth { cloth, item, points, row, on });
            continue;
        }
        let has_hair = body.hair.is_some();
        if let Some(((points, row, on), hair)) = soft.zip(body.hair.clone()) {
            frame.hairs.push(PlacedHair { hair, item, points, row, on });
        }
        if let Some(model) = body.model.clone() {
            let (animation, expression) = (body.animation.clone(), body.expression.clone());
            frame.models.push(PlacedModel { model, animation, expression, item });
        } else if let Some(sprite) = body.sprite.clone() {
            frame.sprites.push(PlacedSprite { sprite, item });
        } else if let Some(map) = body.map.clone() {
            frame.maps.push(PlacedMap { map, item });
        } else if body.emitter.is_none()
            && body.lamp.is_none()
            && body.smoke.is_none()
            && body.water.is_none()
            && !body.room
            && !has_hair
        {
            frame.items.push(item);
        }
    }
    frame
}

/// The number of an entity by its name: FNV-1a.
fn number_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn placed_smoke(cloud: SmokeCloud, origin: Vec3) -> PlacedSmoke {
    let SmokeCloud { corner, side, size, amounts, strength, visibility, color } = cloud;
    let size = size.map(|places| u32::try_from(places).unwrap_or(u32::MAX));
    PlacedSmoke {
        corner: (corner - origin).into(),
        side,
        size,
        amounts,
        strength,
        visibility,
        color,
    }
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
