//! Tells the crate which code it was built from, so that what an earlier build left on the disk of
//! the player is never taken for what this one would work out.

#![allow(clippy::disallowed_methods, reason = "a build script, and not the game")]

use std::path::{Path, PathBuf};
use std::{env, fs, io};

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

fn main() -> io::Result<()> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("src"))? {
        files.push(entry?.path());
    }
    files.sort();
    // The versions of the libraries whose sums it uses.
    files.push(root.join("../../Cargo.lock"));
    let mut mark = FNV_START;
    for file in files.iter().filter(|it| it.is_file()) {
        tell(file);
        for byte in fs::read(file)? {
            mark = (mark ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
    }
    tell(&root.join("src"));
    println!("cargo::rustc-env=FORJA_ASSETS_CODE={mark:016x}");
    Ok(())
}

fn tell(path: &Path) {
    println!("cargo::rerun-if-changed={}", path.display());
}
