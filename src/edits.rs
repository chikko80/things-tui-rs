//! Changes that were sent but that Things may not have saved yet. They are laid
//! over each snapshot, so what you did shows at once and doesn't flicker back
//! when an older state of the database is read in between.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, NaiveDateTime, Timelike};

use crate::model::{Item, Kind, Snapshot, Start, Status, pack_date, today};
use crate::writes::{Change, Target};

/// How long a change is shown before the database has the last word.
pub const HOLD: Duration = Duration::from_secs(5);

/// Marks to-dos that Things hasn't given a real ID yet.
const NEW: &str = "new:";
/// The same for pasted copies. Unlike for new ones, Things does tell their real
/// ID, so changes sent after the copy can already use this one.
const COPY: &str = "copy:";

pub fn is_new(uuid: &str) -> bool {
    uuid.starts_with(NEW) || is_copy(uuid)
}

pub fn is_copy(uuid: &str) -> bool {
    uuid.starts_with(COPY)
}

/// The order of a group of items after one of them was moved.
struct Order {
    /// In Today, which has an order of its own.
    today: bool,
    uuids: Vec<String>,
}

#[derive(Default)]
pub struct Edits {
    /// Items that are again what they were before a change.
    restored: Vec<(Item, Instant)>,
    changes: Vec<(String, Change, Instant)>,
    added: Vec<(Item, Instant)>,
    orders: Vec<(Order, Instant)>,
    /// The real IDs of added to-dos.
    arrived: HashMap<String, String>,
    count: usize,
}

impl Edits {
    pub fn change(&mut self, uuid: &str, change: Change, now: Instant) {
        self.changes.push((uuid.into(), change, now + HOLD));
    }

    pub fn add(
        &mut self,
        base: &Snapshot,
        title: &str,
        tags: Vec<String>,
        target: &Target,
        now: Instant,
    ) {
        self.count += 1;
        let mut item = blank(format!("{NEW}{}", self.count), title);
        item.tags = tags;
        match target {
            Target::Inbox => {}
            Target::When(when) => apply(base, &mut item, &Change::When(when.to_string())),
            Target::List(uuid) => apply(base, &mut item, &Change::MoveTo(uuid.clone())),
            Target::Heading { heading, project } => {
                item.start = Start::Anytime;
                let under = Change::Under {
                    heading: base.link(heading),
                    project: project.clone(),
                };
                apply(base, &mut item, &under);
            }
        }
        self.added.push((item, now + HOLD));
    }

    /// Add an open to-do like `item`. Returns the copy.
    pub fn copy(&mut self, item: &Item, now: Instant) -> Item {
        self.count += 1;
        let copy = Item {
            title: item.title.clone(),
            notes: item.notes.clone(),
            start: item.start,
            evening: item.evening,
            start_date: item.start_date,
            deadline: item.deadline,
            reminder: item.reminder.clone(),
            area: item.area.clone(),
            project: item.project.clone(),
            heading: item.heading.clone(),
            heading_project: item.heading_project.clone(),
            tags: item.tags.clone(),
            checklist: item.checklist.clone(),
            today_index: item.today_index,
            today_reference: item.today_reference,
            ..blank(format!("{COPY}{}", self.count), "")
        };
        self.added.push((copy.clone(), now + HOLD));
        copy
    }

    pub fn reorder(&mut self, today: bool, uuids: Vec<String>, now: Instant) {
        self.orders.push((Order { today, uuids }, now + HOLD));
    }

    /// Show an item as it was, without the changes made to it since.
    pub fn restore(&mut self, item: &Item, now: Instant) {
        self.forget(&item.uuid);
        self.restored.push((item.clone(), now + HOLD));
    }

    /// Show an item as it is in the database.
    pub fn forget(&mut self, uuid: &str) {
        self.changes.retain(|(changed, _, _)| changed != uuid);
        self.restored.retain(|(item, _)| item.uuid != uuid);
    }

    pub fn clear(&mut self) {
        self.restored.clear();
        self.orders.clear();
        self.changes.clear();
        self.added.clear();
    }

    /// `base` with the recent changes on top, and the real IDs of new to-dos
    /// that have arrived in it.
    pub fn overlay(
        &mut self,
        base: &Arc<Snapshot>,
        now: Instant,
    ) -> (Arc<Snapshot>, HashMap<String, String>) {
        self.changes.retain(|(_, _, until)| *until > now);
        self.restored.retain(|(_, until)| *until > now);
        self.orders.retain(|(_, until)| *until > now);
        let arrived = &mut self.arrived;
        let mut claimed: HashSet<String> = arrived.values().cloned().collect();
        self.added.retain(|(new, until)| {
            let real = base.items.iter().find(|i| {
                i.title == new.title && i.created >= new.created && !claimed.contains(&i.uuid)
            });
            if let Some(real) = real {
                claimed.insert(real.uuid.clone());
                arrived.insert(new.uuid.clone(), real.uuid.clone());
            }
            real.is_none() && *until > now
        });
        if self.changes.is_empty()
            && self.restored.is_empty()
            && self.added.is_empty()
            && self.orders.is_empty()
        {
            return (Arc::clone(base), self.arrived.clone());
        }
        let real = |uuid: &String| self.arrived.get(uuid).unwrap_or(uuid).clone();
        let mut shown = Snapshot::clone(base);
        for (item, _) in &self.added {
            shown.insert_first(item.clone());
        }
        for (item, _) in &self.restored {
            let uuid = real(&item.uuid);
            if let Some(shown) = shown.get_mut(&uuid) {
                *shown = Item {
                    uuid,
                    ..item.clone()
                };
            }
        }
        for (uuid, change, _) in &self.changes {
            let uuid = &real(uuid);
            if let Some(item) = shown.get_mut(uuid) {
                apply(base, item, change);
            }
            if *change == Change::Trash {
                shown.trash_children(uuid);
            }
        }
        for (order, _) in &self.orders {
            let uuids: Vec<String> = order.uuids.iter().map(real).collect();
            if order.today {
                shown.order_today(&uuids);
            } else {
                shown.order(&uuids);
            }
        }
        (Arc::new(shown), self.arrived.clone())
    }
}

fn now() -> Option<NaiveDateTime> {
    Local::now().naive_local().with_nanosecond(0)
}

fn blank(uuid: String, title: &str) -> Item {
    Item {
        uuid,
        kind: Kind::Todo,
        status: Status::Open,
        trashed: false,
        parent_trashed: false,
        title: title.into(),
        notes: String::new(),
        start: Start::Inbox,
        evening: false,
        start_date: None,
        deadline: None,
        deadline_suppressed: false,
        reminder: None,
        stopped: None,
        created: now(),
        index: 0,
        today_index: 0,
        today_reference: 0,
        area: None,
        project: None,
        heading: None,
        heading_project: None,
        template: false,
        paused: false,
        next_date: None,
        tags: Vec::new(),
        checklist: Vec::new(),
    }
}

/// What Things will do to `item`. Dates it reads as words that we don't know
/// are left for Things to work out.
pub fn apply(base: &Snapshot, item: &mut Item, change: &Change) {
    match change {
        Change::Title(title) => item.title = title.clone(),
        Change::Tags(tags) => item.tags = tags.clone(),
        Change::Notes(notes) => item.notes = notes.clone(),
        Change::Checklist(checks) => item.checklist = checks.clone(),
        Change::Deadline(day) => item.deadline = day.parse().ok().or(item.deadline),
        Change::Completed(done) => {
            item.status = if *done {
                Status::Completed
            } else {
                Status::Open
            };
            item.stopped = done.then(now).flatten();
        }
        Change::Canceled => {
            item.status = Status::Canceled;
            item.stopped = now();
        }
        Change::When(when) => schedule(item, when),
        Change::MoveTo(uuid) => move_to(base, item, uuid),
        Change::Under { heading, project } => {
            let under = heading.is_some();
            item.heading = heading.clone();
            item.heading_project = under.then(|| project.clone());
            item.project = if under { None } else { base.link(project) };
        }
        Change::Trash => item.trashed = true,
        Change::Duplicate => {}
    }
}

fn schedule(item: &mut Item, when: &str) {
    let (start, date) = match when {
        "today" | "evening" => (Start::Anytime, Some(today())),
        "anytime" => (Start::Anytime, None),
        "someday" => (Start::Someday, None),
        "tomorrow" => (Start::Someday, today().succ_opt()),
        _ => match when.split('@').next().unwrap_or(when).parse::<NaiveDate>() {
            Ok(day) if day > today() => (Start::Someday, Some(day)),
            Ok(day) => (Start::Anytime, Some(day)),
            Err(_) => return,
        },
    };
    item.start = start;
    item.start_date = date;
    item.evening = when == "evening";
    // Things puts it at the top of its day.
    item.today_reference = date.map_or(0, pack_date);
    item.today_index = i32::MIN.into();
}

fn move_to(base: &Snapshot, item: &mut Item, uuid: &str) {
    let link = base.link(uuid);
    if link.is_none() {
        return;
    }
    let to_area = base.areas.iter().any(|a| a.uuid == uuid);
    (item.area, item.project) = if to_area { (link, None) } else { (None, link) };
    item.heading = None;
    item.heading_project = None;
    if item.start == Start::Inbox {
        item.start = Start::Anytime;
    }
}
