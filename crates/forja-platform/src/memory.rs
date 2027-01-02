#![allow(unsafe_code)]

/// Gives the system what the program no longer uses, such as after a level is loaded. The usual library of
/// Linux keeps hundreds of MB for later otherwise. Nothing is done in other systems, where it was not measured.
pub fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(left: usize) -> std::ffi::c_int;
        }
        // SAFETY: it is the one of glibc, with its arguments, which any thread may call at any time.
        let _ = unsafe { malloc_trim(0) };
    }
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
#[allow(clippy::disallowed_methods, reason = "only the system says how much the program takes")]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_longer_used_goes_back_to_the_system() {
        let resident_pages = || -> usize {
            let about = std::fs::read_to_string("/proc/self/statm").unwrap();
            about.split(' ').nth(1).unwrap().parse().unwrap()
        };
        // 128 MB in pieces too small to go back by themselves, under one that stays.
        let pieces: Vec<_> = (0..8192).map(|_| vec![1_u8; 16 * 1024]).collect();
        let stays = vec![1_u8; 16 * 1024];
        drop(pieces);
        let before = resident_pages();
        give_back_memory();
        let after = resident_pages();
        assert!(after < before / 2, "{after} pages of {before}");
        drop(stays);
    }
}
