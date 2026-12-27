//! What is remembered after a restart, each in a small file.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::app::Key;

pub fn path(name: &str) -> Option<PathBuf> {
    let folder = std::env::home_dir()?.join("Library/Application Support/things-tui-rs");
    Some(folder.join(name))
}

/// The folded areas and headings, one ID per line. None if there is no such file.
pub fn load_folds(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(Into::into)
        .collect()
}

pub fn save_folds(path: &Path, folded: &BTreeSet<String>) -> io::Result<()> {
    let lines: String = folded.iter().map(|uuid| format!("{uuid}\n")).collect();
    save(path, &lines)
}

/// The list that was open last.
pub fn load_page(path: &Path) -> Option<Key> {
    Key::from_line(fs::read_to_string(path).ok()?.trim())
}

/// Does nothing for a search or the button, which aren't lists to come back to.
pub fn save_page(path: &Path, page: &Key) -> io::Result<()> {
    match page.line() {
        Some(line) => save(path, &format!("{line}\n")),
        None => Ok(()),
    }
}

fn save(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Swap the file in whole, so a crash can't leave half of it.
    let new = path.with_extension("new");
    fs::write(&new, text)?;
    fs::rename(new, path)
}
