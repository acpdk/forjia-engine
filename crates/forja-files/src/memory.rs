use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{PoisonError, RwLock};

static FILES: RwLock<BTreeMap<PathBuf, Vec<u8>>> = RwLock::new(BTreeMap::new());

/// Gives the game its files, instead of those it had. Their paths start at the folder of the game.
pub fn keep(files: impl IntoIterator<Item = (PathBuf, Vec<u8>)>) {
    let files = files.into_iter().map(|(path, bytes)| (plain(&path), bytes)).collect();
    *FILES.write().unwrap_or_else(PoisonError::into_inner) = files;
}

/// Every byte of a file.
///
/// # Errors
/// When the page did not bring it, and with [`io::ErrorKind::FileTooLarge`] above `limit` bytes.
pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let files = FILES.read().unwrap_or_else(PoisonError::into_inner);
    let bytes = files.get(&plain(path)).ok_or_else(missing)?;
    if bytes.len() as u64 > limit { Err(crate::too_large(limit)) } else { Ok(bytes.clone()) }
}

/// Whether a file is in `folder`. There are no links here.
///
/// # Errors
/// When the page did not bring it.
pub fn is_inside(folder: &Path, path: &Path) -> io::Result<bool> {
    let path = plain(path);
    let files = FILES.read().unwrap_or_else(PoisonError::into_inner);
    if files.contains_key(&path) { Ok(path.starts_with(plain(folder))) } else { Err(missing()) }
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "the package of the game does not have this file")
}

/// The same path without `.` and `..`, which name nothing in a list of files.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => _ = plain.pop(),
            Component::Normal(name) => plain.push(name),
            _ => {}
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_kept_in_memory_are_read_like_those_of_a_disk() {
        keep([(PathBuf::from("scenes/a.json"), vec![1, 2, 3])]);
        let at = |path: &str| read(Path::new(path), 3);
        assert_eq!(at("scenes/a.json").unwrap(), [1, 2, 3]);
        assert_eq!(at("./sounds/../scenes/a.json").unwrap(), [1, 2, 3]);
        assert_eq!(at("a.json").unwrap_err().kind(), io::ErrorKind::NotFound);
        let small = read(Path::new("scenes/a.json"), 2);
        assert_eq!(small.unwrap_err().kind(), io::ErrorKind::FileTooLarge);
        let inside = |folder: &str| is_inside(Path::new(folder), Path::new("scenes/a.json"));
        assert_eq!(["", "scenes", "sounds"].map(|it| inside(it).unwrap()), [true, true, false]);
    }
}
