use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

/// The command line of a packed game, one argument in each line, beside its program.
const ARGUMENTS: &str = "arguments.txt";

/// The command line. A player opens a game without any, so then it is the one of `arguments.txt`,
/// and its files are those beside the program.
pub(crate) fn command_line() -> Vec<OsString> {
    let given: Vec<OsString> = env::args_os().collect();
    if given.len() > 1 {
        return given;
    }
    packed_command_line().map_or(given.clone(), |packed| given.into_iter().chain(packed).collect())
}

/// `None` when the game is not packed, or when its folder cannot be used.
fn packed_command_line() -> Option<Vec<OsString>> {
    let program = env::current_exe().ok()?;
    let folder = program.parent()?;
    let arguments = read_arguments(&folder.join(ARGUMENTS))?;
    env::set_current_dir(folder).ok()?;
    Some(arguments)
}

fn read_arguments(path: &Path) -> Option<Vec<OsString>> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.lines().map(OsString::from).collect())
}
