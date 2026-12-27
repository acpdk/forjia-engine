use std::fmt;

/// Why a model cannot be used, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetError {
    /// What is wrong.
    pub message: String,
    /// How to correct it.
    pub fix: &'static str,
}

impl AssetError {
    pub(crate) fn new(message: impl Into<String>, fix: &'static str) -> Self {
        Self { message: message.into(), fix }
    }

    /// The file breaks the rules of glTF.
    pub(crate) fn broken(what: impl fmt::Display) -> Self {
        Self::new(format!("the file is damaged: {what}"), "Export the model again.")
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.message, self.fix)
    }
}

impl std::error::Error for AssetError {}
