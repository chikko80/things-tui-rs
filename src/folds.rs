//! Remembers which areas and headings are folded: one ID per line in a small file.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub fn path() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/Application Support/things-tui-rs/folded-areas"))
}

/// Nothing is folded if there is no such file.
pub fn load(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(Into::into)
        .collect()
}

pub fn save(path: &Path, folded: &BTreeSet<String>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let lines: String = folded.iter().map(|uuid| format!("{uuid}\n")).collect();
    // Swap the file in whole, so a crash can't leave half of it.
    let new = path.with_extension("new");
    fs::write(&new, lines)?;
    fs::rename(new, path)
}
