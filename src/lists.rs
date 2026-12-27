//! The Things lists, derived from a snapshot in memory.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use chrono::{Duration, Local, NaiveTime};

use crate::model::{Item, Kind, Snapshot, Start, Status, local_time, today};

/// `TMSettings.logInterval` when completed items are logged by hand.
const MANUAL_LOGGING: i64 = 4;
const LOGBOOK_DAYS: i64 = 30;

impl Snapshot {
    /// Items that aren't in the Trash (or in a trashed project), without the
    /// templates of repeating items.
    fn live(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(|i| !i.template && !i.trashed && !i.parent_trashed)
    }

    pub(crate) fn open(&self) -> impl Iterator<Item = &Item> {
        self.live().filter(|i| i.status == Status::Open)
    }

    /// Whether a done item hasn't moved to the Logbook yet.
    fn unlogged(&self) -> impl Fn(&Item) -> bool + use<> {
        let since = self.settings.log_interval.map(|interval| {
            let logged_at = self.settings.logged_at.unwrap_or(0.0);
            let logged_at = local_time(logged_at).unwrap_or_default();
            match interval {
                MANUAL_LOGGING => logged_at,
                _ => logged_at.max(today().and_time(NaiveTime::MIN)),
            }
        });
        move |item| {
            item.status != Status::Open
                && since.is_some_and(|since| item.stopped.is_some_and(|t| t > since))
        }
    }

    /// What lists show: open items, and done ones until they are logged. They go
    /// with their project or heading if that is done too.
    fn shown(&self) -> impl Iterator<Item = &Item> {
        let unlogged = self.unlogged();
        let is_open = |uuid: &str| self.get(uuid).is_none_or(|i| i.status == Status::Open);
        self.live().filter(move |i| {
            i.status == Status::Open
                || unlogged(i)
                    && i.project_uuid().is_none_or(is_open)
                    && i.heading.as_ref().is_none_or(|h| is_open(&h.uuid))
        })
    }

    /// Things keeps what's in a Someday project out of Today, Upcoming and Anytime,
    /// though the items themselves don't say so.
    fn in_someday_project(&self) -> impl Fn(&Item) -> bool + use<> {
        let projects: HashSet<String> = self
            .open()
            .filter(|i| i.kind == Kind::Project && i.start == Start::Someday)
            .map(|i| i.uuid.clone())
            .collect();
        move |item| item.project_uuid().is_some_and(|p| projects.contains(p))
    }

    pub fn inbox(&self) -> Vec<Item> {
        self.shown()
            .filter(|i| i.start == Start::Inbox)
            .cloned()
            .collect()
    }

    /// Today in the app's order, including the completed and canceled items
    /// that haven't moved to the Logbook yet.
    pub fn today(&self) -> Vec<Item> {
        let day = today();
        let someday = self.in_someday_project();
        let mut items: Vec<&Item> = self
            .open()
            .filter(|i| match (i.start, i.start_date) {
                (Start::Anytime, Some(_)) => true,
                (Start::Someday, Some(date)) => date <= day,
                (_, None) => i.deadline.is_some_and(|d| d <= day) && !i.deadline_suppressed,
                _ => false,
            })
            .collect();
        items.sort_by_key(|i| (i.today_index, i.start_date));
        items.extend(self.done_in_today());
        items.retain(|i| !someday(i));
        items.sort_by_key(|i| {
            (
                self.parent_order(i),
                Reverse(i.today_reference),
                i.today_index,
            )
        });
        items.into_iter().cloned().collect()
    }

    fn done_in_today(&self) -> Vec<&Item> {
        let unlogged = self.unlogged();
        self.live()
            .filter(|i| i.start == Start::Anytime && i.start_date.is_some() && unlogged(i))
            .collect()
    }

    /// With "group by project or area" on: no parent first, then projects
    /// without an area, then each area's own items before its projects'.
    fn parent_order(&self, item: &Item) -> impl Ord + use<> {
        if !self.settings.group_today {
            return None;
        }
        let project = item.project_uuid().and_then(|p| self.get(p));
        let area = item
            .area
            .as_ref()
            .or_else(|| project.and_then(|p| p.area.as_ref()))
            .and_then(|link| self.areas.iter().find(|a| a.uuid == link.uuid));
        Some((
            area.map(|a| (a.index, a.uuid.clone())),
            project.map(|p| (p.index, p.uuid.clone())),
        ))
    }

    /// Scheduled items, plus the next occurrence of each repeating one. Things
    /// only creates that on its start date; until then there is just a template.
    pub fn upcoming(&self) -> Vec<Item> {
        let day = today();
        let someday = self.in_someday_project();
        let mut items: Vec<Item> = self
            .shown()
            .filter(|i| i.start == Start::Someday && i.start_date.is_some_and(|d| d > day))
            .cloned()
            .collect();
        items.sort_by_key(|i| (i.start_date, i.today_index, i.index));
        items.extend(
            self.items
                .iter()
                .filter(|i| i.template && !i.trashed && !i.paused && i.status == Status::Open)
                .filter(|i| i.next_date.is_some_and(|d| d > day))
                .map(|i| Item {
                    start: Start::Anytime,
                    start_date: i.next_date,
                    ..i.clone()
                }),
        );
        items.retain(|i| !someday(i));
        items.sort_by_key(|i| i.start_date);
        items
    }

    pub fn anytime(&self) -> Vec<Item> {
        let someday = self.in_someday_project();
        self.shown()
            .filter(|i| i.start == Start::Anytime && i.kind != Kind::Heading && !someday(i))
            .cloned()
            .collect()
    }

    /// Someday, plus the Anytime items that sit in a Someday project.
    pub fn someday(&self) -> Vec<Item> {
        let someday = self.in_someday_project();
        let own = self
            .shown()
            .filter(|i| i.start == Start::Someday && i.start_date.is_none());
        let inherited = self
            .shown()
            .filter(|i| i.start == Start::Anytime && someday(i));
        own.chain(inherited)
            .filter(|i| i.kind != Kind::Heading)
            .cloned()
            .collect()
    }

    /// What was completed or canceled in the last month, newest first.
    pub fn logbook(&self) -> Vec<Item> {
        let cutoff = Local::now().naive_local() - Duration::days(LOGBOOK_DAYS);
        let mut items: Vec<Item> = [Status::Completed, Status::Canceled]
            .into_iter()
            .flat_map(|status| self.live().filter(move |i| i.status == status))
            .filter(|i| i.stopped.is_some_and(|t| t >= cutoff))
            .cloned()
            .collect();
        items.sort_by_key(|i| Reverse(i.stopped));
        items
    }

    pub fn trash(&self) -> Vec<Item> {
        self.items
            .iter()
            .filter(|i| i.trashed && !i.template)
            .cloned()
            .collect()
    }

    pub fn projects(&self) -> impl Iterator<Item = &Item> {
        self.open().filter(|i| i.kind == Kind::Project)
    }

    /// How many to-dos of each project are done, and how many there are, logged
    /// ones included.
    pub fn progress(&self) -> HashMap<&str, (usize, usize)> {
        let mut projects = HashMap::new();
        for item in self.live().filter(|i| i.kind == Kind::Todo) {
            if let Some(project) = item.project_uuid() {
                let (done, all) = projects.entry(project).or_insert((0, 0));
                *done += usize::from(item.status != Status::Open);
                *all += 1;
            }
        }
        projects
    }

    pub fn project_todos(&self, uuid: &str) -> Vec<Item> {
        self.shown()
            .filter(|i| i.kind == Kind::Todo)
            .filter(|i| {
                i.project.as_ref().is_some_and(|p| p.uuid == uuid)
                    || i.heading_project.as_deref() == Some(uuid)
            })
            .cloned()
            .collect()
    }

    /// The projects and to-dos that sit directly in an area.
    pub fn area_items(&self, uuid: &str) -> Vec<Item> {
        let of_kind = |kind| {
            self.shown()
                .filter(move |i| i.kind == kind && i.area.as_ref().is_some_and(|a| a.uuid == uuid))
        };
        of_kind(Kind::Project)
            .chain(of_kind(Kind::Todo))
            .cloned()
            .collect()
    }

    /// The headings of a project, also those with nothing under them.
    pub fn headings(&self, project: &str) -> impl Iterator<Item = &Item> {
        self.open().filter(move |i| {
            i.kind == Kind::Heading && i.project.as_ref().is_some_and(|p| p.uuid == project)
        })
    }

    pub fn heading_todos(&self, uuid: &str) -> impl Iterator<Item = &Item> {
        self.shown().filter(move |i| {
            i.kind == Kind::Todo && i.heading.as_ref().is_some_and(|h| h.uuid == uuid)
        })
    }
}
