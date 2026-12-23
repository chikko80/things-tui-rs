//! Grouping a list's items under headings, as the Things lists do.

use chrono::{Datelike, Days, NaiveDate};

use crate::model::{Item, today};

#[derive(Clone, Debug, Default)]
pub struct Group {
    pub label: Option<String>,
    pub items: Vec<Item>,
}

/// Group items by `key`, keeping first-seen order and the items' order.
fn group_by(items: Vec<Item>, key: impl Fn(&Item) -> Option<String>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for item in items {
        let label = key(&item).filter(|l| !l.is_empty());
        match groups.iter_mut().find(|g| g.label == label) {
            Some(group) => group.items.push(item),
            None => groups.push(Group {
                label,
                items: vec![item],
            }),
        }
    }
    groups
}

fn ungrouped_first(mut groups: Vec<Group>) -> Vec<Group> {
    groups.sort_by_key(|g| g.label.is_some());
    groups
}

pub fn single(items: Vec<Item>) -> Vec<Group> {
    vec![Group { label: None, items }]
}

pub fn today_and_evening(items: Vec<Item>) -> Vec<Group> {
    let (evening, day) = items.into_iter().partition(|i| i.evening);
    vec![
        Group {
            label: None,
            items: day,
        },
        Group {
            label: Some("This Evening".into()),
            items: evening,
        },
    ]
}

fn day_label(date: NaiveDate) -> String {
    let now = today();
    if Some(date) == now.checked_add_days(Days::new(1)) {
        return "Tomorrow".into();
    }
    let format = if date.year() == now.year() {
        "%a %-d %b"
    } else {
        "%a %-d %b %Y"
    };
    date.format(format).to_string()
}

pub fn by_start_date(items: Vec<Item>) -> Vec<Group> {
    group_by(items, |i| i.start_date.map(day_label))
}

pub fn by_stop_date(items: Vec<Item>) -> Vec<Group> {
    group_by(items, |i| i.stopped.map(|t| day_label(t.date())))
}

pub fn by_location(items: Vec<Item>) -> Vec<Group> {
    ungrouped_first(group_by(items, |i| {
        let title = |link: &Option<crate::model::Link>| {
            link.as_ref()
                .map(|l| l.title.clone())
                .filter(|t| !t.is_empty())
        };
        title(&i.project).or_else(|| title(&i.area))
    }))
}

pub fn by_heading(items: Vec<Item>) -> Vec<Group> {
    ungrouped_first(group_by(items, |i| {
        i.heading.as_ref().map(|h| h.title.clone())
    }))
}
