use std::path::Path;

use forja_core::{Game, controls_of};
use forja_schema::{FORMAT_VERSION, InputFrame, InputLog, InputSpan, MAX_FILE_BYTES, MAX_SPANS};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::write_text;
use crate::levels::LevelFiles;

/// Room in the file for what is not a span.
const BYTES_AROUND: u64 = 1024;

/// Writes down what is held in each tick, as an input log.
#[derive(Default)]
pub(crate) struct Recorder {
    spans: Vec<InputSpan>,
    /// What the spans take in a file.
    bytes: u64,
    held: InputFrame,
    since: u64,
    ticks: u64,
    /// Where the log ends because no file can hold more.
    full_at: Option<u64>,
}

impl Recorder {
    /// `frame` is held in the next tick.
    pub(crate) fn note(&mut self, frame: &InputFrame) {
        if self.held != *frame {
            self.close();
            self.held = frame.clone();
        }
        self.ticks = self.ticks.saturating_add(1);
    }

    /// Writes the log to `path` and says so in `data`. Returns what the person has to know.
    pub(crate) fn save<G: Game>(
        self,
        path: &Path,
        levels: &LevelFiles,
        data: &mut Value,
    ) -> Result<Option<String>, Envelope> {
        let played = self.ticks;
        // No command would read a longer one.
        let mut log = self.finish(levels.most_ticks());
        // Who plays alone leaves the other places empty.
        log.players = (G::PLAYERS > 1).then_some(1);
        if let Some(found) = log.validate(&controls_of::<G>()).first() {
            return Ok(Some(format!("what was played was not saved: {}", found.message)));
        }
        write_text(path, &json!(log).to_string())?;
        if let Value::Object(fields) = data {
            fields.insert("inputs".to_string(), json!(path.display().to_string()));
            fields.insert("saved_ticks".to_string(), json!(log.ticks));
        }
        Ok((log.ticks < played).then(|| {
            format!(
                "only the first {} of {played} ticks were saved: an input log cannot hold more of \
                 this game",
                log.ticks
            )
        }))
    }

    /// The log of at most the first `most` ticks.
    fn finish(mut self, most: u64) -> InputLog {
        self.close();
        let ticks = self.ticks.min(most).min(self.full_at.unwrap_or(u64::MAX));
        self.spans.retain(|span| span.from < ticks);
        for span in &mut self.spans {
            span.to = span.to.min(ticks);
        }
        InputLog { format: FORMAT_VERSION, ticks, players: None, spans: self.spans }
    }

    fn close(&mut self) {
        let InputFrame { actions, axes } = std::mem::take(&mut self.held);
        let (from, to) = (self.since, self.ticks);
        self.since = to;
        if from == to || self.full_at.is_some() || (actions.is_empty() && axes.is_empty()) {
            return;
        }
        let span = InputSpan { from, to, player: 0, actions, axes };
        // With the comma after it.
        let bytes = (json!(span).to_string().len() as u64).saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
        if self.spans.len() >= MAX_SPANS || self.bytes > MAX_FILE_BYTES.saturating_sub(BYTES_AROUND)
        {
            self.full_at = Some(from);
        } else {
            self.spans.push(span);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(actions: &[&str], x: f32) -> InputFrame {
        InputFrame {
            actions: actions.iter().map(ToString::to_string).collect(),
            axes: (x != 0.0).then(|| ("x".to_string(), x)).into_iter().collect(),
        }
    }

    fn log_of(held: &[InputFrame], most: u64) -> InputLog {
        let mut recorder = Recorder::default();
        held.iter().for_each(|frame| recorder.note(frame));
        recorder.finish(most)
    }

    #[test]
    fn writes_the_same_frames_that_were_held() {
        let held = [
            frame(&[], 0.0),
            frame(&["jump"], 0.0),
            frame(&["jump"], 0.0),
            frame(&["jump"], -1.0),
            frame(&[], 0.0),
            frame(&[], 1.0),
        ];
        let log = log_of(&held, u64::MAX);
        assert_eq!((log.ticks, log.spans.len()), (6, 3));
        for (tick, frame) in held.iter().enumerate() {
            assert_eq!(log.at(tick as u64), *frame, "tick {tick}");
        }
        let short = log_of(&held, 2);
        assert_eq!((short.ticks, short.spans.len(), short.at(1)), (2, 1, held[1].clone()));
    }

    #[test]
    fn a_play_that_no_log_can_hold_keeps_its_first_part() {
        let held: Vec<_> = (0..MAX_SPANS + 50).map(|tick| frame(&[], 1.0 + tick as f32)).collect();
        let log = log_of(&held, u64::MAX);
        assert_eq!((log.ticks, log.spans.len()), (MAX_SPANS as u64, MAX_SPANS));
        assert_eq!(log.at(log.ticks - 1), held[MAX_SPANS - 1]);

        let long = "x".repeat(MAX_FILE_BYTES as usize / 10);
        let held: Vec<_> = (0..20).map(|tick| frame(&[&format!("{long}{tick}")], 0.0)).collect();
        let log = log_of(&held, u64::MAX);
        assert_eq!((log.ticks, log.spans.len()), (9, 9));
        assert!((json!(log).to_string().len() as u64) < MAX_FILE_BYTES);
    }
}
