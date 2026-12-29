//! Experiment: what each picture of a play takes at several resolutions, for `experiments/rehearsal`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use forja_core::Game;
use forja_render::{RenderError, Renderer};
use forja_schema::Look;
use serde_json::json;

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::write_text;
use crate::report::{frame_of, render_failure};
use crate::times::Clock;

#[derive(clap::Args)]
pub(crate) struct TraceOptions {
    #[command(flatten)]
    files: Files,
    #[arg(long, default_value_t = 480)]
    width: u32,
    #[arg(long, default_value_t = 270)]
    height: u32,
    /// Shares of the width and height; the whole play is drawn with each
    #[arg(long, value_delimiter = ',', default_value = "1")]
    shares: Vec<f32>,
    /// Draw one of so many pictures
    #[arg(long, default_value_t = 1)]
    every: u64,
    /// CSV to write as .txt: tick, x, z, yaw and the milliseconds at each share
    #[arg(long)]
    out: PathBuf,
}

pub(crate) fn trace<G: Game>(game: &G, options: &TraceOptions) -> Result<Envelope, Envelope> {
    let (levels, inputs) = options.files.read(game)?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    let size = (options.width, options.height);
    let ticks = u64::from(G::TICKS_PER_SECOND / G::PICTURES_PER_SECOND).max(1);
    let mut rows: Vec<String> = Vec::new();
    for (pass, share) in options.shares.iter().enumerate() {
        let mut replay = options.files.from.replay(game, &levels, &inputs)?;
        let art = levels.load_art(replay.world().level(), replay.world().look.as_ref())?;
        renderer.load(&art).map_err(render_failure)?;
        let mut picture = 0_usize;
        while replay.step() {
            let tick = replay.world().ticks_played();
            if tick % ticks.saturating_mul(options.every) != 0 {
                continue;
            }
            let mut frame = frame_of::<G>(replay.world());
            frame.look = Some(Look { resolution: *share, ..frame.look.unwrap_or_default() });
            let time = {
                if picture == 0 {
                    warm(&renderer, &frame, size).map_err(render_failure)?;
                }
                let start = Clock::start();
                renderer.draw(&frame, size.0, size.1).map_err(render_failure)?;
                start.now()
            };
            if pass == 0 {
                let camera = &replay.world().camera;
                let ([x, _, z], [to_x, _, to_z]) = (camera.position, camera.target);
                rows.push(format!("{tick},{x:.3},{z:.3},{:.4}", (to_x - x).atan2(to_z - z)));
            }
            if let Some(row) = rows.get_mut(picture) {
                write!(row, ",{:.3}", millis(time)).unwrap_or_default();
            }
            picture = picture.saturating_add(1);
        }
    }
    write(&options.out, &rows)?;
    let data = json!({ "adapter": renderer.adapter_name(), "pictures": rows.len() });
    Ok(Envelope::success("traced".to_owned(), data))
}

fn warm(
    renderer: &Renderer,
    frame: &forja_render::Frame,
    size: (u32, u32),
) -> Result<(), RenderError> {
    (0..5).try_for_each(|_| renderer.draw(frame, size.0, size.1))
}

fn write(path: &Path, rows: &[String]) -> Result<(), Envelope> {
    write_text(path, &(rows.join("\n") + "\n"))
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
