//! Files that the engine leaves for itself, to not work out the same twice. Any of them may be missing at
//! any time: nothing fails without them, it only takes longer.

use std::ffi::OsString;
use std::fs::{self, File, FileTimes};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[allow(clippy::disallowed_types, reason = "only to know which files nobody used for long")]
use std::time::SystemTime;

/// Most bytes of all of them. Those that were used longest ago go first.
const MOST_BYTES: u64 = 1024 * 1024 * 1024;
const FOLDER: &str = "forja-engine";

/// Where the system wants such files of this user, which it may delete. Nothing if it does not say it.
#[allow(clippy::disallowed_methods, reason = "only how long it takes depends on it")]
pub fn folder() -> Option<PathBuf> {
    folder_in(|name| std::env::var_os(name))
}

fn folder_in(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let path = |name| variable(name).map(PathBuf::from).filter(|it| it.is_absolute());
    let base = if cfg!(windows) {
        path("LOCALAPPDATA")?
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        path("HOME")?.join("Library/Caches")
    } else {
        path("XDG_CACHE_HOME").or_else(|| Some(path("HOME")?.join(".cache")))?
    };
    Some(base.join(FOLDER))
}

/// The bytes that [`keep`] left with this name.
pub fn read_kept(folder: &Path, name: &str, limit: u64) -> Option<Vec<u8>> {
    let path = folder.join(name);
    let bytes = crate::read(&path, limit).ok()?;
    #[allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "as above")]
    let now = FileTimes::new().set_modified(SystemTime::now());
    // Without it, it is only deleted sooner.
    drop(File::options().write(true).open(path).and_then(|file| file.set_times(now)));
    Some(bytes)
}

/// Leaves `bytes` with this name, and deletes the oldest files when all take too much. It does nothing if it
/// cannot, such as in a full disk.
#[allow(
    clippy::disallowed_methods,
    reason = "the number of the process only names an unfinished file"
)]
pub fn keep(folder: &Path, name: &str, bytes: &[u8]) {
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
    // Another game may read it or write it now, so it takes its name once it is whole.
    let unfinished = folder.join(format!("{name}.{}-{number}.part", std::process::id()));
    let write = || {
        fs::create_dir_all(folder)?;
        File::create_new(&unfinished)?.write_all(bytes)?;
        fs::rename(&unfinished, folder.join(name))
    };
    if write().is_err() {
        drop(fs::remove_file(&unfinished));
    }
    delete_oldest(folder, MOST_BYTES);
}

fn delete_oldest(folder: &Path, most: u64) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let files = entries.filter_map(|entry| {
        let entry = entry.ok()?;
        let about = entry.metadata().ok().filter(fs::Metadata::is_file)?;
        Some((about.modified().ok()?, about.len(), entry.path()))
    });
    let mut files: Vec<_> = files.collect();
    files.sort();
    let mut bytes = files.iter().map(|it| it.1).fold(0, u64::saturating_add);
    for (_, size, path) in files {
        if bytes <= most {
            break;
        }
        if fs::remove_file(path).is_ok() {
            bytes = bytes.saturating_sub(size);
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_types)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("forja-{name}-{}", std::process::id()));
        drop(fs::remove_dir_all(&folder));
        folder
    }

    #[test]
    fn what_is_kept_is_read_again_and_replaced() {
        let folder = empty_folder("kept");
        assert_eq!(read_kept(&folder, "a", 9), None);
        keep(&folder, "a", b"one");
        keep(&folder, "a", b"other");
        assert_eq!(read_kept(&folder, "a", 9).unwrap(), b"other");
        assert_eq!(read_kept(&folder, "a", 4), None, "above the limit");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing unfinished stays");
        // A folder that cannot be made stops nobody.
        keep(&folder.join("a/b"), "c", b"lost");
        assert_eq!(read_kept(&folder.join("a/b"), "c", 9), None);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_files_that_nobody_used_for_long_go_first() {
        let folder = empty_folder("oldest");
        for (name, age) in [("old", 300), ("used", 400), ("new", 100)] {
            keep(&folder, name, &[0; 10]);
            let time = SystemTime::now() - Duration::from_secs(age);
            File::options()
                .write(true)
                .open(folder.join(name))
                .unwrap()
                .set_modified(time)
                .unwrap();
        }
        assert!(read_kept(&folder, "used", 10).is_some());
        delete_oldest(&folder, 20);
        let left = ["old", "used", "new"].map(|name| folder.join(name).exists());
        assert_eq!(left, [false, true, true]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_folder_is_the_one_of_the_user_or_none() {
        assert_eq!(folder_in(|_| None), None);
        assert_eq!(folder_in(|_| Some("not/whole".into())), None);
        let root = std::env::temp_dir();
        let found = folder_in(|_| Some(root.clone().into())).unwrap();
        assert!(found.starts_with(&root) && found.ends_with(FOLDER));
    }
}
