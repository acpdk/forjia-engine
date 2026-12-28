use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// Every byte of a file.
///
/// # Errors
/// When it cannot be read or is not a regular file, and with [`io::ErrorKind::FileTooLarge`] above
/// `limit` bytes, before it fills the memory.
pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit { Err(crate::too_large(limit)) } else { Ok(bytes) }
}

/// Whether a file is in `folder` once every link is followed.
///
/// # Errors
/// When either does not exist.
pub fn is_inside(folder: &Path, path: &Path) -> io::Result<bool> {
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    Ok(path.canonicalize()?.starts_with(folder.canonicalize()?))
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn a_file_above_the_limit_and_a_folder_are_refused() {
        let folder = std::env::temp_dir().join(format!("forja-files-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a");
        fs::write(&file, [7; 4]).unwrap();
        let answers = [read(&file, 4), read(&file, 3), read(&folder, 4)];
        let inside = [is_inside(&folder, &file), is_inside(&file, &folder)];
        fs::remove_dir_all(&folder).unwrap();
        let [whole, large, not_a_file] = answers;
        assert_eq!(whole.unwrap(), [7; 4]);
        assert_eq!(large.unwrap_err().kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(not_a_file.unwrap_err().to_string(), "not a regular file");
        assert_eq!(inside.map(Result::unwrap), [true, false]);
    }
}
