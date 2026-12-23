//! What each key does, and the text of the Keys page. Keep the two in line,
//! along with the table in the README.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::Builtin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Cursor(i32),
    HalfPage(i32),
    Top,
    Bottom,
    PaneLeft,
    PaneRight,
    NextPane,
    Go(Builtin),
    Jump,
    Parent,
    Back,
    Enter,
    OpenInThings,
    Search,
    New,
    Rename,
    Complete,
    Cancel,
    Duplicate,
    Delete,
    Move,
    Tags,
    Schedule(&'static str),
    PickDate,
    ShiftStart(i64),
    Deadline,
    ShiftDeadline(i64),
    Details,
    ToggleDetails,
    ToggleSidebar,
    ToggleFold,
    Refresh,
    Help,
    Quit,
    /// Wait for the second key of a sequence.
    Sequence(char),
}

use Action::*;

type Choice = (char, &'static str, Action);

/// The keys that can follow `first`, with the hint shown while waiting.
pub fn sequence(first: char) -> &'static [Choice] {
    match first {
        'g' => &[
            ('g', "top", Top),
            ('i', "inbox", Go(Builtin::Inbox)),
            ('t', "today", Go(Builtin::Today)),
            ('u', "upcoming", Go(Builtin::Upcoming)),
            ('a', "anytime", Go(Builtin::Anytime)),
            ('s', "someday", Go(Builtin::Someday)),
            ('l', "logbook", Go(Builtin::Logbook)),
            ('p', "project/area…", Jump),
            ('x', "open in Things", OpenInThings),
        ],
        's' => &[
            ('t', "today", Schedule("today")),
            ('e', "evening", Schedule("evening")),
            ('a', "anytime", Schedule("anytime")),
            ('s', "someday", Schedule("someday")),
            ('d', "date…", PickDate),
        ],
        'y' => &[('y', "duplicate", Duplicate)],
        'd' => &[('d', "delete (to Trash)", Delete)],
        _ => &[],
    }
}

pub fn sequence_hint(first: char) -> String {
    let choices: Vec<String> = sequence(first)
        .iter()
        .map(|(key, hint, _)| format!("{key} {hint}"))
        .collect();
    format!("{first} …  {}", choices.join("  "))
}

pub fn action(key: KeyEvent) -> Option<Action> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    Some(match key.code {
        KeyCode::Char('d') if ctrl => HalfPage(1),
        KeyCode::Char('u') if ctrl => HalfPage(-1),
        KeyCode::Char('o') if ctrl => Back,
        KeyCode::Char('r') if ctrl => Refresh,
        KeyCode::Char('q') if ctrl => Quit,
        _ if ctrl => return None,
        KeyCode::Up if alt => Top,
        KeyCode::Down if alt => Bottom,
        KeyCode::Char('j') | KeyCode::Down => Cursor(1),
        KeyCode::Char('k') | KeyCode::Up => Cursor(-1),
        KeyCode::PageDown => HalfPage(2),
        KeyCode::PageUp => HalfPage(-2),
        KeyCode::Home => Top,
        KeyCode::End | KeyCode::Char('G') => Bottom,
        KeyCode::Char('h') => PaneLeft,
        KeyCode::Char('l') => PaneRight,
        KeyCode::Tab => NextPane,
        KeyCode::Left => Back,
        KeyCode::Right | KeyCode::Enter => Enter,
        KeyCode::Char('o' | 'n') => New,
        KeyCode::Char('i') => Rename,
        KeyCode::Char(' ') => Complete,
        KeyCode::Char('X') => Cancel,
        KeyCode::Char('m') => Move,
        KeyCode::Char('T') => Tags,
        KeyCode::Char(']') => ShiftStart(1),
        KeyCode::Char('[') => ShiftStart(-1),
        KeyCode::Char('}') => ShiftStart(7),
        KeyCode::Char('{') => ShiftStart(-7),
        KeyCode::Char('D') => Deadline,
        KeyCode::Char('.') => ShiftDeadline(1),
        KeyCode::Char(',') => ShiftDeadline(-1),
        KeyCode::Char('>') => ShiftDeadline(7),
        KeyCode::Char('<') => ShiftDeadline(-7),
        KeyCode::Char('1') => Go(Builtin::Inbox),
        KeyCode::Char('2') => Go(Builtin::Today),
        KeyCode::Char('3') => Go(Builtin::Upcoming),
        KeyCode::Char('4') => Go(Builtin::Anytime),
        KeyCode::Char('5') => Go(Builtin::Someday),
        KeyCode::Char('6') => Go(Builtin::Logbook),
        KeyCode::Char('L') => Parent,
        KeyCode::Char('/') => Search,
        KeyCode::Char('K') => Details,
        KeyCode::Char('I') => ToggleDetails,
        KeyCode::Char('b') => ToggleSidebar,
        KeyCode::Char('f') => ToggleFold,
        KeyCode::Char('?') => Help,
        KeyCode::Char('q') => Quit,
        KeyCode::Char(first @ ('g' | 's' | 'y' | 'd')) => Sequence(first),
        _ => return None,
    })
}

/// Shown at the bottom while the lists have the keyboard.
pub const FOOTER: &[(&str, &str)] = &[
    ("o", "New"),
    ("space", "Done"),
    ("i", "Rename"),
    ("m", "Move"),
    ("T", "Tags"),
    ("s", "Schedule…"),
    ("g", "Go to…"),
    ("/", "Search"),
    ("?", "Keys"),
    ("q", "Quit"),
];

pub struct Section {
    pub title: &'static str,
    /// Keys, what they do, and the Things shortcut.
    pub rows: &'static [(&'static str, &'static str, &'static str)],
}

/// The Keys page: two columns of at most 22 rows, so it fits a 24-row terminal.
pub const HELP: [&[Section]; 2] = [
    &[
        Section {
            title: "MOVE",
            rows: &[
                ("j k", "Down / up", "↓ ↑"),
                ("h l", "Sidebar / list", ""),
                ("gg G", "Top / bottom", "⌥↑ ⌥↓"),
                ("^d ^u", "Half page down / up", ""),
                ("/", "Search", "⌘F"),
            ],
        },
        Section {
            title: "GO TO",
            rows: &[
                ("gi gt gu", "Inbox, Today, Upcoming", "⌘1–⌘3"),
                ("ga gs gl", "Anytime, Someday, Logbook", "⌘4–⌘6"),
                ("1–6", "Same lists by number", ""),
                ("gp", "Project or area…", "⇧⌘O"),
                ("L", "Parent list", "⌘L"),
                ("ctrl+o", "Back", "⌘←"),
                ("gx", "Show in Things", ""),
            ],
        },
        Section {
            title: "VIEW",
            rows: &[
                ("K I", "Details pop-up / pane", ""),
                ("f", "Fold / unfold area", ""),
                ("b", "Sidebar on/off", "⌘/"),
                ("ctrl+r", "Refresh", ""),
                ("? q", "Keys / quit", ""),
            ],
        },
    ],
    &[
        Section {
            title: "EDIT",
            rows: &[
                ("o n", "New to-do", "⌘N"),
                ("i", "Rename", "Return"),
                ("enter", "Open project / rename", "Return"),
                ("space", "Done, again to reopen", "⌘K"),
                ("X", "Cancel", "⌥⌘K"),
                ("yy", "Duplicate", "⌘D"),
                ("dd", "Delete (to Trash)", "⌫"),
                ("m", "Move to…", "⇧⌘M"),
                ("T", "Edit tags", "⇧⌘T"),
            ],
        },
        Section {
            title: "SCHEDULE",
            rows: &[
                ("st se", "Today / This Evening", "⌘T ⌘E"),
                ("sa ss", "Anytime / Someday", "⌘R ⌘O"),
                ("sd", "Pick a date…", "⌘S"),
                ("] [", "Start date ±1 day", "⌃] ⌃["),
                ("} {", "Start date ±1 week", "⌃⇧] ⌃⇧["),
                ("D", "Deadline…", "⇧⌘D"),
                (". ,", "Deadline ±1 day", "⌃. ⌃,"),
                ("> <", "Deadline ±1 week", "⌃⇧. ⌃⇧,"),
            ],
        },
    ],
];
