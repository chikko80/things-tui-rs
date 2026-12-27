//! Which keys do what, the text of the Keys page, and the user's own keys.
//! Keep the names and the default keys in line with the README.

use std::path::PathBuf;
use std::{env, fs, io};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::Builtin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Cursor(i32),
    HalfPage(i32),
    Top,
    Bottom,
    /// To the previous (-1) or next (1) heading.
    Heading(i32),
    PaneLeft,
    PaneRight,
    FocusList,
    NextPane,
    Go(Builtin),
    Jump,
    Parent,
    Back,
    Enter,
    OpenInThings,
    Search,
    New,
    NewHeading,
    Rename,
    EditNotes,
    EditChecklist,
    Complete,
    Cancel,
    Copy,
    Delete,
    /// Put the deleted to-do above (-1) or below (1) the cursor.
    Paste(i32),
    Undo,
    Redo,
    /// Do the last change again, to what is selected now.
    Repeat,
    LogCompleted,
    Move,
    /// Start or stop selecting several items.
    Select,
    /// Up (-1) or down (1) in its list.
    Shift(i32),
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
}

impl Action {
    /// Changes the item under the cursor, but not a whole selection.
    pub fn changes_one(self) -> bool {
        matches!(
            self,
            Enter
                | Rename
                | EditNotes
                | EditChecklist
                | Schedule(_)
                | PickDate
                | ShiftStart(_)
                | Deadline
                | ShiftDeadline(_)
        )
    }
}

use Action::*;

/// Name in the settings file, default keys, hint while waiting for the rest of
/// a sequence, and what it does.
type Command = (&'static str, &'static str, &'static str, Action);

pub const COMMANDS: &[Command] = &[
    ("down", "j down", "down", Cursor(1)),
    ("up", "k up", "up", Cursor(-1)),
    ("half-page-down", "ctrl+d", "half a page down", HalfPage(1)),
    ("half-page-up", "ctrl+u", "half a page up", HalfPage(-1)),
    ("page-down", "pagedown", "page down", HalfPage(2)),
    ("page-up", "pageup", "page up", HalfPage(-2)),
    ("top", "gg home alt+up", "top", Top),
    ("bottom", "G end alt+down", "bottom", Bottom),
    ("next-heading", "}", "next heading", Heading(1)),
    ("previous-heading", "{", "previous heading", Heading(-1)),
    ("sidebar", "h ctrl+h", "sidebar", PaneLeft),
    ("list", "l", "list", PaneRight),
    ("focus-list", "ctrl+l", "list", FocusList),
    ("next-pane", "tab", "next pane", NextPane),
    ("go-inbox", "gi 1", "inbox", Go(Builtin::Inbox)),
    ("go-today", "gt 2", "today", Go(Builtin::Today)),
    ("go-upcoming", "gu 3", "upcoming", Go(Builtin::Upcoming)),
    ("go-anytime", "ga 4", "anytime", Go(Builtin::Anytime)),
    ("go-someday", "gs 5", "someday", Go(Builtin::Someday)),
    ("go-logbook", "gl 6", "logbook", Go(Builtin::Logbook)),
    ("go-to", "gp", "project/area…", Jump),
    ("show-in-things", "gx", "open in Things", OpenInThings),
    ("parent", "L", "parent list", Parent),
    ("back", "ctrl+o left", "back", Back),
    ("open", "enter right", "open", Enter),
    ("search", "/", "quick find", Search),
    ("new", "o n", "new", New),
    ("new-heading", "O", "new heading", NewHeading),
    ("rename", "i", "rename", Rename),
    ("notes", "e", "edit notes", EditNotes),
    ("checklist", "c", "edit checklist", EditChecklist),
    ("done", "space x", "done", Complete),
    ("cancel", "X", "cancel", Cancel),
    ("copy", "yy", "copy", Copy),
    ("delete", "dd", "delete (to Trash)", Delete),
    ("paste-below", "p", "paste below", Paste(1)),
    ("paste-above", "P", "paste above", Paste(-1)),
    ("undo", "u", "undo", Undo),
    ("redo", "ctrl+r", "redo", Redo),
    ("repeat", ".", "repeat", Repeat),
    ("log-completed", "", "log completed", LogCompleted),
    ("move", "m", "move", Move),
    ("select", "V", "select several", Select),
    ("move-down", "shift+down alt+j", "move down", Shift(1)),
    ("move-up", "shift+up alt+k", "move up", Shift(-1)),
    ("tags", "t", "tags", Tags),
    ("schedule-today", "st", "today", Schedule("today")),
    ("schedule-evening", "se", "evening", Schedule("evening")),
    ("schedule-anytime", "sa", "anytime", Schedule("anytime")),
    ("schedule-someday", "ss", "someday", Schedule("someday")),
    ("schedule-date", "sd", "date…", PickDate),
    ("start-next-day", "]", "start +1 day", ShiftStart(1)),
    ("start-previous-day", "[", "start -1 day", ShiftStart(-1)),
    ("start-next-week", "", "start +1 week", ShiftStart(7)),
    ("start-previous-week", "", "start -1 week", ShiftStart(-7)),
    ("deadline", "D", "deadline", Deadline),
    (
        "deadline-next-day",
        ">",
        "deadline +1 day",
        ShiftDeadline(1),
    ),
    (
        "deadline-previous-day",
        "<",
        "deadline -1 day",
        ShiftDeadline(-1),
    ),
    ("details", "K", "details", Details),
    ("toggle-details", "I", "details pane", ToggleDetails),
    ("toggle-sidebar", "b", "sidebar", ToggleSidebar),
    ("fold", "f", "fold/unfold", ToggleFold),
    ("refresh", "R", "refresh", Refresh),
    ("help", "?", "keys", Help),
    ("quit", "q ctrl+q", "quit", Quit),
];

/// The setting for vim keys while typing, next to the commands.
const VIM: &str = "vim-typing";
/// The one for the program to write notes and checklists in.
const EDITOR: &str = "editor";
const THEME: &str = "theme";
const ICONS: &str = "icons";

/// One key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    code: KeyCode,
    ctrl: bool,
    alt: bool,
    /// Only for keys that don't type a character: `J` already is shift+j.
    shift: bool,
}

impl From<KeyEvent> for Press {
    fn from(key: KeyEvent) -> Self {
        Press {
            code: key.code,
            ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
            alt: key.modifiers.contains(KeyModifiers::ALT),
            shift: key.modifiers.contains(KeyModifiers::SHIFT)
                && !matches!(key.code, KeyCode::Char(_)),
        }
    }
}

/// Keys with a name: how the settings file spells them, and the Keys page.
const NAMED: &[(&str, &str, KeyCode)] = &[
    ("space", "space", KeyCode::Char(' ')),
    ("enter", "enter", KeyCode::Enter),
    ("tab", "tab", KeyCode::Tab),
    ("backspace", "⌫", KeyCode::Backspace),
    ("delete", "del", KeyCode::Delete),
    ("up", "↑", KeyCode::Up),
    ("down", "↓", KeyCode::Down),
    ("left", "←", KeyCode::Left),
    ("right", "→", KeyCode::Right),
    ("home", "home", KeyCode::Home),
    ("end", "end", KeyCode::End),
    ("pageup", "pgup", KeyCode::PageUp),
    ("pagedown", "pgdn", KeyCode::PageDown),
];

/// `x`, `space`, `ctrl+x`, `alt+x`, `shift+up`, or two characters to press in turn.
fn parse_keys(text: &str) -> Result<Vec<Press>, String> {
    let (mut rest, mut ctrl, mut alt, mut shift) = (text, false, false, false);
    loop {
        if let Some(after) = rest.strip_prefix("ctrl+") {
            (rest, ctrl) = (after, true);
        } else if let Some(after) = rest.strip_prefix("alt+") {
            (rest, alt) = (after, true);
        } else if let Some(after) = rest.strip_prefix("shift+") {
            (rest, shift) = (after, true);
        } else {
            break;
        }
    }
    let press = |code| Press {
        code,
        ctrl,
        alt,
        shift,
    };
    if let Some((_, _, code)) = NAMED.iter().find(|(name, _, _)| *name == rest)
        && !(shift && *code == KeyCode::Char(' '))
    {
        return Ok(vec![press(*code)]);
    }
    let chars: Vec<char> = rest.chars().collect();
    match chars[..] {
        _ if shift => {
            Err("shift+ only works with keys like up or enter; for letters, write J".into())
        }
        ['c'] if ctrl => Err("ctrl+c always quits".into()),
        // Terminals don't tell ctrl+D from ctrl+d.
        [c] if ctrl => Ok(vec![press(KeyCode::Char(c.to_ascii_lowercase()))]),
        [c] => Ok(vec![press(KeyCode::Char(c))]),
        [_, _] if !ctrl && !alt => Ok(chars.iter().map(|c| press(KeyCode::Char(*c))).collect()),
        _ => Err(format!("there is no key '{text}'")),
    }
}

fn show(keys: &[Press]) -> String {
    let one = |press: &Press| {
        let name = match press.code {
            KeyCode::Char(c) if c != ' ' => c.to_string(),
            code => NAMED
                .iter()
                .find(|(_, _, named)| *named == code)
                .map_or_else(String::new, |(_, short, _)| short.to_string()),
        };
        let ctrl = if press.ctrl { "^" } else { "" };
        let alt = if press.alt { "⌥" } else { "" };
        let shift = if press.shift { "⇧" } else { "" };
        format!("{ctrl}{alt}{shift}{name}")
    };
    keys.iter().map(one).collect()
}

/// One can't be typed without the other getting in the way.
fn clash(a: &[Press], b: &[Press]) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

pub enum Match {
    Action(Action),
    /// The start of a sequence.
    Partial,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    /// Dark like Things.
    #[default]
    Things,
    /// The terminal's own background.
    Terminal,
}

pub struct Keymap {
    bindings: Vec<(Vec<Press>, &'static Command)>,
    /// Vim keys while typing text.
    pub vim: bool,
    pub editor: Option<String>,
    pub theme: Theme,
    /// Nerd Font icons, if the settings say anything about it.
    pub nerd_icons: Option<bool>,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap::parse("").expect("the default keys are valid")
    }
}

impl Keymap {
    /// The defaults with the user's lines (`command = key key`) on top. A line
    /// replaces all keys of its command, and takes its keys from the defaults
    /// of others.
    pub fn parse(settings: &str) -> Result<Keymap, String> {
        let mut own: Vec<(&str, Vec<Vec<Press>>)> = Vec::new();
        let (mut vim, mut editor) = (false, None);
        let (mut theme, mut nerd_icons) = (Theme::default(), None);
        for (n, line) in settings.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let wrong = |what: String| format!("line {}: {what}", n + 1);
            let (name, keys) = line
                .split_once('=')
                .ok_or_else(|| wrong("write it like 'new = o n'".into()))?;
            let name = name.trim();
            if name == VIM {
                vim = match keys.trim() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(wrong(format!("'{VIM}' is on or off"))),
                };
                continue;
            }
            if name == EDITOR {
                editor = Some(keys.trim().to_string()).filter(|e| !e.is_empty());
                continue;
            }
            if name == THEME {
                theme = match keys.trim() {
                    "things" => Theme::Things,
                    "terminal" => Theme::Terminal,
                    _ => return Err(wrong(format!("'{THEME}' is things or terminal"))),
                };
                continue;
            }
            if name == ICONS {
                nerd_icons = match keys.trim() {
                    "nerd" => Some(true),
                    "plain" => Some(false),
                    _ => return Err(wrong(format!("'{ICONS}' is plain or nerd"))),
                };
                continue;
            }
            if !COMMANDS.iter().any(|c| c.0 == name) {
                return Err(wrong(format!("there is no command '{name}'")));
            }
            if own.iter().any(|(other, _)| *other == name) {
                return Err(wrong(format!("'{name}' is already set above")));
            }
            let mut parsed: Vec<Vec<Press>> = Vec::new();
            for text in keys.split_whitespace() {
                let keys = parse_keys(text).map_err(wrong)?;
                let taken = own
                    .iter()
                    .flat_map(|(other, keys)| keys.iter().map(move |k| (*other, k)))
                    .chain(parsed.iter().map(|k| (name, k)))
                    .find(|(_, k)| clash(k, &keys));
                if let Some((other, theirs)) = taken {
                    let theirs = show(theirs);
                    return Err(wrong(format!(
                        "'{text}' gets in the way of '{theirs}' for '{other}'"
                    )));
                }
                parsed.push(keys);
            }
            own.push((name, parsed));
        }

        let mut bindings = Vec::new();
        for command in COMMANDS {
            let keys = match own.iter().find(|(name, _)| *name == command.0) {
                Some((_, keys)) => keys.clone(),
                None => {
                    let defaults: Result<Vec<_>, _> =
                        command.1.split_whitespace().map(parse_keys).collect();
                    let mut defaults = defaults?;
                    let taken = |d: &[Press]| own.iter().any(|o| o.1.iter().any(|k| clash(k, d)));
                    defaults.retain(|d| !taken(d));
                    defaults
                }
            };
            bindings.extend(keys.into_iter().map(|k| (k, command)));
        }
        Ok(Keymap {
            bindings,
            vim,
            editor,
            theme,
            nerd_icons,
        })
    }

    pub fn find(&self, pressed: &[Press]) -> Match {
        match self
            .bindings
            .iter()
            .find(|(keys, _)| keys.starts_with(pressed))
        {
            Some((keys, command)) if keys.len() == pressed.len() => Match::Action(command.3),
            Some(_) => Match::Partial,
            None => Match::Nothing,
        }
    }

    /// What can follow the keys pressed so far.
    pub fn hint(&self, pressed: &[Press]) -> String {
        let choices: Vec<String> = self
            .bindings
            .iter()
            .filter(|(keys, _)| keys.starts_with(pressed))
            .map(|(keys, command)| format!("{} {}", show(&keys[pressed.len()..]), command.2))
            .collect();
        format!("{} …  {}", show(pressed), choices.join("  "))
    }

    fn keys_of(&self, name: &str) -> impl Iterator<Item = &[Press]> {
        self.bindings
            .iter()
            .filter(move |(_, command)| command.0 == name)
            .map(|(keys, _)| &keys[..])
    }

    /// The keys for a row of the Keys page: up to two for a single command,
    /// otherwise the first of each.
    pub fn row_keys(&self, names: &[&str]) -> String {
        let each = if names.len() == 1 { 2 } else { 1 };
        let keys: Vec<String> = names
            .iter()
            .flat_map(|name| self.keys_of(name).take(each))
            .map(show)
            .collect();
        if keys.is_empty() {
            "–".into()
        } else {
            keys.join(" ")
        }
    }

    /// The keys at the bottom of the screen, with their labels.
    pub fn footer(&self, selecting: bool) -> Vec<(String, &'static str)> {
        let key = |name: &str| match name.strip_suffix('*') {
            // The key that starts the sequences of a group of commands.
            Some(group) => self
                .bindings
                .iter()
                .find(|(keys, command)| command.0.starts_with(group) && keys.len() > 1)
                .map(|(keys, _)| show(&keys[..1])),
            None => self.keys_of(name).next().map(show),
        };
        let entries = if selecting { SELECTING } else { FOOTER };
        entries
            .iter()
            .filter_map(|(name, label)| Some((key(name)?, *label)))
            .collect()
    }
}

/// The user's own keys, if they made a settings file.
pub fn path() -> Option<PathBuf> {
    Some(env::home_dir()?.join(".config/things-tui-rs/keys.conf"))
}

pub fn load() -> Result<Keymap, String> {
    let Some(path) = path() else {
        return Ok(Keymap::default());
    };
    let settings = match fs::read_to_string(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        other => other.map_err(|e| format!("{}: {e}", path.display()))?,
    };
    Keymap::parse(&settings).map_err(|e| format!("{}, {e}", path.display()))
}

/// Every command with its default keys, in the form of the settings file.
pub fn defaults() -> String {
    COMMANDS
        .iter()
        .map(|(name, keys, _, _)| format!("{name} = {keys}\n"))
        .chain([format!(
            "{VIM} = off\n{EDITOR} =\n{THEME} = things\n{ICONS} = plain\n"
        )])
        .collect()
}

/// The same while several items are selected.
const SELECTING: &[(&str, &str)] = &[
    ("move-down", "Down"),
    ("move-up", "Up"),
    ("move", "Move to…"),
    ("done", "Done"),
    ("tags", "Tags"),
    ("delete*", "Cut"),
    ("copy*", "Copy"),
    ("select", "Stop"),
];

/// Shown at the bottom while the lists have the keyboard.
const FOOTER: &[(&str, &str)] = &[
    ("new", "New"),
    ("done", "Done"),
    ("rename", "Rename"),
    ("move", "Move"),
    ("tags", "Tags"),
    ("schedule-*", "Schedule…"),
    ("go-*", "Go to…"),
    ("search", "Find"),
    ("help", "Keys"),
    ("quit", "Quit"),
];

pub struct Section {
    pub title: &'static str,
    /// Commands, what they do, and the Things shortcut.
    pub rows: &'static [(&'static [&'static str], &'static str, &'static str)],
}

/// The Keys page: two columns of at most 22 rows, so it fits a 24-row terminal.
pub const HELP: [&[Section]; 2] = [
    &[
        Section {
            title: "MOVE",
            rows: &[
                (&["down", "up"], "Down / up", "↓ ↑"),
                (&["sidebar", "list"], "Sidebar / list", ""),
                (&["top", "bottom"], "Top / bottom", "⌥↑ ⌥↓"),
                (
                    &["next-heading", "previous-heading"],
                    "Next / previous heading",
                    "",
                ),
                (
                    &["half-page-down", "half-page-up"],
                    "Half page down / up",
                    "",
                ),
                (&["search"], "Quick Find", "⌘F"),
            ],
        },
        Section {
            title: "GO TO",
            rows: &[
                (
                    &["go-inbox", "go-today", "go-upcoming"],
                    "Inbox, Today, Upcoming",
                    "⌘1–⌘3",
                ),
                (
                    &["go-anytime", "go-someday", "go-logbook"],
                    "Anytime, Someday, Logbook",
                    "⌘4–⌘6",
                ),
                (&["go-to"], "Project or area…", "⇧⌘O"),
                (&["parent"], "Parent list", "⌘L"),
                (&["back"], "Back", "⌘←"),
                (&["show-in-things"], "Show in Things", ""),
            ],
        },
        Section {
            title: "VIEW",
            rows: &[
                (&["details", "toggle-details"], "Details pop-up / pane", ""),
                (&["fold"], "Fold heading / area", ""),
                (&["toggle-sidebar"], "Sidebar on/off", "⌘/"),
                (&["refresh"], "Refresh", ""),
                (&["help", "quit"], "Keys / quit", ""),
            ],
        },
    ],
    &[
        Section {
            title: "EDIT",
            rows: &[
                (&["new", "new-heading"], "New to-do / heading", "⌘N ⇧⌘N"),
                (&["rename"], "Rename", "Return"),
                (&["open"], "Open project / rename", "Return"),
                (&["notes", "checklist"], "Edit notes / checklist", ""),
                (&["done"], "Done, again to reopen", "⌘K"),
                (&["cancel"], "Cancel", "⌥⌘K"),
                (&["copy", "delete"], "Copy / delete", "⌘C ⌫"),
                (&["paste-below", "paste-above"], "Paste below / above", "⌘V"),
                (
                    &["undo", "redo", "repeat"],
                    "Undo / redo / repeat",
                    "⌘Z ⇧⌘Z",
                ),
                (&["move"], "Move to…", "⇧⌘M"),
                (&["select"], "Select several", ""),
                (&["move-down", "move-up"], "Move down / up", "⌘↓ ⌘↑"),
                (&["tags"], "Edit tags", "⇧⌘T"),
            ],
        },
        Section {
            title: "SCHEDULE",
            rows: &[
                (
                    &["schedule-today", "schedule-evening"],
                    "Today / This Evening",
                    "⌘T ⌘E",
                ),
                (
                    &["schedule-anytime", "schedule-someday"],
                    "Anytime / Someday",
                    "⌘R ⌘O",
                ),
                (&["schedule-date"], "Pick a date…", "⌘S"),
                (
                    &["start-next-day", "start-previous-day"],
                    "Start date ±1 day",
                    "⌃] ⌃[",
                ),
                (&["deadline"], "Deadline…", "⇧⌘D"),
                (
                    &["deadline-next-day", "deadline-previous-day"],
                    "Deadline ±1 day",
                    "⌃. ⌃,",
                ),
            ],
        },
    ],
];
