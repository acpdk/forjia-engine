use clap::Args;
use forja_core::{Game, Replay, Simulation};
use forja_render::{Renderer, SeenDistances};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::read_inputs;
use crate::levels::LevelFiles;
use crate::report::{frame_of, render_failure};

#[derive(Args)]
pub(crate) struct RehearseOptions {
    scene: String,
    /// Logs of whole plays, best of players that go to different places
    #[arg(long, num_args = 1.., required = true)]
    inputs: Vec<String>,
}

/// Plays every log, looks at one picture of each second, and says where the maps of the sun should end.
pub(crate) fn rehearse<G: Game>(game: &G, options: &RehearseOptions) -> Result<Envelope, Envelope> {
    let levels = LevelFiles::read(game, &options.scene)?;
    let logs: Vec<_> =
        options.inputs.iter().map(|path| read_inputs::<G>(path)).collect::<Result<_, _>>()?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    renderer.load(&levels.load_art(None, None)?).map_err(render_failure)?;
    let mut seen = SeenDistances::default();
    let mut pictures = 0_u32;
    for inputs in &logs {
        let mut replay = Replay::of(Simulation::new(game, levels.levels()), inputs);
        // Another level has its own sun, so it is rehearsed alone.
        while replay.world().level().is_none() {
            let frame = frame_of::<G>(replay.world());
            let has_looked = seen.look(&renderer, &frame).map_err(render_failure)?;
            pictures = pictures.saturating_add(has_looked.into());
            let next = replay.world().ticks_played().saturating_add(u64::from(G::TICKS_PER_SECOND));
            replay.run_until(next);
            if replay.world().ticks_played() < next {
                break;
            }
        }
    }
    if pictures == 0 {
        let summary = "the camera has no perspective, so nothing changes with the distance";
        return Err(Envelope::check_failed(summary, Value::Null));
    }
    let ends = seen.shadow_ends();
    let data = json!({
        "pictures": pictures,
        "shadow_ends": ends.map(|it| it.metres),
        "times_coarser_than_the_picture": ends.map(|it| {
            let [before, after] = it.coarser.map(times);
            json!({ "without": before, "with": after })
        }),
    });
    Ok(match ends {
        None => Envelope::success("The shadows of the sun are already where they are seen", data),
        Some(_) => Envelope::success(
            "The shadows of the sun can be finer where they are seen",
            data,
        )
        .with_next(
            "Write `shadow_ends` in the `sun` of the scene. Do it again when the level changes.",
        ),
    })
}

/// From powers of 2.
#[allow(clippy::disallowed_methods, reason = "only this answer depends on it")]
fn times(power: f64) -> f64 {
    power.exp2()
}
