use forja_core::Game;
use forja_platform::{Platform, WindowOptions};
use forja_render::WindowRenderer;
use serde_json::json;

use crate::commands::{Files, marks_of, warn_of_early_end};
use crate::envelope::Envelope;
use crate::play::{platform_failure, program_name};
use crate::report::{frame_of, render_failure};

/// Plays until `tick` and leaves in the page what the camera sees, as large as the page: a browser
/// writes no files.
pub(crate) async fn capture<G: Game>(
    game: &G,
    files: &Files,
    tick: u64,
    (bindings, shake): (Option<&str>, u8),
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let replay = files.from.replay_until(game, &levels, &inputs, tick)?;
    let art = levels.load_art(replay.world().level(), replay.world().look.as_ref())?;
    let mut platform = Platform::new().map_err(platform_failure)?;
    let options = WindowOptions {
        title: program_name(),
        size: (0, 0),
        fullscreen: false,
        capture_mouse: false,
        close_on_escape: false,
    };
    let window = platform.open_window(&options).map_err(platform_failure)?;
    let size = platform.window_pixels();
    let marks = marks_of::<G>(bindings, &art, size)?;
    let mut renderer = WindowRenderer::open(window, false).await.map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    let frame = frame_of::<G>(replay.world(), size, shake);
    let is_shown = renderer.show_alone(&frame, &marks, size).map_err(render_failure)?;
    renderer.all_shown().await;
    platform.show_window().map_err(platform_failure)?;
    let reached = replay.world().ticks_played();
    let (width, height) = size;
    let data = json!({ "file": null, "tick": reached, "width": width, "height": height });
    if !is_shown {
        return Err(Envelope::check_failed("The page could not show the picture", data));
    }
    let envelope = Envelope::success(format!("The page shows the picture of tick {reached}"), data);
    Ok(warn_of_early_end(envelope, reached, tick))
}
