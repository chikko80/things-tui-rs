//! A small set of vim keys for a line of text being typed.

use std::ops::Range;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::Field;

/// More than fits in a line, and quick to do.
const MOST: usize = 9999;

/// Starts out typing, like the field does without this.
#[derive(Default)]
pub struct Vim {
    /// Keys are commands instead of text.
    pub normal: bool,
    /// The start of a command that needs more keys, like `d`, `ci` or `2`.
    pending: Vec<char>,
    /// The last `f`, `t`, `F` or `T` and its character, for `;` and `,`.
    jump: Option<(char, char)>,
    /// The texts and cursors before each change, the latest last.
    undos: Vec<(String, usize)>,
    /// The same for what was undone.
    redos: Vec<(String, usize)>,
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
        self.redos.clear();
    }

    /// Escape: returns true if there is nothing left to leave but the field.
    pub fn escape(&mut self, field: &mut Field) -> bool {
        if self.normal {
            return std::mem::take(&mut self.pending).is_empty();
        }
        self.normal = true;
        field.cursor = field.cursor.saturating_sub(1);
        false
    }

    /// A key in normal mode.
    pub fn key(&mut self, field: &mut Field, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let started = !self.pending.is_empty();
        let key = match key.code {
            KeyCode::Char('r') if control => return self.redo(field),
            _ if control || key.modifiers.contains(KeyModifiers::ALT) => return,
            KeyCode::Char(c) => c,
            _ if started => return self.pending.clear(),
            KeyCode::Left | KeyCode::Backspace => 'h',
            KeyCode::Right => 'l',
            KeyCode::Home => '0',
            KeyCode::End => '$',
            KeyCode::Delete => 'x',
            _ => return,
        };
        self.pending.push(key);
        let keys = std::mem::take(&mut self.pending);
        if !self.command(field, &keys) {
            self.pending = keys;
        }
        if self.normal {
            self.stay_on_text(field);
        }
    }

    /// Returns false if the command isn't complete yet.
    fn command(&mut self, field: &mut Field, keys: &[char]) -> bool {
        let (at, end) = (field.cursor, field.text.chars().count());
        let (count, keys) = counted(keys);
        match keys[..] {
            []
            | ['d' | 'c' | 'r' | 'f' | 't' | 'F' | 'T']
            | ['d' | 'c', 'i' | 'a' | 'f' | 't' | 'F' | 'T'] => return false,
            ['x'] => self.operate(field, 'd', &['l'], count),
            ['X'] => self.operate(field, 'd', &['h'], count),
            ['s'] => self.operate(field, 'c', &['l'], count),
            ['S'] => self.operate(field, 'c', &['c'], count),
            ['D'] => self.operate(field, 'd', &['$'], count),
            ['C'] => self.operate(field, 'c', &['$'], count),
            ['i'] => self.insert(field, at),
            ['a'] => self.insert(field, (at + 1).min(end)),
            ['I'] => {
                let (start, _) = self.motion(field, &['^']).unwrap_or_default();
                self.insert(field, start);
            }
            ['A'] => self.insert(field, end),
            ['u'] => (0..count).for_each(|_| self.undo(field)),
            // All or nothing, also in vim.
            ['r', new] if at + count <= end => {
                self.replace(field, count, |_| new.into());
                field.cursor = at + count - 1;
            }
            ['~'] if at < end => {
                self.replace(field, count, |c| match c.is_uppercase() {
                    true => c.to_lowercase().collect(),
                    false => c.to_uppercase().collect(),
                });
            }
            [operator @ ('d' | 'c'), ref over @ ..] => self.operate(field, operator, over, count),
            _ => {
                if let Some((to, _)) = self.motions(field, &keys, count) {
                    field.cursor = to;
                }
            }
        }
        true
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

    /// Change the characters from the cursor on, and go behind them.
    fn replace(&mut self, field: &mut Field, count: usize, new: impl Fn(char) -> String) {
        self.save(field);
        for _ in 0..count {
            let Some(old) = field.text.chars().nth(field.cursor) else {
                return;
            };
            field.delete(field.cursor, field.cursor + 1);
            field.insert(&new(old));
        }
    }

    /// Delete (`d`) or change (`c`) what the keys go over.
    fn operate(&mut self, field: &mut Field, operator: char, keys: &[char], count: usize) {
        let at = field.cursor;
        let text: Vec<char> = field.text.chars().collect();
        let range = match *keys {
            [key] if key == operator => Some(0..text.len()),
            // Leaves the space after the word, also in vim.
            ['w'] if operator == 'c' => {
                let last = match count {
                    1 => Some((at, false)),
                    _ => self.motions(field, keys, count - 1),
                };
                last.map(|(last, _)| at..run(&text, last).end.max(last))
            }
            [around @ ('i' | 'a'), object] => objects_at(&text, at, object, around == 'a', count),
            _ => self.motions(field, keys, count).map(|(to, inclusive)| {
                if to < at {
                    to..at
                } else {
                    at..to + usize::from(inclusive)
                }
            }),
        };
        if let Some(range) = range {
            self.save(field);
            field.delete(range.start, range.end);
            self.normal = operator != 'c';
        }
    }

    /// Where `motion` leads when done several times.
    fn motions(&mut self, field: &Field, keys: &[char], count: usize) -> Option<(usize, bool)> {
        let mut there = field.clone();
        let mut found = self.motion(&there, keys)?;
        // `;` doesn't stay in front of the same character, unlike `t`.
        let (jumps, keys) = match keys {
            ['f' | 't' | 'F' | 'T', _] => (true, &[';'][..]),
            _ => (matches!(keys, [';' | ',']), keys),
        };
        for _ in 1..count {
            there.cursor = found.0;
            match self.motion(&there, keys) {
                Some(next) if next != found => found = next,
                // Without enough of the character, it goes nowhere.
                None if jumps => return None,
                _ => break,
            }
        }
        Some(found)
    }

    /// Where keys move the cursor to, and whether `d` takes what is there too.
    fn motion(&mut self, field: &Field, keys: &[char]) -> Option<(usize, bool)> {
        let text: Vec<char> = field.text.chars().collect();
        let (at, end) = (field.cursor, text.len());
        let spaces = |from: usize| match text.get(from) {
            Some(c) if c.is_whitespace() => run(&text, from).end,
            _ => from,
        };
        let to = match *keys {
            ['h'] => at.saturating_sub(1),
            ['l'] => (at + 1).min(end),
            ['0'] => 0,
            ['^'] => spaces(0),
            ['$'] => end,
            ['w'] => spaces(run(&text, at).end),
            ['e'] => {
                let word = run(&text, spaces((at + 1).min(end)));
                return Some((word.end.saturating_sub(1), true));
            }
            ['b'] if at == 0 => return None,
            ['b'] => {
                let word = text[..at].iter().rposition(|c| !c.is_whitespace());
                word.map_or(0, |n| run(&text, n).start)
            }
            [how @ ('f' | 't' | 'F' | 'T'), to] => {
                self.jump = Some((how, to));
                return jump(&text, at, how, to, false);
            }
            [';'] => {
                return self
                    .jump
                    .and_then(|(how, to)| jump(&text, at, how, to, true));
            }
            [','] => {
                let (how, to) = self.jump?;
                let back = match how.is_lowercase() {
                    true => how.to_ascii_uppercase(),
                    false => how.to_ascii_lowercase(),
                };
                return jump(&text, at, back, to, true);
            }
            _ => return None,
        };
        Some((to, false))
    }

    fn undo(&mut self, field: &mut Field) {
        go_back(field, &mut self.undos, &mut self.redos);
    }

    fn redo(&mut self, field: &mut Field) {
        let (count, _) = counted(&std::mem::take(&mut self.pending));
        for _ in 0..count {
            go_back(field, &mut self.redos, &mut self.undos);
        }
    }
}

/// The numbers before a command and its movement, multiplied, and the keys
/// without them: `2d3w` is 6 times `dw`.
fn counted(keys: &[char]) -> (usize, Vec<char>) {
    let (mut count, mut left, mut rest) = (1, Vec::new(), keys);
    loop {
        let digits = match rest {
            ['0', ..] => 0,
            _ => rest.iter().take_while(|c| c.is_ascii_digit()).count(),
        };
        let (number, after) = rest.split_at(digits);
        if digits > 0 {
            let number = number.iter().collect::<String>().parse().unwrap_or(MOST);
            count = (count * number.min(MOST)).min(MOST);
        }
        match after {
            [operator @ ('d' | 'c'), after @ ..] if left.is_empty() => {
                left.push(*operator);
                rest = after;
            }
            _ => {
                left.extend(after);
                return (count, left);
            }
        }
    }
}

/// Take the last text that is different, and keep the current one in `other`.
fn go_back(field: &mut Field, from: &mut Vec<(String, usize)>, other: &mut Vec<(String, usize)>) {
    while let Some((text, cursor)) = from.pop() {
        if text != field.text {
            other.push((std::mem::replace(&mut field.text, text), field.cursor));
            field.cursor = cursor;
            return;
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

/// The characters around `at` of the same kind as the one there.
fn run(text: &[char], at: usize) -> Range<usize> {
    let Some(this) = text.get(at).copied().map(kind) else {
        return at..at;
    };
    let before = text[..at].iter().rposition(|c| kind(*c) != this);
    let after = text[at..].iter().position(|c| kind(*c) != this);
    before.map_or(0, |n| n + 1)..after.map_or(text.len(), |n| at + n)
}

/// `f` and `F` go to the next or previous `c`, `t` and `T` stop right before
/// it. When those are done `again`, they don't stay at the same one.
fn jump(text: &[char], at: usize, how: char, c: char, again: bool) -> Option<(usize, bool)> {
    let skip = usize::from(again && matches!(how, 't' | 'T'));
    let next = || {
        let from = at + 1 + skip;
        let n = text.get(from..)?.iter().position(|t| *t == c)?;
        Some(from + n)
    };
    let previous = || {
        let before = text.get(..at.checked_sub(skip)?)?;
        before.iter().rposition(|t| *t == c)
    };
    Some(match how {
        'f' => (next()?, true),
        't' => (next()? - 1, true),
        'F' => (previous()?, false),
        _ => (previous()? + 1, false),
    })
}

/// The same as `object_at` for several words. Of the others there is only one.
fn objects_at(
    text: &[char],
    at: usize,
    object: char,
    around: bool,
    count: usize,
) -> Option<Range<usize>> {
    if count > 1 && object != 'w' {
        return None;
    }
    let mut range = object_at(text, at, object, around)?;
    for _ in 1..count.min(text.len()) {
        if range.end < text.len() {
            range.end = object_at(text, range.end, object, around)?.end;
        }
    }
    // The space before is only for when there is none behind the last one.
    let space = text[..range.end].last().is_some_and(|c| c.is_whitespace());
    if count > 1 && around && space {
        range.start = run(text, at).start;
    }
    Some(range)
}

/// What `iw`, `a"`, `i(` and so on stand for.
fn object_at(text: &[char], at: usize, object: char, around: bool) -> Option<Range<usize>> {
    let brackets = |open, close| {
        let (from, to) = brackets_at(text, at, open, close)?;
        Some(if around { from..to + 1 } else { from + 1..to })
    };
    match object {
        'w' => {
            let word = run(text, at);
            if !around {
                Some(word)
            } else if text.get(at).is_some_and(|c| c.is_whitespace()) {
                Some(word.start..run(text, word.end).end)
            } else {
                Some(with_space(text, word))
            }
        }
        '"' | '\'' | '`' => {
            let quotes: Vec<usize> = (0..text.len()).filter(|n| text[*n] == object).collect();
            // The ones around the cursor, or else the next ones.
            let pair = quotes.chunks_exact(2).find(|pair| pair[1] >= at)?;
            Some(match around {
                true => with_space(text, pair[0]..pair[1] + 1),
                false => pair[0] + 1..pair[1],
            })
        }
        '(' | ')' | 'b' => brackets('(', ')'),
        '[' | ']' => brackets('[', ']'),
        '{' | '}' | 'B' => brackets('{', '}'),
        '<' | '>' => brackets('<', '>'),
        _ => None,
    }
}

/// With the space after it, or else the one before it.
fn with_space(text: &[char], range: Range<usize>) -> Range<usize> {
    let space = |n: usize| text.get(n).is_some_and(|c| c.is_whitespace());
    if space(range.end) {
        range.start..run(text, range.end).end
    } else if range.start > 0 && space(range.start - 1) {
        run(text, range.start - 1).start..range.end
    } else {
        range
    }
}

/// The innermost brackets around `at`, or at it, or else the next ones.
fn brackets_at(text: &[char], at: usize, open: char, close: char) -> Option<(usize, usize)> {
    let mut inside = 0;
    let from = (0..text.len().min(at + 1)).rev().find(|n| {
        if text[*n] == close && *n != at {
            inside += 1;
        } else if text[*n] == open {
            inside -= 1;
        }
        inside < 0
    });
    let next = || (at..text.len()).find(|n| text[*n] == open);
    let from = from.or_else(next)?;
    let mut inside = 0;
    let to = (from..text.len()).find(|n| {
        if text[*n] == open {
            inside += 1;
        } else if text[*n] == close {
            inside -= 1;
        }
        inside == 0
    })?;
    Some((from, to))
}
