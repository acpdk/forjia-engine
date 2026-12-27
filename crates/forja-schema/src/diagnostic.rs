use serde::Serialize;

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
        Self { code, path: path.into(), message: message.into(), fix: fix.into() }
    }
}
