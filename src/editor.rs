//! Notes and checklists are written in the user's own editor, as a text file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, process};

use crate::model::{Check, Status};

/// Where the text is until Things has it.
pub fn path() -> PathBuf {
    env::temp_dir().join(format!("things-rs-{}.md", process::id()))
}

/// The one from the settings, or what other programs use too.
pub fn command(own: Option<&str>) -> String {
    let set = |name| env::var(name).ok().filter(|v: &String| !v.is_empty());
    own.map(String::from)
        .or_else(|| set("VISUAL"))
        .or_else(|| set("EDITOR"))
        .unwrap_or_else(|| "nano".into())
}

/// Wait until the user is done with `text`. Returns what it is then.
pub fn edit(command: &str, path: &Path, text: &str) -> Result<String, String> {
    write(path, text).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    // The command can have arguments, like `code --wait`.
    let status = Command::new("/bin/sh")
        .args(["-c", &format!("{command} \"$1\""), "sh"])
        .arg(path)
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(_) => return Err(format!("'{command}' ended with an error: nothing changed")),
        Err(e) => return Err(format!("Couldn't start '{command}': {e}")),
    }
    let mut text =
        fs::read_to_string(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    // Editors want one at the end of a file.
    if text.ends_with('\n') {
        text.pop();
    }
    Ok(text)
}

/// Only the user may read it, and it is never written through a link.
fn write(path: &Path, text: &str) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    let mut file = options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    if !text.is_empty() {
        file.write_all(b"\n")?;
    }
    Ok(())
}

const BOXES: [(&str, Status); 3] = [
    ("[ ]", Status::Open),
    ("[x]", Status::Completed),
    ("[-]", Status::Canceled),
];

/// One line for each, like `- [ ] Milk`.
pub fn checklist(checks: &[Check]) -> String {
    let line = |check: &Check| {
        let mut boxes = BOXES.iter();
        let mark = boxes.find(|b| b.1 == check.status).map_or("", |b| b.0);
        format!("- {mark} {}", check.title)
    };
    match checks {
        // Shows how to write one.
        [] => "- [ ] ".into(),
        _ => checks.iter().map(line).collect::<Vec<_>>().join("\n"),
    }
}

/// The other way around. A line without a box is something to do too.
pub fn parse_checklist(text: &str) -> Vec<Check> {
    let one = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("- ").unwrap_or(line).trim_start();
        let lower = line.to_ascii_lowercase();
        let found = BOXES.iter().find(|(mark, _)| lower.starts_with(mark));
        let (title, status) = match found {
            Some((mark, status)) => (line[mark.len()..].trim(), *status),
            None => (line, Status::Open),
        };
        Check {
            title: title.into(),
            status,
        }
    };
    let checks = text.lines().map(one);
    checks
        .filter(|c| !c.title.is_empty() && c.title != "-")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checklist_survives_being_text() {
        let text = "- [ ] Milk\n- [x] Bread [x]\n- [-] Übertopf";
        assert_eq!(checklist(&parse_checklist(text)), text);
        let typed = "Milk\n\n  - [X]  Bread\n- eggs\n- [ ] \n-\n[ ] tea";
        let tidy = "- [ ] Milk\n- [x] Bread\n- [ ] eggs\n- [ ] tea";
        assert_eq!(checklist(&parse_checklist(typed)), tidy);
        assert!(parse_checklist(&checklist(&[])).is_empty());
    }

    #[test]
    fn the_editor_gets_the_text_and_can_change_it() {
        let path = env::temp_dir().join(format!("things-rs-test-{}.md", process::id()));
        for text in ["", "a", "a\n", "\n a\n\n"] {
            assert_eq!(edit("true", &path, text).as_deref(), Ok(text), "{text:?}");
        }
        let add = "printf 'b\\n' >>";
        assert_eq!(edit(add, &path, "a").as_deref(), Ok("a\nb"));
        assert!(edit("false", &path, "a").is_err());
        assert!(edit("no-such-editor 2>/dev/null", &path, "a").is_err());
        fs::remove_file(&path).unwrap();
    }
}
