//! Quick Find: lists, headings and to-dos that match what is being typed.

use crate::app::{Builtin, Field, Key, Source};
use crate::model::{Item, Kind, Snapshot, Start, today};

/// More than anyone scrolls through.
const MAX: usize = 100;

#[derive(Clone, Debug)]
pub enum Found {
    List {
        key: Key,
        name: String,
        area: String,
        progress: (usize, usize),
    },
    /// A to-do or heading, and where it is.
    Item { item: Box<Item>, place: String },
    /// The last row: everything that matches, as a list to work on.
    All(String),
}

#[derive(Default)]
pub struct Finder {
    pub query: Field,
    pub selected: usize,
    pub found: Vec<Found>,
}

impl Finder {
    /// Look again, after the query changed.
    pub fn update(&mut self, sources: &[Source], snapshot: &Snapshot) {
        self.selected = 0;
        self.found = find(&self.query.text, sources, snapshot);
    }
}

/// The list an item is in: its project, its area, or else a built-in one.
pub fn home(item: &Item) -> Key {
    let builtin = match (item.start, item.start_date) {
        (Start::Inbox, _) => Builtin::Inbox,
        (Start::Someday, Some(day)) if day > today() => Builtin::Upcoming,
        (Start::Someday, Some(_)) => Builtin::Today,
        (Start::Someday, None) => Builtin::Someday,
        (Start::Anytime, _) => Builtin::Anytime,
    };
    match (item.project_uuid(), &item.area) {
        (Some(project), _) => Key::Project(project.into()),
        (None, Some(area)) => Key::Area(area.uuid.clone()),
        (None, None) => Key::Builtin(builtin),
    }
}

/// "Project › Heading", or the area.
fn place(item: &Item, snapshot: &Snapshot) -> String {
    let project = item.project_uuid().and_then(|uuid| snapshot.get(uuid));
    let parts = [
        project.map(|p| p.title.as_str()),
        item.heading.as_ref().map(|h| h.title.as_str()),
        item.area.as_ref().map(|a| a.title.as_str()),
    ];
    let parts: Vec<&str> = parts.into_iter().flatten().collect();
    parts.join(" › ")
}

/// How well a name fits; 0 is best. Every word has to be somewhere: in the
/// name, or else in the `rest`. `None` if it doesn't fit.
fn rank(words: &[String], name: &str, rest: impl FnOnce() -> String) -> Option<u8> {
    let name = name.to_lowercase();
    if name.starts_with(&words.join(" ")) {
        return Some(0);
    }
    let starts = |word: &String| {
        name.split(|c: char| !c.is_alphanumeric())
            .any(|part| part.starts_with(word.as_str()))
    };
    if words.iter().all(starts) {
        return Some(1);
    }
    if words.iter().all(|w| name.contains(w.as_str())) {
        return Some(2);
    }
    let rest = rest().to_lowercase();
    let anywhere = |w: &String| name.contains(w.as_str()) || rest.contains(w.as_str());
    words.iter().all(anywhere).then_some(3)
}

/// Tags are shown with a #, but don't have one.
fn words(query: &str) -> Vec<String> {
    let lower = query.to_lowercase();
    let words = lower.split_whitespace().map(|w| w.trim_start_matches('#'));
    words.filter(|w| !w.is_empty()).map(String::from).collect()
}

fn rank_item(words: &[String], item: &Item, snapshot: &Snapshot) -> Option<u8> {
    rank(words, &item.title, || {
        let place = place(item, snapshot);
        format!("{place}\n{}\n{}", item.tags.join("\n"), item.notes)
    })
}

/// The letters in this order, with anything in between.
fn letters_in_order(letters: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    let mut rest = name.chars();
    letters.chars().all(|c| rest.any(|n| n == c))
}

fn find(query: &str, sources: &[Source], snapshot: &Snapshot) -> Vec<Found> {
    let words = words(query);
    let area_of = |source: &Source| {
        let area = snapshot
            .areas
            .iter()
            .find(|a| Some(&a.uuid) == source.area.as_ref());
        area.map_or_else(String::new, |a| a.title.clone())
    };
    let list = |source: &Source| Found::List {
        key: source.key.clone(),
        name: source.label.clone(),
        area: area_of(source),
        progress: source.progress,
    };
    let lists = || sources.iter().filter(|s| s.key != Key::LogCompleted);
    if words.is_empty() {
        return lists().map(list).collect();
    }
    let item = |item: &Item| Found::Item {
        place: place(item, snapshot),
        item: Box::new(item.clone()),
    };
    // Projects are among the lists. What's left in a finished one isn't shown.
    let open_project = |uuid: &str| {
        sources
            .iter()
            .any(|s| matches!(&s.key, Key::Project(p) if p == uuid))
    };
    let items: Vec<&Item> = snapshot
        .open()
        .filter(|i| i.kind != Kind::Project)
        .filter(|i| i.project_uuid().is_none_or(open_project))
        .collect();

    let mut ranked: Vec<(u8, Found)> = lists()
        .filter_map(|s| Some((rank(&words, &s.label, || area_of(s))?, list(s))))
        .collect();
    let mut hits: Vec<(u8, &Item)> = items
        .iter()
        .filter_map(|i| Some((rank_item(&words, i, snapshot)?, *i)))
        .collect();
    hits.sort_by_key(|(rank, _)| *rank);
    ranked.extend(hits.into_iter().take(MAX).map(|(rank, i)| (rank, item(i))));
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut found: Vec<Found> = ranked.into_iter().take(MAX).map(|(_, f)| f).collect();

    if found.is_empty() {
        // Perhaps some letters were left out.
        let letters = words.concat();
        let close = |name: &str| letters_in_order(&letters, name);
        found.extend(lists().filter(|s| close(&s.label)).map(list));
        found.extend(items.iter().filter(|i| close(&i.title)).map(|i| item(i)));
        found.truncate(MAX);
    }
    found.push(Found::All(query.trim().into()));
    found
}

impl Snapshot {
    /// Open items that have every word of `query` in their title, place, tags
    /// or notes, ignoring case.
    pub fn search(&self, query: &str) -> Vec<Item> {
        let words = words(query);
        self.open()
            .filter(|i| rank_item(&words, i, self).is_some())
            .cloned()
            .collect()
    }
}
