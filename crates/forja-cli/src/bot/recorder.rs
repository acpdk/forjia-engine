use forja_schema::{FORMAT_VERSION, InputFrame, InputLog, InputSpan};

/// Writes down what is held in each tick, as an input log.
#[derive(Default)]
pub(super) struct Recorder {
    spans: Vec<InputSpan>,
    held: InputFrame,
    since: u64,
}

impl Recorder {
    /// `frame` is held in `tick`.
    pub(super) fn note(&mut self, tick: u64, frame: &InputFrame) {
        if self.held != *frame {
            self.close(tick);
            self.held = frame.clone();
        }
    }

    pub(super) fn finish(mut self, ticks: u64) -> InputLog {
        self.close(ticks);
        InputLog { format: FORMAT_VERSION, ticks, spans: self.spans }
    }

    fn close(&mut self, tick: u64) {
        let held = std::mem::take(&mut self.held);
        if tick > self.since && held != InputFrame::default() {
            let InputFrame { actions, axes, menu_entry } = held;
            self.spans.push(InputSpan { from: self.since, to: tick, actions, axes, menu_entry });
        }
        self.since = tick;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_same_frames_that_were_held() {
        let frame = |actions: &[&str], x: f32| InputFrame {
            actions: actions.iter().map(ToString::to_string).collect(),
            axes: (x != 0.0).then(|| ("x".to_string(), x)).into_iter().collect(),
            menu_entry: None,
        };
        let held = [
            frame(&[], 0.0),
            frame(&["jump"], 0.0),
            frame(&["jump"], 0.0),
            frame(&["jump"], -1.0),
            frame(&[], 0.0),
            frame(&[], 1.0),
        ];
        let mut recorder = Recorder::default();
        for (tick, frame) in held.iter().enumerate() {
            recorder.note(tick as u64, frame);
        }
        let log = recorder.finish(held.len() as u64);
        assert_eq!((log.ticks, log.spans.len()), (6, 3));
        for (tick, frame) in held.iter().enumerate() {
            assert_eq!(log.at(tick as u64), *frame, "tick {tick}");
        }
    }
}
