use forja_core::{Status, World};
use forja_render::{Frame, Item, PlacedMap, PlacedModel, PlacedSprite, RenderError};
use forja_schema::{Forces, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;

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
        shown.iter().map(|id| (id.clone(), json!(world.bodies.get(id)))).collect();
    Ok(json!({
        "status": status,
        "tick": world.tick(),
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

pub(crate) fn warn_of_hidden_events<S: Serialize>(
    envelope: Envelope,
    world: &World<S>,
) -> Envelope {
    match world.events_total().saturating_sub(EVENTS_SHOWN as u64) {
        0 => envelope,
        hidden => envelope.with_warning(format!("{hidden} earlier event(s) are not shown")),
    }
}

/// What the camera sees now.
pub(crate) fn frame_of<S: Serialize>(world: &World<S>, ticks_per_second: u32) -> Frame {
    let mut frame = Frame::new(world.camera.clone(), world.background);
    frame.sun = world.sun.clone();
    (frame.tick, frame.ticks_per_second) = (world.tick(), ticks_per_second);
    for body in world.bodies.values() {
        let item = Item {
            shape: body.shape,
            position: body.position.into(),
            rotation: body.rotation.to_array(),
            size: body.size.into(),
            color: body.color,
        };
        if let Some(model) = body.model.clone() {
            frame.models.push(PlacedModel { model, animation: body.animation.clone(), item });
        } else if let Some(sprite) = body.sprite.clone() {
            frame.sprites.push(PlacedSprite { sprite, item });
        } else if let Some(map) = body.map.clone() {
            frame.maps.push(PlacedMap { map, item });
        } else {
            frame.items.push(item);
        }
    }
    frame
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
            "Install a graphics driver; on Linux without a graphics card, the package mesa-vulkan-drivers.",
        ),
        RenderError::BadSize(..) | RenderError::TooMuch => {
            Envelope::bad_input(summary, Value::Null)
        }
        RenderError::Gpu(_) => Envelope::check_failed(summary, Value::Null),
    }
}
