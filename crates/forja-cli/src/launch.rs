use std::ffi::OsString;
#[cfg(not(target_arch = "wasm32"))]
use std::{env, fs, path::Path};

#[cfg(target_arch = "wasm32")]
use crate::envelope::Envelope;

/// The command line of a packed game, one argument in each line, beside its program.
const ARGUMENTS: &str = "arguments.txt";

/// The command line. A player opens a game without any, so then it is the one of `arguments.txt`,
/// and its files are those beside the program.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn command_line() -> Vec<OsString> {
    let given: Vec<OsString> = env::args_os().collect();
    if given.len() > 1 {
        return given;
    }
    packed_command_line().map_or(given.clone(), |packed| given.into_iter().chain(packed).collect())
}

/// `None` when the game is not packed, or when its folder cannot be used.
#[cfg(not(target_arch = "wasm32"))]
fn packed_command_line() -> Option<Vec<OsString>> {
    let program = env::current_exe().ok()?;
    let folder = program.parent()?;
    let arguments = read_arguments(&folder.join(ARGUMENTS))?;
    env::set_current_dir(folder).ok()?;
    Some(arguments)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_arguments(path: &Path) -> Option<Vec<OsString>> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.lines().map(OsString::from).collect())
}

/// Brings the files of the package into memory, where the commands read them.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn bring_files() -> Result<(), Envelope> {
    let failed = |error: forja_platform::PlatformError| {
        Envelope::tool_missing(
            format!("the files of the game are missing: {error}"),
            "Open the page from a server that has the whole folder of the package.",
        )
    };
    forja_files::keep(forja_platform::page::files().await.map_err(failed)?);
    Ok(())
}

/// The command line in the address of the page, or else the one of `arguments.txt`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn command_line() -> Vec<OsString> {
    let mut given = forja_platform::page::arguments();
    if given.is_empty() {
        let packed = forja_files::read(ARGUMENTS.as_ref(), forja_schema::MAX_FILE_BYTES);
        let packed = String::from_utf8(packed.unwrap_or_default()).unwrap_or_default();
        given = packed.lines().map(str::to_string).collect();
    }
    [crate::play::program_name()].into_iter().chain(given).map(OsString::from).collect()
}
