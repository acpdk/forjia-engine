use serde::Serialize;

/// Most mistakes reported at once; one more says how many are left out.
pub const MAX_DIAGNOSTICS: usize = 50;
/// Longest text of a field, because a message may quote the file.
const MAX_TEXT_CHARS: usize = 300;

/// One mistake in a file: where it is, what is wrong and what to write instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Stable identifier of the kind of mistake, such as `duplicate_id`.
    pub code: &'static str,
    /// Place in the file, such as `entities[3].size`; `.` is the whole file.
    pub path: String,
    /// What is wrong.
    pub message: String,
    /// The change that solves it.
    pub fix: String,
}

impl Diagnostic {
    /// Builds a diagnostic.
    pub fn new(
        code: &'static str,
        path: impl Into<String>,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            path: shorten(path.into()),
            message: shorten(message.into()),
            fix: shorten(fix.into()),
        }
    }
}

fn shorten(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MAX_TEXT_CHARS) {
        text.truncate(end);
        text.push_str("...");
    }
    text
}

/// Keeps the first [`MAX_DIAGNOSTICS`] and says how many are left out.
pub(crate) fn limit(found: &mut Vec<Diagnostic>) {
    let hidden = found.len().saturating_sub(MAX_DIAGNOSTICS);
    if hidden > 0 {
        found.truncate(MAX_DIAGNOSTICS);
        found.push(Diagnostic::new(
            "more_mistakes",
            ".",
            format!("{hidden} more mistake(s) are not shown"),
            "Fix the ones above and check again.",
        ));
    }
}
