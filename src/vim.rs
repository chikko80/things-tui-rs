//! A small set of vim keys for a line of text being typed.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::Field;

/// Starts out typing, like the field does without this.
#[derive(Default)]
pub struct Vim {
    /// Keys are commands instead of text.
    pub normal: bool,
    /// `d` or `c`, waiting for what to delete, and whether `i` came after it.
    operator: Option<(char, bool)>,
    /// The texts and cursors before each change, the latest last.
    undos: Vec<(String, usize)>,
}

impl Vim {
    pub fn new(field: &Field) -> Self {
        let mut vim = Vim::default();
        vim.save(field);
        vim
    }

    /// Remember the text, before changing it.
    pub fn save(&mut self, field: &Field) {
        self.undos.push((field.text.clone(), field.cursor));
    }

    /// Escape: returns true if there is nothing left to leave but the field.
    pub fn escape(&mut self, field: &mut Field) -> bool {
        if self.normal {
            return self.operator.take().is_none();
        }
        self.normal = true;
        field.cursor = field.cursor.saturating_sub(1);
        false
    }

    /// A key in normal mode.
    pub fn key(&mut self, field: &mut Field, key: KeyEvent) {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return;
        }
        let key = match key.code {
            KeyCode::Char(c) => c,
            KeyCode::Left | KeyCode::Backspace => 'h',
            KeyCode::Right => 'l',
            KeyCode::Home => '0',
            KeyCode::End => '$',
            KeyCode::Delete => 'x',
            _ => return,
        };
        let end = field.text.chars().count();
        match (self.operator.take(), key) {
            (Some((operator, false)), 'i') => self.operator = Some((operator, true)),
            (Some((operator, true)), 'w') => {
                let from = run_start(&field.text, field.cursor);
                self.remove(field, operator, from, run_end(&field.text, field.cursor));
            }
            (Some((_, true)), _) => {}
            (Some((operator, false)), key) => self.operate(field, operator, key),
            (None, 'd' | 'c') => self.operator = Some((key, false)),
            (None, 'x') => self.operate(field, 'd', 'l'),
            (None, 'D') => self.operate(field, 'd', '$'),
            (None, 'C') => self.operate(field, 'c', '$'),
            (None, 'i') => self.insert(field, field.cursor),
            (None, 'a') => self.insert(field, (field.cursor + 1).min(end)),
            (None, 'I') => self.insert(field, 0),
            (None, 'A') => self.insert(field, end),
            (None, 'u') => self.undo(field),
            (None, key) => {
                if let Some(to) = motion(field, key) {
                    field.cursor = to;
                }
            }
        }
        if self.normal {
            self.stay_on_text(field);
        }
    }

    /// In normal mode the cursor is on a character, not behind the last one.
    pub fn stay_on_text(&self, field: &mut Field) {
        let last = field.text.chars().count().saturating_sub(1);
        field.cursor = field.cursor.min(last);
    }

    fn insert(&mut self, field: &mut Field, at: usize) {
        self.save(field);
        field.cursor = at;
        self.normal = false;
    }

    fn operate(&mut self, field: &mut Field, operator: char, key: char) {
        let at = field.cursor;
        let (from, to) = match key {
            _ if key == operator => (0, field.text.chars().count()),
            // Leaves the space after the word, also in vim.
            'w' if operator == 'c' => (at, run_end(&field.text, at)),
            _ => match motion(field, key) {
                Some(to) if to < at => (to, at),
                Some(to) if key == 'e' => (at, to + 1),
                Some(to) => (at, to),
                None => return,
            },
        };
        self.remove(field, operator, from, to);
    }

    fn remove(&mut self, field: &mut Field, operator: char, from: usize, to: usize) {
        self.save(field);
        field.delete(from, to);
        self.normal = operator != 'c';
    }

    fn undo(&mut self, field: &mut Field) {
        while let Some((text, cursor)) = self.undos.pop() {
            if text != field.text {
                (field.text, field.cursor) = (text, cursor);
                return;
            }
        }
    }
}

/// Letters, signs and spaces: words are made of one kind.
fn kind(c: char) -> u8 {
    match c {
        c if c.is_whitespace() => 0,
        c if c.is_alphanumeric() || c == '_' => 1,
        _ => 2,
    }
}

/// The start of the characters of the same kind as the one at `at`.
fn run_start(text: &str, at: usize) -> usize {
    let kinds: Vec<u8> = text.chars().take(at + 1).map(kind).collect();
    let other = kinds.iter().rposition(|k| Some(k) != kinds.last());
    other.map_or(0, |n| n + 1)
}

/// The end of the characters of the same kind as the one at `at`.
fn run_end(text: &str, at: usize) -> usize {
    let mut kinds = text.chars().skip(at).map(kind).peekable();
    let first = kinds.peek().copied();
    at + kinds.take_while(|k| Some(*k) == first).count()
}

/// Where a key moves the cursor to.
fn motion(field: &Field, key: char) -> Option<usize> {
    let kinds: Vec<u8> = field.text.chars().map(kind).collect();
    let (at, end) = (field.cursor, kinds.len());
    let spaces = |from: usize| {
        from + kinds[from.min(end)..]
            .iter()
            .take_while(|k| **k == 0)
            .count()
    };
    Some(match key {
        'h' => at.saturating_sub(1),
        'l' => (at + 1).min(end),
        '0' => 0,
        '^' => spaces(0),
        '$' => end,
        'w' if at < end && kinds[at] == 0 => spaces(at),
        'w' => spaces(run_end(&field.text, at)),
        'e' => run_end(&field.text, spaces((at + 1).min(end))).saturating_sub(1),
        'b' => {
            let word = kinds[..at].iter().rposition(|k| *k != 0).unwrap_or(0);
            let other = kinds[..word].iter().rposition(|k| *k != kinds[word]);
            other.map_or(0, |n| n + 1)
        }
        _ => return None,
    })
}
