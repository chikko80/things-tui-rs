//! What the app shows and how keys change it. Nothing here blocks: lists come
//! from the in-memory snapshot, and changes are left in `outbox`.

use std::collections::{BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Days, NaiveDate};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use crate::dates;
use crate::editor;
use crate::edits::{self, Edits};
use crate::finder::{self, Finder, Found};
use crate::groups::{self, Group};
use crate::keys::{Action, Keymap, Match, Press};
use crate::model::{Item, Kind, Link, Snapshot, Start, Status, today};
use crate::style;
use crate::undo::{self, Order, Step, Undo};
use crate::vim::Vim;
use crate::writes::{self, Change, ListName, Target, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    Inbox,
    Today,
    Upcoming,
    Anytime,
    Someday,
    Logbook,
    Trash,
}

impl Builtin {
    const ALL: [Self; 7] = [
        Self::Inbox,
        Self::Today,
        Self::Upcoming,
        Self::Anytime,
        Self::Someday,
        Self::Logbook,
        Self::Trash,
    ];
}

/// Something the main pane can show.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Builtin(Builtin),
    Project(String),
    Area(String),
    Search(String),
    /// The button at the bottom of the sidebar.
    LogCompleted,
}

impl Key {
    /// How a list is saved, to open it again after a restart.
    pub fn line(&self) -> Option<String> {
        Some(match self {
            Key::Builtin(list) => format!("{list:?}"),
            Key::Project(uuid) => format!("project {uuid}"),
            Key::Area(uuid) => format!("area {uuid}"),
            Key::Search(_) | Key::LogCompleted => return None,
        })
    }

    pub fn from_line(line: &str) -> Option<Self> {
        match line.split_once(' ') {
            Some(("project", uuid)) => Some(Key::Project(uuid.into())),
            Some(("area", uuid)) => Some(Key::Area(uuid.into())),
            _ => {
                let mut all = Builtin::ALL.into_iter();
                all.find(|list| format!("{list:?}") == line)
                    .map(Key::Builtin)
            }
        }
    }

    /// Its name for the server, or `None` if you can't choose its order.
    fn sortable(&self) -> Option<ListName> {
        Some(match self {
            Key::Builtin(Builtin::Inbox) => ListName::Builtin("inbox"),
            Key::Builtin(Builtin::Today) => ListName::Builtin("today"),
            Key::Builtin(Builtin::Anytime) => ListName::Builtin("anytime"),
            Key::Builtin(Builtin::Someday) => ListName::Builtin("someday"),
            Key::Project(uuid) => ListName::Project(uuid.clone()),
            Key::Area(uuid) => ListName::Area(uuid.clone()),
            _ => return None,
        })
    }

    /// Where `o` puts a new to-do, or `None` if this list takes none.
    fn target(&self) -> Option<Target> {
        Some(match self {
            Key::Builtin(Builtin::Today) => Target::When("today"),
            Key::Builtin(Builtin::Anytime) => Target::When("anytime"),
            Key::Builtin(Builtin::Someday) => Target::When("someday"),
            Key::Builtin(Builtin::Inbox | Builtin::Upcoming) => Target::Inbox,
            Key::Project(uuid) | Key::Area(uuid) => Target::List(uuid.clone()),
            Key::Builtin(Builtin::Logbook | Builtin::Trash)
            | Key::Search(_)
            | Key::LogCompleted => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub key: Key,
    pub label: String,
    pub count: usize,
    /// A blank line goes above it in the sidebar.
    pub gap: bool,
    /// The area a project is in.
    pub area: Option<String>,
    /// How many of a project's to-dos are done, and how many there are.
    pub progress: (usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    List,
    Detail,
}

/// One line of the main list. `Item` holds a position in `App::items()` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRow {
    Gap,
    Heading(usize),
    Item(usize),
}

#[derive(Clone, Debug)]
enum Ask {
    New,
    Rename(Item),
    When(Item),
    Deadline(Item),
    /// Sets the tags of one, or adds some to several.
    Tags(Vec<Item>),
    Jump,
    NewHeading {
        project: String,
    },
    NewProject {
        area: String,
    },
}

/// A line of text being typed.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub text: String,
    /// In characters, not bytes.
    pub cursor: usize,
}

impl Field {
    fn new(text: String) -> Self {
        let cursor = text.chars().count();
        Self { text, cursor }
    }

    fn byte(&self, position: usize) -> usize {
        self.text
            .char_indices()
            .nth(position)
            .map_or(self.text.len(), |(n, _)| n)
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte(self.cursor)]
    }

    pub fn insert(&mut self, text: &str) {
        let clean: String = text
            .chars()
            .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        self.text.insert_str(self.byte(self.cursor), &clean);
        self.cursor += clean.chars().count();
    }

    pub fn delete(&mut self, from: usize, to: usize) {
        self.text.replace_range(self.byte(from)..self.byte(to), "");
        self.cursor = from;
    }

    fn word_start(&self) -> usize {
        let before: Vec<char> = self.before_cursor().chars().collect();
        let end = before
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |n| n + 1);
        before[..end]
            .iter()
            .rposition(|c| c.is_whitespace())
            .map_or(0, |n| n + 1)
    }

    /// True if the key was used.
    fn key(&mut self, key: KeyEvent) -> bool {
        let end = self.text.chars().count();
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('a') => self.cursor = 0,
                KeyCode::Char('e') => self.cursor = end,
                KeyCode::Char('u') => self.delete(0, self.cursor),
                KeyCode::Char('k') => self.delete(self.cursor, end),
                KeyCode::Char('w') => self.delete(self.word_start(), self.cursor),
                _ => return false,
            }
            return true;
        }
        match key.code {
            KeyCode::Char(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace if key.modifiers.contains(KeyModifiers::ALT) => {
                self.delete(self.word_start(), self.cursor)
            }
            KeyCode::Backspace if self.cursor > 0 => self.delete(self.cursor - 1, self.cursor),
            KeyCode::Delete if self.cursor < end => self.delete(self.cursor, self.cursor + 1),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(end),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = end,
            _ => return false,
        }
        true
    }
}

pub struct Prompt {
    pub question: String,
    pub placeholder: &'static str,
    pub field: Field,
    /// If the user wants vim keys.
    pub vim: Option<Vim>,
    ask: Ask,
}

pub struct Destination {
    pub key: Key,
    pub name: String,
    pub area: String,
    pub progress: (usize, usize),
}

/// A text of an item to change in the user's editor.
pub struct Edit {
    uuid: String,
    checklist: bool,
    pub text: String,
}

pub struct MovePicker {
    pub items: Vec<Item>,
    pub filter: Field,
    pub selected: usize,
    destinations: Vec<Destination>,
}

impl MovePicker {
    pub fn matches(&self) -> Vec<&Destination> {
        let needle = self.filter.text.to_lowercase();
        self.destinations
            .iter()
            .filter(|d| {
                format!("{} {}", d.name, d.area)
                    .to_lowercase()
                    .contains(&needle)
            })
            .collect()
    }
}

/// What a yes/no question is about.
pub enum Confirm {
    /// Moving everything done to the Logbook.
    LogCompleted,
    DeleteHeading {
        heading: Box<Item>,
        todos: usize,
    },
}

/// What was deleted or copied last.
#[derive(Clone)]
enum Clip {
    /// It comes back out of the Trash, once.
    Cut(Vec<Item>),
    Copy(Vec<Item>),
}

/// The last change, for doing it again.
#[derive(Clone)]
enum Repeat {
    Do(Action),
    /// An action that asks something, and what was answered.
    Answer(Action, String),
    MoveTo {
        uuid: String,
        name: String,
    },
}

/// Move through the rows of a picker. True if the key was used.
fn pick(selected: &mut usize, count: usize, key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Down => *selected += 1,
        KeyCode::Char('n') if ctrl => *selected += 1,
        KeyCode::Up => *selected = selected.saturating_sub(1),
        KeyCode::Char('p') if ctrl => *selected = selected.saturating_sub(1),
        _ => return false,
    }
    *selected = (*selected).min(count.saturating_sub(1));
    true
}

pub enum Popup {
    Help,
    Confirm(Confirm),
    Find(Finder),
    Details { item: Box<Item>, scroll: u16 },
    Move(MovePicker),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

pub struct Toast {
    pub text: String,
    pub level: Level,
    pub until: Instant,
}

/// Where things were last drawn, for scrolling and the mouse.
#[derive(Default)]
pub struct Areas {
    pub sidebar: Rect,
    /// Log Completed, below the sidebar's list.
    pub button: Rect,
    pub list: Rect,
    pub detail: Rect,
}

pub struct App {
    /// What is shown: `base` with `edits` on top.
    pub snapshot: Arc<Snapshot>,
    /// The database as last read.
    base: Arc<Snapshot>,
    edits: Edits,
    pub sources: Vec<Source>,
    pub current: Key,
    pub label: String,
    pub groups: Vec<Group>,
    /// How many open to-dos folded headings hide.
    hidden: usize,
    pub rows: Vec<ListRow>,
    /// The selected item, counting items only.
    pub cursor: usize,
    pub focus: Focus,
    pub show_sidebar: bool,
    pub show_detail: bool,
    pub pending: Vec<Press>,
    /// Where selecting several items started; it goes from there to the cursor.
    anchor: Option<String>,
    pub keys: Keymap,
    pub prompt: Option<Prompt>,
    pub popup: Option<Popup>,
    pub toast: Option<Toast>,
    pub list_scroll: usize,
    pub sidebar_scroll: usize,
    pub detail_scroll: u16,
    pub areas: Areas,
    pub outbox: Vec<Write>,
    pub wants_reload: bool,
    pub wants_edit: Option<Edit>,
    /// Areas whose projects are hidden in the sidebar, and headings whose
    /// to-dos are hidden in their project.
    pub folded: BTreeSet<String>,
    /// `folded` has changed and should be saved.
    pub folds_changed: bool,
    pub quit: bool,
    /// Esc quits when there is nothing left to cancel.
    pub esc_quits: bool,
    /// Nothing has been read yet.
    pub loading: bool,
    history: Vec<Key>,
    /// What `u` takes back, the latest last.
    undos: Vec<Undo>,
    /// What `ctrl+r` does again, the latest last.
    redos: Vec<Undo>,
    /// What `.` does again.
    last: Option<Repeat>,
    /// What `p` pastes.
    clip: Option<Clip>,
    /// Items completed or canceled here stay in place until you leave the list.
    lingering: HashMap<String, Item>,
    /// A snapshot that arrived while a prompt or pop-up was open.
    waiting: Option<Arc<Snapshot>>,
}

impl App {
    pub fn new(snapshot: Arc<Snapshot>) -> Self {
        let mut app = Self {
            base: Arc::clone(&snapshot),
            edits: Edits::default(),
            snapshot,
            sources: Vec::new(),
            current: Key::Builtin(Builtin::Today),
            label: "Today".into(),
            groups: Vec::new(),
            hidden: 0,
            rows: Vec::new(),
            cursor: 0,
            focus: Focus::List,
            show_sidebar: true,
            show_detail: true,
            pending: Vec::new(),
            anchor: None,
            keys: Keymap::default(),
            prompt: None,
            popup: None,
            toast: None,
            list_scroll: 0,
            sidebar_scroll: 0,
            detail_scroll: 0,
            areas: Areas::default(),
            outbox: Vec::new(),
            wants_reload: false,
            wants_edit: None,
            folded: BTreeSet::new(),
            folds_changed: false,
            quit: false,
            esc_quits: false,
            loading: false,
            history: Vec::new(),
            undos: Vec::new(),
            redos: Vec::new(),
            last: None,
            clip: None,
            lingering: HashMap::new(),
            waiting: None,
        };
        app.load_sources();
        app.load_items(false);
        app
    }

    // -- data -------------------------------------------------------------------

    /// Show new data, once no prompt or pop-up is in the way.
    pub fn set_snapshot(&mut self, snapshot: Arc<Snapshot>) {
        if self.prompt.is_some() || self.popup.is_some() {
            self.waiting = Some(snapshot);
            return;
        }
        self.waiting = None;
        let first = std::mem::take(&mut self.loading);
        self.base = snapshot;
        self.rebuild();
        // The list that was open last time may be gone.
        if first && !self.has_source(&self.current) {
            self.start_at(Key::Builtin(Builtin::Today));
        }
    }

    /// Lay the recent changes over the database and show the result.
    fn rebuild(&mut self) {
        let (snapshot, arrived) = self.edits.overlay(&self.base, Instant::now());
        self.snapshot = snapshot;
        // A new to-do now has its real ID: keep it selected.
        for item in self.groups.iter_mut().flat_map(|g| &mut g.items) {
            if let Some(real) = arrived.get(&item.uuid) {
                item.uuid = real.clone();
            }
        }
        self.load_sources();
        self.load_items(true);
    }

    /// A change didn't reach Things: go back to what the database says.
    pub fn write_failed(&mut self, error: String) {
        self.edits.clear();
        // It isn't clear any more what there is to undo.
        self.undos.clear();
        self.redos.clear();
        self.lingering.clear();
        self.rebuild();
        self.notify(Level::Error, error);
    }

    fn apply_waiting(&mut self) {
        if let Some(snapshot) = self.waiting.take() {
            self.set_snapshot(snapshot);
        }
    }

    /// Built-in lists, then projects without an area, then each area with its projects.
    fn load_sources(&mut self) {
        use Builtin::*;
        let snapshot = Arc::clone(&self.snapshot);
        let open = |items: Vec<Item>| items.iter().filter(|i| i.status == Status::Open).count();
        let inbox = open(snapshot.inbox());
        let today = open(snapshot.today());
        let builtins = [
            (Inbox, "Inbox", inbox, false),
            (Today, "Today", today, true),
            (Upcoming, "Upcoming", 0, false),
            (Anytime, "Anytime", 0, false),
            (Someday, "Someday", 0, false),
            (Logbook, "Logbook", 0, true),
            (Trash, "Trash", 0, false),
        ];
        self.sources = builtins
            .map(|(list, label, count, gap)| Source {
                key: Key::Builtin(list),
                label: label.into(),
                count,
                gap,
                area: None,
                progress: (0, 0),
            })
            .into();
        let progress = snapshot.progress();
        let project = |p: &Item, gap| Source {
            key: Key::Project(p.uuid.clone()),
            label: p.title.clone(),
            count: 0,
            gap,
            area: p.area.as_ref().map(|a| a.uuid.clone()),
            progress: progress.get(&p.uuid[..]).copied().unwrap_or_default(),
        };
        for (n, p) in snapshot.projects().filter(|p| p.area.is_none()).enumerate() {
            self.sources.push(project(p, n == 0));
        }
        for area in &snapshot.areas {
            self.sources.push(Source {
                key: Key::Area(area.uuid.clone()),
                label: area.title.clone(),
                count: 0,
                gap: true,
                area: None,
                progress: (0, 0),
            });
            let inside = |p: &&Item| p.area.as_ref().is_some_and(|a| a.uuid == area.uuid);
            for p in snapshot.projects().filter(inside) {
                self.sources.push(project(p, false));
            }
        }
        self.sources.push(Source {
            key: Key::LogCompleted,
            label: "Log Completed".into(),
            count: 0,
            gap: false,
            area: None,
            progress: (0, 0),
        });
        if let Some(source) = self.sources.iter().find(|s| s.key == self.current) {
            self.label = source.label.clone();
        }
    }

    fn fetch(&self) -> Vec<Group> {
        let s = &self.snapshot;
        match &self.current {
            Key::Builtin(Builtin::Inbox) => groups::single(s.inbox()),
            Key::Builtin(Builtin::Today) => groups::today_and_evening(s.today()),
            Key::Builtin(Builtin::Upcoming) => groups::by_start_date(s.upcoming()),
            Key::Builtin(Builtin::Anytime) => groups::by_location(s.anytime()),
            Key::Builtin(Builtin::Someday) => groups::by_location(s.someday()),
            Key::Builtin(Builtin::Logbook) => groups::by_stop_date(s.logbook()),
            Key::Builtin(Builtin::Trash) => groups::single(s.trash()),
            Key::Project(uuid) => groups::by_heading(s.project_todos(uuid), s.headings(uuid)),
            Key::Area(uuid) => groups::single(s.area_items(uuid)),
            Key::Search(query) => groups::by_location(s.search(query)),
            Key::LogCompleted => Vec::new(),
        }
    }

    fn load_items(&mut self, keep_cursor: bool) {
        let selected = self.selected().map(|i| i.uuid.clone());
        let previous = std::mem::take(&mut self.groups);
        self.groups = self.fetch();
        self.merge_lingering(&previous);
        self.hide_folded();
        self.layout_rows();
        let last = self.items().count().saturating_sub(1);
        self.cursor = if keep_cursor {
            self.items()
                .position(|i| Some(&i.uuid) == selected.as_ref())
                .unwrap_or(self.cursor.min(last))
        } else {
            self.list_scroll = 0;
            self.detail_scroll = 0;
            0
        };
    }

    /// Put items completed or canceled here back where they were, if they left
    /// the list: after their nearest earlier neighbour that is still in it.
    fn merge_lingering(&mut self, previous: &[Group]) {
        for old in previous {
            for (n, item) in old.items.iter().enumerate() {
                let Some(kept) = self.lingering.get(&item.uuid) else {
                    continue;
                };
                if self.items().any(|i| i.uuid == item.uuid) {
                    continue;
                }
                let kept = kept.clone();
                let at = match self.groups.iter().position(|g| g.label == old.label) {
                    Some(at) => at,
                    None => {
                        self.groups.push(Group {
                            label: old.label.clone(),
                            items: Vec::new(),
                        });
                        self.groups.len() - 1
                    }
                };
                let items = &mut self.groups[at].items;
                let position = old.items[..n]
                    .iter()
                    .rev()
                    .find_map(|before| items.iter().position(|i| i.uuid == before.uuid))
                    .map_or(0, |p| p + 1);
                items.insert(position, kept);
            }
        }
    }

    /// Leave only the heading of folded groups.
    fn hide_folded(&mut self) {
        self.hidden = 0;
        for group in &mut self.groups {
            let folded = group
                .items
                .first()
                .is_some_and(|i| i.kind == Kind::Heading && self.folded.contains(&i.uuid));
            if folded {
                let hidden = group.items.drain(1..);
                self.hidden += hidden.filter(|i| i.status == Status::Open).count();
            }
        }
    }

    /// How many open to-dos are under a heading, folded or not.
    pub fn heading_count(&self, uuid: &str) -> usize {
        self.snapshot
            .heading_todos(uuid)
            .filter(|i| i.status == Status::Open)
            .count()
    }

    fn layout_rows(&mut self) {
        self.rows.clear();
        let mut item = 0;
        for (n, group) in self.groups.iter().enumerate() {
            if group.items.is_empty() {
                continue;
            }
            if group.label.is_some() {
                if !self.rows.is_empty() {
                    self.rows.push(ListRow::Gap);
                }
                // In a project the heading is an item itself.
                if group.items[0].kind != Kind::Heading {
                    self.rows.push(ListRow::Heading(n));
                }
            }
            for _ in &group.items {
                self.rows.push(ListRow::Item(item));
                item += 1;
            }
        }
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.groups.iter().flat_map(|g| &g.items)
    }

    pub fn selected(&self) -> Option<&Item> {
        self.items().nth(self.cursor)
    }

    /// The positions that are selected, if you are selecting several.
    pub fn selection(&self) -> Option<RangeInclusive<usize>> {
        let anchor = self.anchor.as_ref()?;
        let from = self.items().position(|i| i.uuid == *anchor)?;
        Some(from.min(self.cursor)..=from.max(self.cursor))
    }

    /// What a change to several items is about: the selection, or else the
    /// item under the cursor.
    fn chosen(&self) -> Vec<Item> {
        let range = self.selection().unwrap_or(self.cursor..=self.cursor);
        self.items()
            .skip(*range.start())
            .take(range.count())
            .cloned()
            .collect()
    }

    fn toggle_selection(&mut self) {
        if self.focus == Focus::Sidebar {
            return self.notify(Level::Warning, "Go to the list first to select to-dos");
        }
        self.anchor = match self.selection() {
            Some(_) => None,
            None => self.selected().map(|i| i.uuid.clone()),
        };
    }

    pub fn open_count(&self) -> usize {
        self.items()
            .filter(|i| i.status == Status::Open && i.kind != Kind::Heading)
            .count()
            + self.hidden
    }

    pub fn cursor_row(&self) -> usize {
        self.rows
            .iter()
            .position(|r| *r == ListRow::Item(self.cursor))
            .unwrap_or(0)
    }

    pub fn source_index(&self) -> Option<usize> {
        self.sources.iter().position(|s| s.key == self.current)
    }

    fn select_source(&mut self, key: Key, remember: bool) {
        if key != self.current {
            if remember {
                self.history.push(self.current.clone());
            }
            self.lingering.clear();
            self.anchor = None;
        }
        self.label = match &key {
            Key::Search(query) => format!("Search: {query}"),
            _ => self
                .sources
                .iter()
                .find(|s| s.key == key)
                .map(|s| s.label.clone())
                .unwrap_or_default(),
        };
        self.current = key;
        self.load_items(false);
    }

    /// Show a list when the app starts.
    pub fn start_at(&mut self, page: Key) {
        self.select_source(page, false);
    }

    fn has_source(&self, key: &Key) -> bool {
        matches!(key, Key::Search(_)) || self.sources.iter().any(|s| s.key == *key)
    }

    // -- notifications ------------------------------------------------------------

    pub fn notify(&mut self, level: Level, text: impl Into<String>) {
        let seconds = if level == Level::Info { 2 } else { 6 };
        self.toast = Some(Toast {
            text: text.into(),
            level,
            until: Instant::now() + Duration::from_secs(seconds),
        });
    }

    /// Drop an expired notification. True if there was one.
    pub fn expire_toast(&mut self) -> bool {
        let expired = self
            .toast
            .as_ref()
            .is_some_and(|t| t.until <= Instant::now());
        if expired {
            self.toast = None;
        }
        expired
    }

    // -- events -------------------------------------------------------------------

    /// True if the screen may have changed.
    pub fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.key(key),
            Event::Paste(text) => self.paste(&text),
            Event::Mouse(mouse) => return self.mouse(mouse),
            Event::Resize(..) => {}
            _ => return false,
        }
        true
    }

    fn key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
        } else if self.prompt.is_some() {
            self.prompt_key(key);
        } else if self.popup.is_some() {
            self.popup_key(key);
        } else if key.code == KeyCode::Esc && self.pending.is_empty() {
            let selecting = self.anchor.take().is_some();
            self.quit = self.esc_quits && !selecting;
        } else {
            self.pending.push(key.into());
            // With several selected, the first d of dd is enough, as in vim.
            if let [press] = self.pending[..]
                && self.selection().is_some()
                && let Match::Action(action @ (Action::Delete | Action::Copy)) =
                    self.keys.find(&[press, press])
            {
                self.pending.clear();
                return self.act(action);
            }
            match self.keys.find(&self.pending) {
                Match::Partial => {}
                Match::Action(action) => {
                    self.pending.clear();
                    self.act(action);
                }
                // An unknown second key cancels the sequence and does nothing else.
                Match::Nothing => self.pending.clear(),
            }
        }
    }

    fn paste(&mut self, text: &str) {
        if let Some(prompt) = &mut self.prompt {
            if let Some(vim) = &mut prompt.vim {
                vim.save(&prompt.field);
            }
            prompt.field.insert(text);
            if let Some(vim) = prompt.vim.as_ref().filter(|v| v.normal) {
                vim.stay_on_text(&mut prompt.field);
            }
        } else if let Some(Popup::Move(picker)) = &mut self.popup {
            picker.filter.insert(text);
            picker.selected = 0;
        } else if let Some(Popup::Find(finder)) = &mut self.popup {
            finder.query.insert(text);
            finder.update(&self.sources, &self.snapshot);
        }
    }

    fn mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.prompt.is_some() || self.popup.is_some() {
            return false;
        }
        let at = Position::new(mouse.column, mouse.row);
        let step = match mouse.kind {
            MouseEventKind::ScrollDown => 1,
            MouseEventKind::ScrollUp => -1,
            MouseEventKind::Down(MouseButton::Left) => 0,
            _ => return false,
        };
        self.pending.clear();
        if self.areas.list.contains(at) {
            self.focus = Focus::List;
            let row = self.list_scroll + (at.y - self.areas.list.y) as usize;
            if step != 0 {
                self.move_cursor(step);
            } else if let Some(ListRow::Item(n)) = self.rows.get(row) {
                self.set_cursor(*n);
            }
        } else if self.areas.detail.contains(at) {
            self.focus = Focus::Detail;
            self.move_cursor(step);
        } else if self.areas.button.contains(at) {
            self.focus = Focus::Sidebar;
            if step == 0 {
                self.select_source(Key::LogCompleted, true);
            }
        } else if self.areas.sidebar.contains(at) {
            self.focus = Focus::Sidebar;
            let row = self.sidebar_scroll + (at.y - self.areas.sidebar.y) as usize;
            if step != 0 {
                self.move_cursor(step);
            } else if let Some(Some(n)) = self.sidebar_rows().get(row) {
                self.select_source(self.sources[*n].key.clone(), true);
            }
        } else {
            return false;
        }
        true
    }

    fn popup_key(&mut self, key: KeyEvent) {
        let close = match (&mut self.popup, key.code) {
            (Some(Popup::Help), KeyCode::Char('?' | 'q') | KeyCode::Esc) => true,
            (Some(Popup::Confirm(_)), code) => match code {
                KeyCode::Char('y' | 'Y') => {
                    if let Some(Popup::Confirm(confirm)) = self.popup.take() {
                        self.confirmed(confirm);
                    }
                    true
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => true,
                _ => false,
            },
            (Some(Popup::Details { scroll, .. }), code) => match code {
                KeyCode::Char('j') | KeyCode::Down => {
                    *scroll = scroll.saturating_add(1);
                    false
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    *scroll = scroll.saturating_sub(1);
                    false
                }
                KeyCode::Char('K' | 'q') | KeyCode::Enter | KeyCode::Esc => true,
                _ => false,
            },
            (Some(Popup::Move(picker)), code) => match code {
                KeyCode::Esc => true,
                KeyCode::Enter => return self.finish_move(),
                _ => {
                    let count = picker.matches().len();
                    if !pick(&mut picker.selected, count, key) && picker.filter.key(key) {
                        picker.selected = 0;
                    }
                    false
                }
            },
            (Some(Popup::Find(finder)), code) => match code {
                KeyCode::Esc => true,
                KeyCode::Enter => return self.finish_find(),
                _ => {
                    let count = finder.found.len();
                    if !pick(&mut finder.selected, count, key) && finder.query.key(key) {
                        finder.update(&self.sources, &self.snapshot);
                    }
                    false
                }
            },
            _ => false,
        };
        if close {
            self.popup = None;
            self.apply_waiting();
        }
    }

    fn prompt_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                if let Some(prompt) = &mut self.prompt
                    && let Some(vim) = &mut prompt.vim
                    && !vim.escape(&mut prompt.field)
                {
                    return;
                }
                self.prompt = None;
                self.apply_waiting();
            }
            KeyCode::Enter => {
                if let Some(prompt) = self.prompt.take() {
                    self.answer(prompt.ask, prompt.field.text.trim().to_string());
                    self.apply_waiting();
                }
            }
            _ => {
                if let Some(prompt) = &mut self.prompt {
                    match &mut prompt.vim {
                        Some(vim) if vim.normal => vim.key(&mut prompt.field, key),
                        _ => {
                            prompt.field.key(key);
                        }
                    }
                }
            }
        }
    }

    fn act(&mut self, action: Action) {
        let changes = self.undos.len();
        self.perform(action);
        if self.undos.len() > changes && !matches!(action, Action::Repeat | Action::Redo) {
            self.last = Some(Repeat::Do(action));
        }
    }

    fn perform(&mut self, action: Action) {
        if self.selection().is_some() && action.changes_one() {
            let text = "This is only for one at a time (esc ends the selection)";
            return self.notify(Level::Warning, text);
        }
        match action {
            Action::Select => self.toggle_selection(),
            Action::Cursor(step) => self.move_cursor(step),
            Action::HalfPage(direction) => self.half_page(direction),
            Action::Top => self.edge(true),
            Action::Bottom => self.edge(false),
            Action::Heading(step) => self.jump_heading(step),
            Action::PaneLeft => {
                self.show_sidebar = true;
                self.focus = Focus::Sidebar;
            }
            Action::PaneRight => self.pane_right(),
            Action::FocusList => self.focus = Focus::List,
            Action::NextPane => self.next_pane(),
            Action::Go(list) => self.select_source(Key::Builtin(list), true),
            Action::Jump => self.ask(Ask::Jump, "Go to list, project or area", ""),
            Action::Parent => self.show_parent(),
            Action::Back => self.go_back(),
            Action::Enter if self.current == Key::LogCompleted => self.act(Action::LogCompleted),
            Action::Enter if self.focus == Focus::List => self.enter(),
            Action::Enter => {}
            Action::OpenInThings => self.open_in_things(),
            Action::Search => {
                let mut finder = Finder::default();
                finder.update(&self.sources, &self.snapshot);
                self.popup = Some(Popup::Find(finder));
            }
            Action::New => self.new_todo(),
            Action::NewHeading => self.new_heading(),
            Action::Rename => self.rename(),
            Action::EditNotes => self.edit_text(false),
            Action::EditChecklist => self.edit_text(true),
            Action::Complete => self.complete(),
            Action::Cancel => self.cancel(),
            Action::Delete | Action::Copy if self.selection().is_some() => {
                self.take_selection(action == Action::Copy)
            }
            Action::Delete if self.selected().is_some_and(|i| i.kind == Kind::Heading) => {
                self.ask_delete_heading()
            }
            Action::Delete => {
                if let Some(item) = self.editable() {
                    if item.trashed {
                        return self.notify(Level::Warning, "It's already in the Trash");
                    }
                    let message = format!("Moved '{}' to the Trash", item.title);
                    self.change(&item, Change::Trash, message);
                }
            }
            Action::Paste(side) => self.paste_clip(side),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Repeat => self.repeat(),
            Action::LogCompleted => self.popup = Some(Popup::Confirm(Confirm::LogCompleted)),
            Action::Copy => {
                if let Some(item) = self.editable() {
                    self.notify(Level::Info, format!("Copied '{}'", item.title));
                    self.clip = Some(Clip::Copy(vec![item]));
                }
            }
            Action::Move => self.open_move(),
            Action::Shift(step) => self.shift(step),
            Action::Tags => self.edit_tags(),
            Action::Schedule(when) => self.schedule(when),
            Action::PickDate => self.pick_date(),
            Action::ShiftStart(days) => self.shift_start(days),
            Action::Deadline => self.edit_deadline(),
            Action::ShiftDeadline(days) => {
                if let Some(item) = self.editable() {
                    let day = shifted(item.deadline, days);
                    self.set_deadline(&item, day);
                }
            }
            Action::Details => {
                if let Some(item) = self.selected().cloned() {
                    self.popup = Some(Popup::Details {
                        item: Box::new(item),
                        scroll: 0,
                    });
                }
            }
            Action::ToggleDetails => {
                self.show_detail = !self.show_detail;
                if self.focus == Focus::Detail {
                    self.focus = Focus::List;
                }
            }
            Action::ToggleSidebar => {
                self.show_sidebar = !self.show_sidebar;
                if !self.show_sidebar {
                    self.focus = Focus::List;
                }
            }
            Action::ToggleFold => self.toggle_fold(),
            Action::Refresh => self.wants_reload = true,
            Action::Help => self.popup = Some(Popup::Help),
            Action::Quit => self.quit = true,
        }
    }

    // -- moving around --------------------------------------------------------------

    fn set_cursor(&mut self, position: usize) {
        self.cursor = position.min(self.items().count().saturating_sub(1));
        self.detail_scroll = 0;
    }

    fn move_cursor(&mut self, step: i32) {
        match self.focus {
            Focus::List => self.set_cursor(self.cursor.saturating_add_signed(step as isize)),
            Focus::Sidebar => self.move_source(step as isize),
            Focus::Detail => {
                self.detail_scroll = self.detail_scroll.saturating_add_signed(step as i16)
            }
        }
    }

    fn move_source(&mut self, step: isize) {
        let shown: Vec<usize> = self.shown_sources().collect();
        let at = shown.iter().position(|n| Some(*n) == self.source_index());
        let to = match at {
            Some(at) => shown[at.saturating_add_signed(step).min(shown.len() - 1)],
            None => 0,
        };
        if Some(to) != self.source_index() {
            self.select_source(self.sources[to].key.clone(), true);
        }
    }

    // -- folding ----------------------------------------------------------------

    /// How many projects an area has in the sidebar.
    pub fn project_count(&self, area: &str) -> usize {
        let inside = |s: &&Source| s.area.as_deref() == Some(area);
        self.sources.iter().filter(inside).count()
    }

    /// Positions in `sources` that aren't folded away. The current one always
    /// shows, even if you jumped into a folded area.
    fn shown_sources(&self) -> impl Iterator<Item = usize> {
        self.sources
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let hidden = s.area.as_ref().is_some_and(|a| self.folded.contains(a));
                !hidden || s.key == self.current
            })
            .map(|(n, _)| n)
    }

    /// Fold or unfold the heading you are at, or else the area.
    fn toggle_fold(&mut self) {
        match self.current_heading() {
            Some(heading) if self.focus != Focus::Sidebar => self.toggle_heading(heading),
            _ => self.toggle_area(),
        }
    }

    /// The heading under the cursor, or the one the selected to-do is under.
    fn current_heading(&self) -> Option<String> {
        let (Key::Project(_), Some(item)) = (&self.current, self.selected()) else {
            return None;
        };
        match item.kind {
            Kind::Heading => Some(item.uuid.clone()),
            _ => item.heading.as_ref().map(|h| h.uuid.clone()),
        }
    }

    fn toggle_heading(&mut self, heading: String) {
        if !self.unfold(&heading) {
            if self.snapshot.heading_todos(&heading).next().is_none() {
                return self.notify(Level::Warning, "This heading is empty");
            }
            self.folded.insert(heading.clone());
            self.folds_changed = true;
        }
        self.anchor = None;
        self.load_items(true);
        // The to-do you were on may be hidden now, so go to its heading.
        if self.folded.contains(&heading) {
            let position = self.items().position(|i| i.uuid == heading);
            self.set_cursor(position.unwrap_or(0));
        }
    }

    /// True if it was folded.
    fn unfold(&mut self, uuid: &str) -> bool {
        let folded = self.folded.remove(uuid);
        self.folds_changed |= folded;
        folded
    }

    /// Fold or unfold the current area, or the one the current project is in.
    fn toggle_area(&mut self) {
        let area = match &self.current {
            Key::Area(uuid) => Some(uuid.clone()),
            _ => self
                .source_index()
                .and_then(|n| self.sources[n].area.clone()),
        };
        let Some(area) = area.filter(|a| self.project_count(a) > 0) else {
            return self.notify(Level::Warning, "Go to an area with projects to fold it");
        };
        self.folds_changed = true;
        if !self.folded.remove(&area) {
            self.folded.insert(area.clone());
            // The project you were on is hidden now, so go to its area.
            if self.current != Key::Area(area.clone()) {
                self.select_source(Key::Area(area), true);
            }
        }
    }

    fn half_page(&mut self, direction: i32) {
        let height = match self.focus {
            Focus::Sidebar => self.areas.sidebar.height,
            Focus::List => self.areas.list.height,
            Focus::Detail => self.areas.detail.height,
        };
        let step = direction * (height / 2).max(1) as i32;
        if self.focus != Focus::List {
            return self.move_cursor(step);
        }
        // Headings take up space too, so step by rows and then find an item.
        let target = self
            .cursor_row()
            .saturating_add_signed(step as isize)
            .min(self.rows.len().saturating_sub(1));
        let item = |row: &ListRow| match row {
            ListRow::Item(n) => Some(*n),
            _ => None,
        };
        let forward = || self.rows.get(target..)?.iter().find_map(item);
        let backward = || self.rows.get(..=target)?.iter().rev().find_map(item);
        let found = if step > 0 {
            forward().or_else(backward)
        } else {
            backward().or_else(forward)
        };
        if let Some(n) = found {
            self.set_cursor(n);
        }
    }

    fn edge(&mut self, top: bool) {
        match self.focus {
            Focus::List => self.set_cursor(if top { 0 } else { usize::MAX }),
            Focus::Sidebar => self.move_source(if top { isize::MIN } else { isize::MAX }),
            Focus::Detail => self.detail_scroll = if top { 0 } else { u16::MAX },
        }
    }

    /// Go to the first item of the next group, or of the previous one.
    fn jump_heading(&mut self, step: i32) {
        if self.focus != Focus::List {
            return;
        }
        let mut next = 0;
        let mut starts = self.groups.iter().map(|group| {
            let start = next;
            next += group.items.len();
            start
        });
        let to = if step > 0 {
            starts.find(|n| *n > self.cursor).unwrap_or(usize::MAX)
        } else {
            starts.take_while(|n| *n < self.cursor).last().unwrap_or(0)
        };
        self.set_cursor(to);
    }

    fn pane_right(&mut self) {
        if self.focus != Focus::List {
            self.focus = Focus::List;
        } else if self.selected().is_some_and(|i| i.kind == Kind::Project) {
            self.enter();
        }
    }

    fn next_pane(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar => Focus::List,
            Focus::List if self.show_detail => Focus::Detail,
            _ if self.show_sidebar => Focus::Sidebar,
            _ => Focus::List,
        };
    }

    fn go_back(&mut self) {
        while let Some(key) = self.history.pop() {
            if self.has_source(&key) {
                return self.select_source(key, false);
            }
        }
    }

    /// Open a project, or rename a to-do.
    fn enter(&mut self) {
        let Some(item) = self.selected() else { return };
        let key = Key::Project(item.uuid.clone());
        if item.kind == Kind::Project && self.has_source(&key) && key != self.current {
            self.select_source(key, true);
        } else if item.kind != Kind::Heading {
            self.rename();
        }
    }

    fn show_parent(&mut self) {
        let Some(item) = self.selected() else { return };
        let item = item.clone();
        self.reveal(&item);
    }

    /// Go to an item in the list it belongs to.
    fn reveal(&mut self, item: &Item) {
        let key = finder::home(item);
        if !self.has_source(&key) {
            return self.notify(Level::Warning, "No parent list to show");
        }
        if let Some(heading) = &item.heading {
            self.unfold(&heading.uuid);
        }
        self.select_source(key, true);
        let position = self.items().position(|i| i.uuid == item.uuid);
        self.set_cursor(position.unwrap_or(0));
    }

    fn finish_find(&mut self) {
        let Some(Popup::Find(finder)) = &self.popup else {
            return;
        };
        let Some(found) = finder.found.get(finder.selected).cloned() else {
            return;
        };
        self.popup = None;
        self.anchor = None;
        match found {
            Found::List { key, .. } => self.select_source(key, true),
            Found::Item { item, .. } => self.reveal(&item),
            Found::All(query) => self.select_source(Key::Search(query), true),
        }
        self.focus = Focus::List;
        self.apply_waiting();
    }

    fn jump(&mut self, text: &str) {
        let needle = text.to_lowercase();
        let find = |test: fn(&str, &str) -> bool| {
            self.sources
                .iter()
                .filter(|s| s.key != Key::LogCompleted)
                .find(|s| test(&s.label.to_lowercase(), &needle))
        };
        let found =
            find(|label, n| label.starts_with(n)).or_else(|| find(|label, n| label.contains(n)));
        match found.map(|s| s.key.clone()) {
            Some(key) => {
                self.select_source(key, true);
                self.focus = Focus::List;
            }
            None => self.notify(Level::Warning, format!("No list matches '{text}'")),
        }
    }

    fn open_in_things(&mut self) {
        if self.still_saving() {
            return;
        }
        let url = match (self.selected(), &self.current) {
            (Some(item), _) => writes::show(&item.uuid),
            (None, Key::Search(query)) => writes::search(query),
            (None, Key::LogCompleted) => writes::show("logbook"),
            (None, Key::Project(uuid) | Key::Area(uuid)) => writes::show(uuid),
            (None, Key::Builtin(_)) => writes::show(&self.label.to_lowercase()),
        };
        self.outbox.push(Write::Url(url));
    }

    // -- changes --------------------------------------------------------------------

    /// Things hasn't told us the ID of a to-do that was only just added.
    fn still_saving(&mut self) -> bool {
        let new = self.selected().is_some_and(|i| edits::is_new(&i.uuid));
        if new {
            self.notify(Level::Warning, "Things is still saving this, try again");
        }
        new
    }

    fn editable(&mut self) -> Option<Item> {
        if self.still_saving() {
            return None;
        }
        let item = self.selected()?.clone();
        if item.kind == Kind::Heading {
            self.notify(
                Level::Warning,
                "Only to-dos and projects can be changed this way",
            );
            return None;
        }
        Some(item)
    }

    /// Queue a change and show it straight away.
    fn change(&mut self, item: &Item, change: Change, message: String) {
        self.change_and(item, change, message, false);
    }

    /// The same for several items, which are undone together: all or none.
    fn change_all(&mut self, items: &[Item], change: impl Fn(&Item) -> Change, message: String) {
        let problem = |i: &Item| writes::update(&self.snapshot, i, &change(i)).err();
        if let Some(problem) = items.iter().find_map(problem) {
            return self.notify(Level::Error, problem);
        }
        self.anchor = None;
        let first = self.undos.len();
        for item in items {
            self.change(item, change(item), message.clone());
        }
        self.join_undos(first, message);
    }

    /// `stay` keeps the item in this list even if it no longer belongs there.
    fn change_and(&mut self, item: &Item, change: Change, message: String, stay: bool) {
        let step = match &change {
            Change::Duplicate => self.removal(item.kind, &item.title, None),
            _ => Step::Restore {
                item: Box::new(item.clone()),
                place: self.place(item, &change),
                change: change.clone(),
            },
        };
        if let Err(e) = self.send_change(item, change, stay) {
            return self.notify(Level::Error, e);
        }
        self.remember(&message, step);
        self.notify(Level::Info, message);
        self.rebuild();
    }

    fn send_change(&mut self, item: &Item, change: Change, stay: bool) -> Result<(), String> {
        let write = writes::update(&self.snapshot, item, &change)?;
        self.outbox.push(write);
        if change == Change::Trash {
            self.clip = (item.kind == Kind::Todo).then(|| Clip::Cut(vec![item.clone()]));
        }
        let mut changed = item.clone();
        edits::apply(&self.base, &mut changed, &change);
        if stay || (changed.status != Status::Open && !changed.trashed) {
            self.lingering.insert(item.uuid.clone(), changed);
        } else {
            self.lingering.remove(&item.uuid);
        }
        self.edits.change(&item.uuid, change, Instant::now());
        Ok(())
    }

    fn repeat(&mut self) {
        match self.last.clone() {
            None => self.notify(Level::Info, "Nothing to repeat"),
            Some(Repeat::Do(action)) => self.act(action),
            Some(Repeat::Answer(action, text)) => {
                // Asks about the item that is selected now.
                self.act(action);
                if let Some(prompt) = self.prompt.take() {
                    self.answer(prompt.ask, text);
                }
            }
            Some(Repeat::MoveTo { uuid, name }) => {
                if let Some(items) = self.movable() {
                    self.move_to(&items, uuid, name);
                }
            }
        }
    }

    // -- pasting --------------------------------------------------------------------

    /// Cut or copy the selected to-dos.
    fn take_selection(&mut self, copy: bool) {
        let Some(items) = self.movable() else { return };
        if copy {
            self.anchor = None;
            self.notify(Level::Info, format!("Copied {}", counted(&items)));
            self.clip = Some(Clip::Copy(items));
            return;
        }
        if items.iter().any(|i| i.trashed) {
            return self.notify(Level::Warning, "It's already in the Trash");
        }
        if items.iter().any(|i| i.template) {
            let text = "Repeating to-dos can only be deleted in the Things app";
            return self.notify(Level::Warning, text);
        }
        let message = format!("Moved {} to the Trash", counted(&items));
        self.change_all(&items, |_| Change::Trash, message);
        self.clip = Some(Clip::Cut(items));
    }

    /// Put copies, or what was deleted last, at the cursor.
    fn paste_clip(&mut self, side: i32) {
        let (items, copy) = match self.clip.clone() {
            None => return self.notify(Level::Info, "Nothing to paste: use dd or yy first"),
            Some(Clip::Copy(items)) => (items, true),
            Some(Clip::Cut(items)) => (items, false),
        };
        let first = self.undos.len();
        for (n, item) in items.iter().enumerate() {
            // The cursor goes along, so the next one goes below.
            self.paste_item(item, copy, if n == 0 { side } else { 1 });
        }
        if items.len() > 1 && self.undos.len() > first {
            let message = format!("Pasted {}", counted(&items));
            self.notify(Level::Info, message.clone());
            self.join_undos(first, message);
        }
    }

    fn paste_item(&mut self, clip: &Item, copy: bool, side: i32) {
        // Only Things itself can copy all there is to these.
        if copy && (clip.kind == Kind::Project || clip.template) {
            let message = format!("Pasted '{}' next to the original", clip.title);
            return self.change(clip, Change::Duplicate, message);
        }
        let Some((mut item, change)) = self.at_cursor(clip) else {
            return self.notify(Level::Warning, "Can't paste into this list");
        };
        if copy {
            item = self.edits.copy(&item, Instant::now());
        }
        let order = self.beside_cursor(&item, side);
        if let Some(heading) = &item.heading {
            self.unfold(&heading.uuid);
        }
        self.anchor = None;
        let step = if copy {
            self.outbox.push(writes::copy(&item));
            if let Some(order) = &order {
                self.put_back(order);
            }
            Step::Uncopy {
                copy: Box::new(item.clone()),
                place: order,
            }
        } else {
            self.clip = None;
            self.untrash(&item, change.as_ref(), order.as_ref());
            Step::Unpaste {
                cut: Box::new(clip.clone()),
                pasted: Box::new(item.clone()),
                change,
                place: order,
            }
        };
        self.rebuild();
        let position = self.items().position(|i| i.uuid == item.uuid);
        self.set_cursor(position.unwrap_or(self.cursor));
        let message = format!("Pasted '{}'", item.title);
        self.remember(&message, step);
        self.notify(Level::Info, message);
    }

    /// Bring `item` back out of the Trash, as it is after `change`.
    fn untrash(&mut self, item: &Item, change: Option<&Change>, place: Option<&Order>) {
        for change in std::iter::once(&Change::Trash).chain(change) {
            self.outbox.extend(undo::restore(item, change));
        }
        self.edits.restore(item, Instant::now());
        if let Some(place) = place {
            self.put_back(place);
        }
    }

    /// The to-do as it will be in the current list, and what changes for that.
    fn at_cursor(&self, cut: &Item) -> Option<(Item, Option<Change>)> {
        let selected = self.selected();
        let when = |when: &str| Some(Change::When(when.into()));
        let change = match &self.current {
            Key::Project(project) => Some(Change::Under {
                heading: self
                    .current_heading()
                    .and_then(|uuid| self.snapshot.link(&uuid)),
                project: project.clone(),
            }),
            Key::Area(area) => Some(Change::MoveTo(area.clone())),
            Key::Builtin(list) => match list {
                Builtin::Inbox if cut.start == Start::Inbox => None,
                // `undo::restore` sends what starts in the Inbox there.
                Builtin::Inbox => when("inbox"),
                Builtin::Today => {
                    let evening = selected.is_some_and(|i| i.evening);
                    let there = cut.start_date.is_some_and(|d| d <= today());
                    match there && cut.evening == evening {
                        true => None,
                        false if evening => when("evening"),
                        false => when("today"),
                    }
                }
                Builtin::Upcoming => when(&selected?.start_date?.to_string()),
                Builtin::Anytime if cut.start == Start::Anytime => None,
                Builtin::Anytime => when("anytime"),
                Builtin::Someday if cut.start == Start::Someday && cut.start_date.is_none() => None,
                Builtin::Someday => when("someday"),
                Builtin::Logbook | Builtin::Trash => return None,
            },
            Key::Search(_) | Key::LogCompleted => return None,
        };
        let mut item = cut.clone();
        if self.current == Key::Builtin(Builtin::Inbox) {
            item.start = Start::Inbox;
            item.start_date = None;
            item.evening = false;
            (item.area, item.project, item.heading) = (None, None, None);
            item.heading_project = None;
        } else if let Some(change) = &change {
            edits::apply(&self.base, &mut item, change);
            if matches!(change, Change::Under { .. }) {
                item.area = None;
                if item.start == Start::Inbox {
                    item.start = Start::Anytime;
                }
            }
        }
        Some((item, change))
    }

    /// Whether Things lets two items be next to each other in the current list.
    fn neighbours(&self, item: &Item, other: &Item) -> bool {
        let link = |link: &Option<Link>| link.as_ref().map(|l| l.uuid.clone());
        let parent = |i: &Item| (i.project_uuid().map(String::from), link(&i.area));
        let same_parent = || parent(item) == parent(other);
        let together = if self.current == Key::Builtin(Builtin::Today) {
            item.evening == other.evening && (!self.snapshot.settings.group_today || same_parent())
        } else {
            // What is for later is kept apart.
            item.start == other.start
                && same_parent()
                && link(&item.heading) == link(&other.heading)
        };
        together
            && item.kind == other.kind
            && (!edits::is_new(&other.uuid) || edits::is_copy(&other.uuid))
    }

    /// How to put a pasted to-do next to the selected one, or as close to it as
    /// Things allows. On a heading, it goes to the top of what is under it.
    fn beside_cursor(&self, item: &Item, side: i32) -> Option<Order> {
        let list = self.current.sortable()?;
        let today = self.current == Key::Builtin(Builtin::Today);
        let selected = self.selected()?;
        let fits = |i: &&Item| self.neighbours(item, i);
        // Also what a folded heading hides.
        let mut order: Vec<Item> = match (&self.current, selected.kind) {
            (Key::Project(_), Kind::Heading) => {
                let under = self.snapshot.heading_todos(&selected.uuid);
                under.filter(fits).cloned().collect()
            }
            _ => self.items().filter(fits).cloned().collect(),
        };
        let (at, before) = match selected.kind {
            Kind::Heading if !order.is_empty() => (0, true),
            _ if fits(&selected) => {
                let at = order.iter().position(|i| i.uuid == selected.uuid)?;
                (at, side < 0)
            }
            _ => match self.items().take(self.cursor).filter(fits).count() {
                0 if order.is_empty() => return None,
                0 => (0, true),
                above => (above - 1, false),
            },
        };
        let write = Write::Reorder {
            items: vec![writes::entry(item)],
            before,
            neighbour: writes::entry(&order[at]),
            list,
        };
        order.insert(if before { at } else { at + 1 }, item.clone());
        Some(Order {
            write,
            today,
            uuids: order.into_iter().map(|i| i.uuid).collect(),
        })
    }

    // -- undo ---------------------------------------------------------------------

    fn remember(&mut self, label: &str, step: Step) {
        self.redos.clear();
        self.undos.push(Undo {
            label: label.into(),
            steps: vec![step],
        });
    }

    /// Make one undo of all but the first `count`.
    fn join_undos(&mut self, count: usize, label: String) {
        let steps: Vec<Step> = self.undos.drain(count..).flat_map(|u| u.steps).collect();
        if !steps.is_empty() {
            self.undos.push(Undo { label, steps });
        }
    }

    /// How to remove what is about to be added. `again` is for what can't come
    /// back out of the Trash.
    fn removal(&self, kind: Kind, title: &str, again: Option<Write>) -> Step {
        let same = |i: &&Item| i.kind == kind && i.title == title;
        Step::Remove {
            kind,
            title: title.into(),
            known: self
                .snapshot
                .items
                .iter()
                .filter(same)
                .map(|i| i.uuid.clone())
                .collect(),
            again,
            place: None,
        }
    }

    /// How to put an item back where it is now in this list, if the change can
    /// make it lose its place.
    fn place(&self, item: &Item, change: &Change) -> Option<Order> {
        if !matches!(change, Change::When(_) | Change::MoveTo(_) | Change::Trash) {
            return None;
        }
        let list = self.current.sortable()?;
        let group = self
            .groups
            .iter()
            .find(|g| g.items.iter().any(|i| i.uuid == item.uuid))?;
        let beside = |i: &&Item| self.neighbours(item, i);
        let order: Vec<&Item> = group.items.iter().filter(beside).collect();
        let at = order.iter().position(|i| i.uuid == item.uuid)?;
        let (before, neighbour) = match at.checked_sub(1) {
            Some(above) => (false, order[above]),
            None => (true, *order.get(1)?),
        };
        Some(Order {
            write: Write::Reorder {
                items: vec![writes::entry(item)],
                before,
                neighbour: writes::entry(neighbour),
                list,
            },
            today: self.current == Key::Builtin(Builtin::Today),
            uuids: order.iter().map(|i| i.uuid.clone()).collect(),
        })
    }

    fn undo(&mut self) {
        let Some(mut undo) = self.undos.pop() else {
            return self.notify(Level::Info, "Nothing to undo");
        };
        let mut back_to = None;
        for step in undo.steps.iter_mut().rev() {
            back_to = self.take_back(step);
            if back_to.is_none() {
                self.undos.push(undo);
                return self.notify(Level::Warning, "Things is still saving this, try again");
            }
        }
        self.show_result(back_to, format!("Undone: {}", undo.label));
        self.redos.push(undo);
    }

    /// Do again what was undone last.
    fn redo(&mut self) {
        let Some(undo) = self.redos.pop() else {
            return self.notify(Level::Info, "Nothing to redo");
        };
        let mut at = None;
        for step in &undo.steps {
            at = self.do_again(step);
            if at.is_none() {
                self.redos.push(undo);
                return self.notify(Level::Warning, "Things is still saving this, try again");
            }
        }
        let cut: Vec<Item> = undo.steps.iter().filter_map(Step::cut).cloned().collect();
        if !cut.is_empty() {
            self.clip = Some(Clip::Cut(cut));
        }
        self.show_result(at, format!("Redone: {}", undo.label));
        self.undos.push(undo);
    }

    fn show_result(&mut self, uuid: Option<String>, message: String) {
        self.anchor = None;
        self.rebuild();
        let position = self.items().position(|i| Some(&i.uuid) == uuid.as_ref());
        if let Some(position) = position {
            self.set_cursor(position);
        }
        self.notify(Level::Info, message);
    }

    /// What was added to Things with this title, whether it is in the Trash now
    /// or not. Of several, `known` leaves out the ones from before.
    fn added(&self, step: &Step, trashed: bool) -> Option<Item> {
        let Step::Remove {
            kind, title, known, ..
        } = step
        else {
            return None;
        };
        let added = self
            .snapshot
            .items
            .iter()
            .filter(|i| i.kind == *kind && i.title == *title && i.trashed == trashed)
            .filter(|i| !edits::is_new(&i.uuid) && !known.contains(&i.uuid));
        // The last one added is undone first, and done again last.
        match trashed {
            true => added.min_by_key(|i| i.created),
            false => added.max_by_key(|i| i.created),
        }
        .cloned()
    }

    /// The opposite of `take_back`, with the same answer.
    fn do_again(&mut self, step: &Step) -> Option<String> {
        match step {
            Step::Restore { item, change, .. } => {
                // It worked the first time, so it does now.
                let _ = self.send_change(item, change.clone(), false);
                Some(item.uuid.clone())
            }
            Step::Unpaste {
                pasted,
                change,
                place,
                ..
            } => {
                self.clip = None;
                self.untrash(pasted, change.as_ref(), place.as_ref());
                Some(pasted.uuid.clone())
            }
            Step::Uncopy { copy, place } => {
                self.untrash(copy, None, place.as_ref());
                Some(copy.uuid.clone())
            }
            Step::Reorder { again, .. } => {
                self.put_back(again);
                again.moved()
            }
            Step::Carry {
                block,
                to,
                project,
                step,
                ..
            } => {
                self.carry(block, to, project, -step);
                block.first().map(|i| i.uuid.clone())
            }
            Step::Remove {
                again: Some(write), ..
            } => {
                self.outbox.push(write.clone());
                Some(String::new())
            }
            Step::Remove { place, .. } => {
                let mut item = self.added(step, true)?;
                item.trashed = false;
                self.untrash(&item, None, place.as_ref());
                Some(item.uuid)
            }
            Step::Heading {
                title,
                project,
                above,
                ..
            } => {
                // It has a new ID.
                let heading = self.snapshot.headings(project).nth(above.len())?;
                if heading.title != *title {
                    return None;
                }
                self.send_delete_heading(&heading.clone());
                Some(String::new())
            }
        }
    }

    /// Returns the ID of the item it was about, or `None` if Things hasn't
    /// told us yet what to remove.
    fn take_back(&mut self, step: &mut Step) -> Option<String> {
        let now = Instant::now();
        let added = self.added(step, false);
        match step {
            Step::Restore {
                item,
                change,
                place,
            } => {
                if *change == Change::Trash && matches!(self.clip, Some(Clip::Cut(_))) {
                    self.clip = None;
                }
                self.outbox.extend(undo::restore(item, change));
                self.lingering.remove(&item.uuid);
                self.edits.restore(item, now);
                if let Some(place) = place {
                    self.put_back(place);
                }
                Some(item.uuid.clone())
            }
            Step::Unpaste { cut: item, .. } => {
                let list = Change::MoveTo(String::new());
                self.outbox.extend(undo::restore(item, &list));
                if item.start != Start::Inbox {
                    let when = Change::When(String::new());
                    self.outbox.extend(undo::restore(item, &when));
                }
                self.outbox.push(Write::Trash(item.kind, item.uuid.clone()));
                self.edits.restore(item, now);
                self.edits.change(&item.uuid, Change::Trash, now);
                // Several are taken back from the last to the first.
                let mut items = vec![Item::clone(item)];
                if let Some(Clip::Cut(after)) = self.clip.take() {
                    items.extend(after);
                }
                self.clip = Some(Clip::Cut(items));
                Some(item.uuid.clone())
            }
            Step::Uncopy { copy: item, .. } => {
                self.outbox.push(Write::Trash(item.kind, item.uuid.clone()));
                self.edits.change(&item.uuid, Change::Trash, now);
                Some(item.uuid.clone())
            }
            Step::Reorder { back, .. } => {
                self.put_back(back);
                back.moved()
            }
            Step::Carry {
                block,
                heading,
                project,
                step,
                ..
            } => {
                self.carry(block, heading, project, *step);
                block.first().map(|i| i.uuid.clone())
            }
            Step::Remove { kind, place, .. } => {
                let added = added?;
                *place = self.place(&added, &Change::Trash);
                let uuid = added.uuid;
                self.outbox.push(match kind {
                    Kind::Heading => Write::DeleteHeading(uuid.clone()),
                    _ => Write::Trash(*kind, uuid.clone()),
                });
                self.edits.change(&uuid, Change::Trash, now);
                Some(uuid)
            }
            Step::Heading {
                title,
                project,
                todos,
                above,
            } => {
                self.outbox.push(Write::RestoreHeading {
                    title: title.clone(),
                    project: project.clone(),
                    todos: todos.clone(),
                });
                if !above.is_empty() {
                    self.outbox.push(Write::ToTop {
                        headings: above.clone(),
                        project: project.clone(),
                    });
                }
                // It gets a new ID, so wait for the database to show it.
                for (_, uuid) in todos {
                    self.edits.forget(uuid);
                }
                Some(String::new())
            }
        }
    }

    fn put_back(&mut self, order: &Order) {
        self.outbox.push(order.write.clone());
        self.edits
            .reorder(order.today, order.uuids.clone(), Instant::now());
    }

    /// Move past a neighbour, from one order to another.
    fn reorder(&mut self, write: Write, today: bool, from: Vec<String>, to: Vec<String>) {
        let mut reverse = write.clone();
        if let Write::Reorder { before, .. } = &mut reverse {
            *before = !*before;
        }
        let order = |write, uuids| Order {
            write,
            today,
            uuids,
        };
        let (back, again) = (order(reverse, from), order(write, to));
        self.put_back(&again);
        self.remember("Moved it", Step::Reorder { back, again });
        self.rebuild();
    }

    fn complete(&mut self) {
        let Some(mut items) = self.changeable() else {
            return;
        };
        let done = |i: &Item| i.status == Status::Completed;
        let reopen = items.iter().all(done);
        items.retain(|i| done(i) == reopen);
        let verb = if reopen { "Reopened" } else { "Completed" };
        let message = format!("{verb} {}", counted(&items));
        self.change_all(&items, |_| Change::Completed(!reopen), message);
    }

    /// Move the selected item past its neighbour.
    fn shift(&mut self, step: i32) {
        if self.focus == Focus::Sidebar {
            return self.shift_source(step);
        }
        let today = self.current == Key::Builtin(Builtin::Today);
        let Some(list) = self.current.sortable() else {
            return self.notify(Level::Warning, "This list has its own order");
        };
        let block = self.chosen();
        let Some(first) = block.first() else { return };
        if block.iter().any(|i| i.kind == Kind::Heading) {
            return match &block[..] {
                [heading] => self.shift_group(heading, step),
                _ => self.notify(Level::Warning, "Select only to-dos under one heading"),
            };
        }
        if block.iter().any(|i| edits::is_new(&i.uuid)) {
            return self.notify(Level::Warning, "Things is still saving this, try again");
        }
        let inside = |i: &Item| block.iter().any(|b| b.uuid == i.uuid);
        let Some(group) = self.groups.iter().find(|g| g.items.iter().any(inside)) else {
            return;
        };
        let mut order: Vec<&Item> = group
            .items
            .iter()
            .filter(|i| i.kind != Kind::Heading)
            .collect();
        if order.iter().filter(|i| inside(i)).count() < block.len() {
            return self.notify(Level::Warning, "Select only to-dos under one heading");
        }
        let Some(start) = order.iter().position(|i| inside(i)) else {
            return;
        };
        let end = start + block.len();
        let next = if step < 0 {
            start.checked_sub(1)
        } else {
            Some(end)
        };
        let Some(neighbour) = next.and_then(|n| order.get(n).copied()) else {
            return self.shift_heading(&block, step);
        };
        // Things sorts these separately.
        let apart = |i: &Item| {
            if today {
                let place = |i: &Item| {
                    let area = i.area.as_ref().map(|a| a.uuid.clone());
                    (i.project_uuid().map(String::from), area)
                };
                self.snapshot.settings.group_today && place(i) != place(first)
            } else {
                i.kind != first.kind
            }
        };
        if block.iter().any(apart) || apart(neighbour) {
            let reason = if today {
                "Today is grouped in Things: you can only move this within its project or area"
            } else {
                "Projects and to-dos are sorted separately"
            };
            return self.notify(Level::Warning, reason);
        }
        if edits::is_new(&neighbour.uuid) {
            return self.notify(Level::Warning, "Things is still saving this, try again");
        }
        let write = Write::Reorder {
            items: block.iter().map(writes::entry).collect(),
            before: step < 0,
            neighbour: writes::entry(neighbour),
            list,
        };
        let before = order.iter().map(|i| i.uuid.clone()).collect();
        if step < 0 {
            order[start - 1..end].rotate_left(1);
        } else {
            order[start..=end].rotate_right(1);
        }
        let uuids = order.into_iter().map(|i| i.uuid.clone()).collect();
        self.reorder(write, today, before, uuids);
    }

    /// Move a heading, with all that is under it, past the next one.
    fn shift_group(&mut self, heading: &Item, step: i32) {
        let Key::Project(project) = self.current.clone() else {
            return;
        };
        let mut order: Vec<writes::Entry> = self
            .snapshot
            .headings(&project)
            .map(writes::entry)
            .collect();
        let Some(from) = order.iter().position(|e| e.1 == heading.uuid) else {
            return;
        };
        let Some(to) = from
            .checked_add_signed(step as isize)
            .filter(|to| *to < order.len())
        else {
            return;
        };
        let write = Write::Reorder {
            items: vec![writes::entry(heading)],
            before: step < 0,
            neighbour: order[to].clone(),
            list: ListName::Project(project),
        };
        let before = order.iter().map(|(_, uuid)| uuid.clone()).collect();
        order.swap(from, to);
        let uuids = order.into_iter().map(|(_, uuid)| uuid).collect();
        self.reorder(write, false, before, uuids);
    }

    /// Move to-dos on from the edge of a heading to the next one in the project.
    fn shift_heading(&mut self, block: &[Item], step: i32) {
        let Key::Project(project) = self.current.clone() else {
            return;
        };
        // Like the groups: first the to-dos without a heading.
        let headings: Vec<Option<Link>> = std::iter::once(None)
            .chain(self.snapshot.headings(&project).map(|h| {
                Some(Link {
                    uuid: h.uuid.clone(),
                    title: h.title.clone(),
                })
            }))
            .collect();
        let uuid = |link: &Option<Link>| link.as_ref().map(|l| l.uuid.clone());
        let from = headings
            .iter()
            .position(|h| uuid(h) == uuid(&block[0].heading));
        let Some(to) = from.and_then(|n| n.checked_add_signed(step as isize)) else {
            return;
        };
        let Some(heading) = headings.get(to) else {
            return;
        };
        let back = Step::Carry {
            block: block.to_vec(),
            heading: block[0].heading.clone(),
            to: heading.clone(),
            project: project.clone(),
            step: -step,
        };
        self.remember("Moved it", back);
        self.carry(block, heading, &project, step);
        self.rebuild();
    }

    /// Put to-dos at the near end of a heading, coming from above (1) or below (-1).
    fn carry(&mut self, block: &[Item], heading: &Option<Link>, project: &str, step: i32) {
        let uuid = |link: &Option<Link>| link.as_ref().map(|l| l.uuid.clone());
        if let Some(heading) = heading {
            self.unfold(&heading.uuid);
        }
        let there: Vec<Item> = self
            .snapshot
            .project_todos(project)
            .into_iter()
            .filter(|i| uuid(&i.heading) == uuid(heading) && !edits::is_new(&i.uuid))
            .collect();
        let items: Vec<writes::Entry> = block.iter().map(writes::entry).collect();
        self.outbox.push(Write::Under {
            items: items.clone(),
            heading: uuid(heading),
            project: project.into(),
        });
        let next_to = if step > 0 {
            there.first()
        } else {
            there.last()
        };
        if let Some(neighbour) = next_to {
            self.outbox.push(Write::Reorder {
                items,
                before: step > 0,
                neighbour: writes::entry(neighbour),
                list: ListName::Project(project.into()),
            });
        }
        let now = Instant::now();
        for item in block {
            let change = Change::Under {
                heading: heading.clone(),
                project: project.into(),
            };
            self.edits.change(&item.uuid, change, now);
        }
        let ids =
            |items: &[Item]| -> Vec<String> { items.iter().map(|i| i.uuid.clone()).collect() };
        let order = if step > 0 {
            [ids(block), ids(&there)].concat()
        } else {
            [ids(&there), ids(block)].concat()
        };
        self.edits.reorder(false, order, now);
    }

    /// Move the current project or area past its neighbour in the sidebar. A
    /// project stays in its area, or among the projects without one.
    fn shift_source(&mut self, step: i32) {
        let entry = |key: &Key| match key {
            Key::Project(uuid) => Some(("project", uuid.clone())),
            Key::Area(uuid) => Some(("area", uuid.clone())),
            _ => None,
        };
        let Some(moving) = entry(&self.current) else {
            let text = "Only projects and areas can be moved in the sidebar";
            return self.notify(Level::Warning, text);
        };
        let Some(at) = self.source_index() else {
            return;
        };
        let area = self.sources[at].area.clone();
        let mut order: Vec<writes::Entry> = self
            .sources
            .iter()
            .filter(|s| s.area == area)
            .filter_map(|s| entry(&s.key))
            .filter(|e| e.0 == moving.0)
            .collect();
        let Some(from) = order.iter().position(|e| *e == moving) else {
            return;
        };
        let Some(to) = from
            .checked_add_signed(step as isize)
            .filter(|to| *to < order.len())
        else {
            return;
        };
        let write = Write::Reorder {
            items: vec![moving],
            before: step < 0,
            neighbour: order[to].clone(),
            list: area.map_or(ListName::Builtin("sidebar"), ListName::Area),
        };
        let before = order.iter().map(|(_, uuid)| uuid.clone()).collect();
        order.swap(from, to);
        let uuids = order.into_iter().map(|(_, uuid)| uuid).collect();
        self.reorder(write, false, before, uuids);
    }

    fn confirmed(&mut self, confirm: Confirm) {
        match confirm {
            Confirm::LogCompleted => self.log_completed(),
            Confirm::DeleteHeading { heading, .. } => {
                self.delete_heading(&heading);
                self.last = Some(Repeat::Do(Action::Delete));
            }
        }
    }

    /// It can't be undone, so ask first, unless the heading is empty.
    fn ask_delete_heading(&mut self) {
        let Some(heading) = self.selected().cloned() else {
            return;
        };
        match self.snapshot.heading_todos(&heading.uuid).count() {
            0 => self.delete_heading(&heading),
            todos => {
                let confirm = Confirm::DeleteHeading {
                    heading: Box::new(heading),
                    todos,
                };
                self.popup = Some(Popup::Confirm(confirm));
            }
        }
    }

    fn delete_heading(&mut self, heading: &Item) {
        let Some(project) = heading.project_uuid() else {
            return;
        };
        let step = Step::Heading {
            title: heading.title.clone(),
            project: project.into(),
            todos: self
                .snapshot
                .heading_todos(&heading.uuid)
                .map(writes::entry)
                .collect(),
            above: self
                .snapshot
                .headings(project)
                .take_while(|h| h.uuid != heading.uuid)
                .map(writes::entry)
                .collect(),
        };
        self.send_delete_heading(heading);
        let message = format!("Deleted heading '{}'", heading.title);
        self.remember(&message, step);
        self.rebuild();
        self.notify(Level::Info, message);
    }

    fn send_delete_heading(&mut self, heading: &Item) {
        self.clip = None;
        let Some(project) = heading.project_uuid() else {
            return;
        };
        self.outbox.push(Write::DeleteHeading(heading.uuid.clone()));
        // Things puts its to-dos at the end of the heading above, if there is one.
        let above = self
            .snapshot
            .headings(project)
            .take_while(|h| h.uuid != heading.uuid)
            .last();
        let now = Instant::now();
        let mut order: Vec<String> = self
            .snapshot
            .project_todos(project)
            .into_iter()
            .filter(|i| i.heading.as_ref().map(|h| &h.uuid) == above.map(|h| &h.uuid))
            .map(|i| i.uuid)
            .collect();
        for todo in self.snapshot.heading_todos(&heading.uuid) {
            let out = Change::Under {
                heading: above.map(|h| Link {
                    uuid: h.uuid.clone(),
                    title: h.title.clone(),
                }),
                project: project.into(),
            };
            self.edits.change(&todo.uuid, out, now);
            order.push(todo.uuid.clone());
        }
        self.edits.reorder(false, order, now);
        self.edits.change(&heading.uuid, Change::Trash, now);
    }

    fn log_completed(&mut self) {
        self.outbox.push(Write::LogCompleted);
        // Don't keep showing what was just marked as done.
        self.lingering.clear();
        self.edits.clear();
        self.rebuild();
        self.notify(Level::Info, "Moved everything done to the Logbook");
    }

    fn cancel(&mut self) {
        let Some(items) = self.changeable() else {
            return;
        };
        let message = format!("Canceled {}", counted(&items));
        self.change_all(&items, |_| Change::Canceled, message);
    }

    fn schedule(&mut self, when: &str) {
        let Some(item) = self.editable() else { return };
        let label = match when {
            "today" => "Today",
            "evening" => "This Evening",
            "anytime" => "Anytime",
            _ => "Someday",
        };
        let message = format!("Moved '{}' to {label}", item.title);
        self.change(&item, Change::When(when.into()), message);
    }

    fn shift_start(&mut self, days: i64) {
        let Some(item) = self.editable() else { return };
        let day = shifted(item.start_date, days).max(today());
        let when = if day == today() {
            "today".into()
        } else {
            day.to_string()
        };
        // It stays put, so pressing the key again moves the same item.
        self.change_and(&item, Change::When(when), format!("Start date {day}"), true);
    }

    fn set_deadline(&mut self, item: &Item, day: NaiveDate) {
        let message = format!("Deadline {day}");
        self.change(item, Change::Deadline(day.to_string()), message);
    }

    /// What a change that works for several is about, unless something can't be changed.
    fn changeable(&mut self) -> Option<Vec<Item>> {
        match self.selection() {
            Some(_) => self.movable(),
            None => self.editable().map(|item| vec![item]),
        }
    }

    /// The to-dos to move to another list, unless there is something else among them.
    fn movable(&mut self) -> Option<Vec<Item>> {
        self.editable()?;
        let items = self.chosen();
        let problem = if items.iter().any(|i| edits::is_new(&i.uuid)) {
            "Things is still saving this, try again"
        } else if items.iter().any(|i| i.kind != Kind::Todo) {
            "This only works with to-dos"
        } else {
            return Some(items);
        };
        self.notify(Level::Warning, problem);
        None
    }

    fn open_move(&mut self) {
        let Some(items) = self.movable() else { return };
        let progress = self.snapshot.progress();
        let mut destinations: Vec<Destination> = self
            .snapshot
            .areas
            .iter()
            .map(|a| Destination {
                key: Key::Area(a.uuid.clone()),
                name: a.title.clone(),
                area: String::new(),
                progress: (0, 0),
            })
            .collect();
        destinations.extend(self.snapshot.projects().map(|p| {
            let area = p.area.as_ref().map(|a| a.title.clone());
            Destination {
                key: Key::Project(p.uuid.clone()),
                name: p.title.clone(),
                area: area.unwrap_or_default(),
                progress: progress.get(&p.uuid[..]).copied().unwrap_or_default(),
            }
        }));
        self.popup = Some(Popup::Move(MovePicker {
            items,
            filter: Field::default(),
            selected: 0,
            destinations,
        }));
    }

    fn finish_move(&mut self) {
        let Some(Popup::Move(picker)) = &self.popup else {
            return;
        };
        let chosen = picker
            .matches()
            .get(picker.selected)
            .map(|d| (d.key.clone(), d.name.clone()));
        let Some((Key::Project(uuid) | Key::Area(uuid), name)) = chosen else {
            return;
        };
        let items = picker.items.clone();
        self.popup = None;
        self.move_to(&items, uuid, name);
        self.apply_waiting();
    }

    fn move_to(&mut self, items: &[Item], uuid: String, name: String) {
        let message = match items.len() {
            1 => format!("Moved to {name}"),
            count => format!("Moved {count} to-dos to {name}"),
        };
        self.change_all(items, |_| Change::MoveTo(uuid.clone()), message);
        self.last = Some(Repeat::MoveTo { uuid, name });
    }

    // -- questions ------------------------------------------------------------------

    fn ask(&mut self, ask: Ask, question: impl Into<String>, value: &str) {
        let placeholder = match ask {
            Ask::When(_) => {
                "today, tmw, fri, +3, evening, someday, 2026-11-15, or with a time: tmw@10:00"
            }
            Ask::Deadline(_) => "tmw, fri, +3 or 2026-11-15",
            Ask::New => "leave empty for a line; #tag adds a tag",
            _ => "",
        };
        let field = Field::new(value.into());
        self.prompt = Some(Prompt {
            question: question.into(),
            placeholder,
            vim: self.keys.vim.then(|| Vim::new(&field)),
            field,
            ask,
        });
    }

    fn new_heading(&mut self) {
        let Key::Project(uuid) = &self.current else {
            return self.notify(Level::Warning, "Headings go in projects: open one first");
        };
        let project = uuid.clone();
        let question = format!("New heading in {}", self.label);
        self.ask(Ask::NewHeading { project }, question, "");
    }

    /// Where a new to-do goes: under the heading you are at, or else in the list.
    fn target(&self) -> Option<Target> {
        match (&self.current, self.current_heading()) {
            (Key::Project(project), Some(heading)) => Some(Target::Heading {
                heading,
                project: project.clone(),
            }),
            _ => self.current.target(),
        }
    }

    fn new_todo(&mut self) {
        if let (Focus::Sidebar, Key::Area(uuid)) = (self.focus, &self.current) {
            let area = uuid.clone();
            let question = format!("New project in {}", self.label);
            return self.ask(Ask::NewProject { area }, question, "");
        }
        if self.current.target().is_none() {
            return self.notify(Level::Warning, "Can't add to this list");
        }
        let question = format!("New to-do in {}", self.label);
        self.ask(Ask::New, question, "");
    }

    fn rename(&mut self) {
        if let Some(item) = self.editable() {
            let title = item.title.clone();
            self.ask(Ask::Rename(item), "Rename", &title);
        }
    }

    fn pick_date(&mut self) {
        if let Some(item) = self.editable() {
            let question = format!("When should '{}' happen?", item.title);
            self.ask(Ask::When(item), question, "");
        }
    }

    fn edit_deadline(&mut self) {
        if let Some(item) = self.editable() {
            let question = format!("Deadline for '{}'", item.title);
            let value = item.deadline.map(|d| d.to_string()).unwrap_or_default();
            self.ask(Ask::Deadline(item), question, &value);
        }
    }

    fn edit_tags(&mut self) {
        let Some(items) = self.changeable() else {
            return;
        };
        let (what, value) = match &items[..] {
            [item] => ("Tags for", item.tags.join(", ")),
            _ => ("Tags to add to", String::new()),
        };
        let what = format!("{what} {}", counted(&items));
        let question = format!("{what} (comma-separated; must already exist)");
        self.ask(Ask::Tags(items), question, &value);
    }

    /// Have the notes or the checklist changed in the user's editor.
    fn edit_text(&mut self, checklist: bool) {
        let Some(item) = self.editable() else { return };
        if checklist && item.kind != Kind::Todo {
            return self.notify(Level::Warning, "Only to-dos have a checklist");
        }
        self.wants_edit = Some(Edit {
            text: match checklist {
                true => editor::checklist(&item.checklist),
                false => item.notes,
            },
            uuid: item.uuid,
            checklist,
        });
    }

    /// The user is done with it. True if the text is still needed.
    pub fn edited(&mut self, edit: Edit, text: String) -> bool {
        // It can have changed in Things too: undoing brings that back.
        let Some(item) = self.snapshot.get(&edit.uuid).cloned() else {
            let path = editor::path();
            let text = format!("It's gone from Things. Your text is in {}", path.display());
            self.notify(Level::Error, text);
            return true;
        };
        let checks = editor::parse_checklist(&text);
        let (same, change, what) = match edit.checklist {
            true => (
                checks == item.checklist,
                Change::Checklist(checks),
                "checklist",
            ),
            false => (text == item.notes, Change::Notes(text), "notes"),
        };
        if same {
            self.notify(Level::Info, "Nothing changed");
            return false;
        }
        // This text fits only one item.
        self.last = None;
        let message = format!("Changed the {what} of '{}'", item.title);
        self.change(&item, change, message);
        true
    }

    fn answer(&mut self, ask: Ask, text: String) {
        let can_be_empty = match &ask {
            Ask::Tags(items) => items.len() == 1,
            Ask::New => true,
            _ => false,
        };
        if text.is_empty() && !can_be_empty {
            return;
        }
        let action = match &ask {
            Ask::When(_) => Some(Action::PickDate),
            Ask::Deadline(_) => Some(Action::Deadline),
            Ask::Tags(items) if items.len() == 1 => Some(Action::Tags),
            Ask::Jump => None,
            // A name fits only one item, and `.` shouldn't do what came before it.
            // Tags for several are added, but for one they would replace its own.
            Ask::New
            | Ask::Rename(_)
            | Ask::Tags(_)
            | Ask::NewHeading { .. }
            | Ask::NewProject { .. } => {
                self.last = None;
                None
            }
        };
        if let Some(action) = action {
            self.last = Some(Repeat::Answer(action, text.clone()));
        }
        match ask {
            Ask::New => {
                let (text, tags) = self.snapshot.split_tags(&text);
                if let Some(target) = self.target() {
                    if let Target::Heading { heading, .. } = &target {
                        self.unfold(heading);
                    }
                    let message = match text.as_str() {
                        "" => "Added a line".into(),
                        _ => format!("Added '{text}'"),
                    };
                    let step = self.removal(Kind::Todo, &text, None);
                    self.remember(&message, step);
                    self.outbox
                        .push(Write::Url(writes::add_todo(&text, &tags, &target)));
                    self.edits
                        .add(&self.base, &text, tags, &target, Instant::now());
                    self.rebuild();
                    self.notify(Level::Info, message);
                }
            }
            Ask::Rename(item) => {
                let (title, tags) = self.snapshot.split_tags(&text);
                let message = format!("Renamed to '{title}'");
                let first = self.undos.len();
                if title != item.title || tags.is_empty() {
                    self.change(&item, Change::Title(title), message.clone());
                }
                if !tags.is_empty() {
                    let tags = with_tags(&item, &tags);
                    self.change(&item, Change::Tags(tags), message.clone());
                }
                self.join_undos(first, message);
            }
            Ask::When(item) => match dates::when(&text, today()) {
                Ok((when, label)) => {
                    let message = format!("Scheduled for {label}");
                    self.change(&item, Change::When(when), message);
                }
                Err(e) => self.notify(Level::Warning, e),
            },
            Ask::Deadline(item) => {
                let text = dates::day(&text, today()).map_or(text, |day| day.to_string());
                let message = format!("Deadline {text}");
                self.change(&item, Change::Deadline(text), message);
            }
            Ask::Tags(items) => {
                let tags: Vec<String> = text
                    .split(',')
                    .map(|t| t.trim().trim_start_matches('#').to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                let shown = if tags.is_empty() {
                    "none".into()
                } else {
                    style::hashtags(&tags, " ")
                };
                let one = items.len() == 1;
                let change = |item: &Item| match one {
                    true => Change::Tags(tags.clone()),
                    false => Change::Tags(with_tags(item, &tags)),
                };
                self.change_all(&items, change, format!("Tags: {shown}"));
            }
            Ask::Jump => self.jump(&text),
            Ask::NewHeading { project } => {
                let title = text.clone();
                let write = Write::Heading { title, project };
                let step = self.removal(Kind::Heading, &text, Some(write.clone()));
                self.remember(&format!("Added heading '{text}'"), step);
                self.notify(Level::Info, format!("Added heading '{text}'"));
                self.outbox.push(write);
            }
            Ask::NewProject { area } => {
                let (text, tags) = self.snapshot.split_tags(&text);
                let step = self.removal(Kind::Project, &text, None);
                self.remember(&format!("Added project '{text}'"), step);
                self.notify(Level::Info, format!("Added project '{text}'"));
                self.unfold(&area);
                self.outbox
                    .push(Write::Url(writes::add_project(&text, &tags, &area)));
            }
        }
    }

    // -- drawing helpers ------------------------------------------------------------

    /// The lines of the sidebar's list: a position in `sources`, or `None` for a
    /// blank line. The button isn't in it, it has its own place.
    pub fn sidebar_rows(&self) -> Vec<Option<usize>> {
        let mut rows = Vec::with_capacity(self.sources.len() + 8);
        for n in self.shown_sources() {
            if self.sources[n].key == Key::LogCompleted {
                continue;
            }
            if self.sources[n].gap {
                rows.push(None);
            }
            rows.push(Some(n));
        }
        rows
    }
}

/// The tags of an item and some more.
fn with_tags(item: &Item, more: &[String]) -> Vec<String> {
    let mut tags = item.tags.clone();
    tags.extend(more.iter().filter(|t| !item.tags.contains(t)).cloned());
    tags
}

fn counted(items: &[Item]) -> String {
    match items {
        [item] => format!("'{}'", item.title),
        _ => format!("{} to-dos", items.len()),
    }
}

fn shifted(from: Option<NaiveDate>, days: i64) -> NaiveDate {
    let base = from.unwrap_or_else(today);
    let by = Days::new(days.unsigned_abs());
    let moved = if days < 0 {
        base.checked_sub_days(by)
    } else {
        base.checked_add_days(by)
    };
    moved.unwrap_or(base)
}
