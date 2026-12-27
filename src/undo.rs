//! What it takes to undo a change, and to do it again. Things has no undo for
//! other apps, so each change remembers how things were before it.

use crate::model::{Item, Kind, Link, Start, Status};
use crate::writes::{self, Change, Entry, Write};

pub struct Undo {
    /// What was done, as it was shown.
    pub label: String,
    /// To be taken back from the last to the first, and done again in order.
    pub steps: Vec<Step>,
}

pub enum Step {
    /// Make an item what it was before a change.
    Restore {
        item: Box<Item>,
        change: Change,
        place: Option<Order>,
    },
    /// Throw a pasted to-do away again.
    Unpaste {
        /// What it was when deleted.
        cut: Box<Item>,
        pasted: Box<Item>,
        /// What pasting it changed.
        change: Option<Change>,
        place: Option<Order>,
    },
    /// Throw a pasted copy away.
    Uncopy {
        copy: Box<Item>,
        place: Option<Order>,
    },
    Reorder {
        back: Order,
        again: Order,
    },
    /// Move to-dos back to the heading they came from.
    Carry {
        block: Vec<Item>,
        heading: Option<Link>,
        /// The heading they went to.
        to: Option<Link>,
        project: String,
        step: i32,
    },
    /// Remove something that was added. Things doesn't tell its ID, so it is
    /// the one with this title that isn't one of those `known` before.
    Remove {
        kind: Kind,
        title: String,
        known: Vec<String>,
        /// Adds it again if it can't come back out of the Trash, like a heading.
        again: Option<Write>,
        /// Where it was when it was removed.
        place: Option<Order>,
    },
    /// Bring back a heading and what was under it, below those `above` it.
    Heading {
        title: String,
        project: String,
        todos: Vec<Entry>,
        above: Vec<Entry>,
    },
}

impl Step {
    /// The to-do it deletes when done again, to be pasted.
    pub fn cut(&self) -> Option<&Item> {
        match self {
            Step::Restore { item, change, .. } => {
                (*change == Change::Trash && item.kind == Kind::Todo).then_some(item)
            }
            _ => None,
        }
    }
}

/// Put items back where they were in a list.
pub struct Order {
    pub write: Write,
    /// In Today, which has an order of its own.
    pub today: bool,
    pub uuids: Vec<String>,
}

impl Order {
    /// The first of the items it moves.
    pub fn moved(&self) -> Option<String> {
        match &self.write {
            Write::Reorder { items, .. } => items.first().map(|(_, uuid)| uuid.clone()),
            _ => None,
        }
    }
}

/// What Things has to do to take back a change to `item`, as it was before.
pub fn restore(item: &Item, change: &Change) -> Vec<Write> {
    let set = |attributes| {
        vec![Write::Restore {
            item: writes::entry(item),
            attributes,
        }]
    };
    match change {
        Change::Title(_) => set(vec![("title", item.title.clone().into())]),
        Change::Tags(_) => set(vec![("tags", item.tags.clone().into())]),
        Change::Notes(_) => set(vec![writes::notes(&item.notes)]),
        Change::Checklist(_) => set(vec![writes::checklist(&item.checklist)]),
        Change::Deadline(_) => {
            let day = item.deadline.map_or(String::new(), |d| d.to_string());
            set(vec![("deadline", day.into())])
        }
        Change::Completed(_) | Change::Canceled => set(vec![match (item.status, change) {
            (Status::Completed, _) => ("completed", true.into()),
            (Status::Canceled, _) => ("canceled", true.into()),
            (Status::Open, Change::Canceled) => ("canceled", false.into()),
            (Status::Open, _) => ("completed", false.into()),
        }]),
        Change::When(_) | Change::MoveTo(_) if item.start == Start::Inbox => {
            vec![Write::ToInbox(item.uuid.clone())]
        }
        Change::When(_) => set(vec![("when", writes::when(item).into())]),
        Change::MoveTo(_) | Change::Under { .. } => set(vec![writes::parent(item)]),
        Change::Trash => set(vec![("trashed", false.into())]),
        // Undone by removing the copy.
        Change::Duplicate => Vec::new(),
    }
}
