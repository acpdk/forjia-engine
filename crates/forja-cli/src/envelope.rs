use forja_core::HashError;
use forja_schema::Diagnostic;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    CheckFailed,
    BadInput,
    ToolMissing,
}

/// The game's own state cannot be compared.
impl From<HashError> for Envelope {
    fn from(error: HashError) -> Self {
        crate::report::unwritable_state(&error)
    }
}

/// The answer of a command, in the shape ForjIA's toolkit uses.
#[derive(Serialize)]
pub(crate) struct Envelope {
    ok: bool,
    summary: String,
    data: Value,
    warnings: Vec<String>,
    next: Option<String>,
    #[serde(skip)]
    outcome: Outcome,
}

impl Envelope {
    pub(crate) fn success(summary: impl Into<String>, data: Value) -> Self {
        Self::new(Outcome::Ok, summary, data)
    }

    pub(crate) fn check_failed(summary: impl Into<String>, data: Value) -> Self {
        Self::new(Outcome::CheckFailed, summary, data)
    }

    pub(crate) fn bad_input(summary: impl Into<String>, data: Value) -> Self {
        Self::new(Outcome::BadInput, summary, data)
    }

    pub(crate) fn tool_missing(summary: impl Into<String>, next: &str) -> Self {
        Self::new(Outcome::ToolMissing, summary, Value::Null).with_next(next)
    }

    pub(crate) fn bad_file(path: &str, found: &[Diagnostic]) -> Self {
        let summary = format!("{path} has {} mistake(s)", found.len());
        Self::bad_input(summary, json!({ "file": path, "diagnostics": found }))
            .with_next("Apply the `fix` of each diagnostic and run the command again.")
    }

    pub(crate) fn panicked(panic: &(dyn std::any::Any + Send)) -> Self {
        let text = panic.downcast_ref::<&str>().map(ToString::to_string);
        let reason = text.or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
        Self::check_failed(format!("the game or the engine stopped: {reason}"), Value::Null)
            .with_next("The error output has the file and line; correct the rules there.")
    }

    pub(crate) fn bad_usage(error: &clap::Error) -> Self {
        Self::bad_input(error.to_string().trim(), Value::Null).with_next("Run it with --help.")
    }

    pub(crate) fn with_next(mut self, next: impl Into<String>) -> Self {
        self.next = Some(next.into());
        self
    }

    pub(crate) fn with_data(mut self, data: Value) -> Self {
        self.data = data;
        self
    }

    pub(crate) fn with_warning(mut self, warning: String) -> Self {
        self.warnings.push(warning);
        self
    }

    fn new(outcome: Outcome, summary: impl Into<String>, data: Value) -> Self {
        let ok = outcome == Outcome::Ok;
        Self { ok, summary: summary.into(), data, warnings: Vec::new(), next: None, outcome }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn summary(&self) -> &str {
        &self.summary
    }

    pub(crate) fn data(&self) -> &Value {
        &self.data
    }

    pub(crate) fn to_json(&self) -> String {
        json!(self).to_string()
    }

    pub(crate) fn exit_code(&self) -> u8 {
        match self.outcome {
            Outcome::Ok => 0,
            Outcome::CheckFailed => 1,
            Outcome::BadInput => 2,
            Outcome::ToolMissing => 3,
        }
    }
}
