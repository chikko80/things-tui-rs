//! An in-memory copy of the Things database, loaded with a few joined queries.
//! Every list is derived from it (see `lists`), so nothing the user does has to
//! wait for SQLite.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime};
use rusqlite::{Connection, OpenFlags, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Todo,
    Project,
    Heading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Canceled,
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Inbox,
    Anytime,
    Someday,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub uuid: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub title: String,
    pub status: Status,
}

/// A to-do, project or heading.
#[derive(Clone, Debug)]
pub struct Item {
    pub uuid: String,
    pub kind: Kind,
    pub status: Status,
    pub trashed: bool,
    /// The project it is in, directly or through a heading, is in the Trash.
    pub parent_trashed: bool,
    pub title: String,
    pub notes: String,
    pub start: Start,
    pub evening: bool,
    pub start_date: Option<NaiveDate>,
    pub deadline: Option<NaiveDate>,
    pub deadline_suppressed: bool,
    pub reminder: Option<String>,
    pub stopped: Option<NaiveDateTime>,
    pub created: Option<NaiveDateTime>,
    pub index: i64,
    pub today_index: i64,
    /// Packed date `today_index` is relative to, or the closest stand-in.
    pub today_reference: i64,
    pub area: Option<Link>,
    /// The project it is filed in directly (not through a heading).
    pub project: Option<Link>,
    pub heading: Option<Link>,
    pub heading_project: Option<String>,
    /// A repeating item's template, not an occurrence of it.
    pub template: bool,
    pub paused: bool,
    pub next_date: Option<NaiveDate>,
    pub tags: Vec<String>,
    pub checklist: Vec<Check>,
}

impl Item {
    /// An open to-do with nothing in it, which people use as a line between others.
    pub fn is_divider(&self) -> bool {
        self.kind == Kind::Todo
            && self.status == Status::Open
            && self.title.trim().is_empty()
            && self.notes.is_empty()
            && self.checklist.is_empty()
            && self.tags.is_empty()
            && self.deadline.is_none()
            && !self.template
    }

    /// The project it belongs to, directly or through its heading.
    pub fn project_uuid(&self) -> Option<&str> {
        self.project
            .as_ref()
            .map(|p| p.uuid.as_str())
            .or(self.heading_project.as_deref())
    }
}

#[derive(Clone, Debug)]
pub struct Area {
    pub uuid: String,
    pub title: String,
    pub index: i64,
}

#[derive(Clone, Default)]
pub struct Settings {
    /// `None` if this Things version has no such setting.
    pub log_interval: Option<i64>,
    pub logged_at: Option<f64>,
    pub group_today: bool,
    /// Needed to change items. Never print it.
    pub token: Option<String>,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    /// Everything in the database, in Things' `index` order.
    pub items: Vec<Item>,
    pub areas: Vec<Area>,
    /// The titles of all tags.
    pub tags: Vec<String>,
    pub settings: Settings,
    by_uuid: HashMap<String, usize>,
}

/// Things packs dates as year << 16 | month << 12 | day << 7. Year 1 means unset.
pub fn unpack_date(value: i64) -> Option<NaiveDate> {
    let year = (value >> 16) as i32;
    if year < 2 {
        return None;
    }
    let month = ((value >> 12) & 0xF) as u32;
    let day = ((value >> 7) & 0x1F) as u32;
    NaiveDate::from_ymd_opt(year, month, day)
}

pub fn pack_date(day: NaiveDate) -> i64 {
    (i64::from(day.year()) << 16) | (i64::from(day.month()) << 12) | (i64::from(day.day()) << 7)
}

pub fn local_time(timestamp: f64) -> Option<NaiveDateTime> {
    DateTime::from_timestamp(timestamp.floor() as i64, 0)
        .map(|t| t.with_timezone(&Local).naive_local())
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// `THINGSDB`, or the place Things keeps its database.
pub fn database_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("THINGSDB").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path)).filter(|p| p.exists());
    }
    const FILE: &str = "Things Database.thingsdatabase/main.sqlite";
    let container = std::env::home_dir()?
        .join("Library/Group Containers/JLMPQHK86H.com.culturedcode.ThingsMac");
    let newer = std::fs::read_dir(&container).ok().and_then(|entries| {
        entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("ThingsData-"))
            .map(|e| e.path().join(FILE))
            .find(|p| p.exists())
    });
    newer.or_else(|| Some(container.join(FILE)).filter(|p| p.exists()))
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(std::time::Duration::from_secs(2))?;
    Ok(conn)
}

const ITEMS: &str = r#"
SELECT t.uuid, t.type, t.status, t.trashed, t.title, t.notes, t.start, t.startBucket,
       t.startDate, t.deadline, t.deadlineSuppressionDate, t.reminderTime, t.stopDate,
       t.creationDate, t."index", t.todayIndex,
       COALESCE(t.todayIndexReferenceDate, t.startDate, t.deadline, 0),
       a.uuid, a.title, p.uuid, p.title, h.uuid, h.title, hp.uuid,
       IFNULL(p.trashed, 0) OR IFNULL(hp.trashed, 0),
       t.rt1_recurrenceRule IS NOT NULL, t.rt1_instanceCreationPaused,
       t.rt1_nextInstanceStartDate
FROM TMTask t
LEFT JOIN TMArea a ON a.uuid = t.area
LEFT JOIN TMTask p ON p.uuid = t.project
LEFT JOIN TMTask h ON h.uuid = t.heading
LEFT JOIN TMTask hp ON hp.uuid = h.project
ORDER BY t."index"
"#;

fn link(row: &Row, column: usize) -> rusqlite::Result<Option<Link>> {
    let uuid: Option<String> = row.get(column)?;
    let title: Option<String> = row.get(column + 1)?;
    Ok(uuid.map(|uuid| Link {
        uuid,
        title: title.unwrap_or_default(),
    }))
}

fn status(value: Option<i64>) -> Status {
    match value {
        Some(2) => Status::Canceled,
        Some(3) => Status::Completed,
        _ => Status::Open,
    }
}

fn read_item(row: &Row) -> rusqlite::Result<Item> {
    let int = |column: usize| row.get::<_, Option<i64>>(column);
    let time = |column: usize| -> rusqlite::Result<_> {
        Ok(row.get::<_, Option<f64>>(column)?.and_then(local_time))
    };
    let date = |column: usize| -> rusqlite::Result<_> { Ok(int(column)?.and_then(unpack_date)) };
    let text = |column: usize| -> rusqlite::Result<String> {
        Ok(row.get::<_, Option<String>>(column)?.unwrap_or_default())
    };
    Ok(Item {
        uuid: row.get(0)?,
        kind: match int(1)? {
            Some(1) => Kind::Project,
            Some(2) => Kind::Heading,
            _ => Kind::Todo,
        },
        status: status(int(2)?),
        trashed: int(3)? == Some(1),
        title: text(4)?,
        notes: text(5)?,
        start: match int(6)? {
            Some(0) => Start::Inbox,
            Some(2) => Start::Someday,
            _ => Start::Anytime,
        },
        evening: int(7)? == Some(1),
        start_date: date(8)?,
        deadline: date(9)?,
        deadline_suppressed: int(10)?.is_some(),
        reminder: int(11)?
            .filter(|t| *t != 0)
            .map(|t| format!("{:02}:{:02}", (t >> 26) & 0x1F, (t >> 20) & 0x3F)),
        stopped: time(12)?,
        created: time(13)?,
        index: int(14)?.unwrap_or(0),
        today_index: int(15)?.unwrap_or(0),
        today_reference: int(16)?.unwrap_or(0),
        area: link(row, 17)?,
        project: link(row, 19)?,
        heading: link(row, 21)?,
        heading_project: row.get(23)?,
        parent_trashed: row.get(24)?,
        template: row.get(25)?,
        paused: int(26)?.unwrap_or(0) != 0,
        next_date: date(27)?,
        tags: Vec::new(),
        checklist: Vec::new(),
    })
}

impl Snapshot {
    /// Read everything in one transaction, so the parts agree with each other.
    pub fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let tx = conn.unchecked_transaction()?;
        let mut items = tx
            .prepare_cached(ITEMS)?
            .query_map([], read_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let by_uuid: HashMap<String, usize> = items
            .iter()
            .enumerate()
            .map(|(n, item)| (item.uuid.clone(), n))
            .collect();

        let mut tags = tx.prepare_cached(
            r#"SELECT tt.tasks, g.title FROM TMTaskTag tt JOIN TMTag g ON g.uuid = tt.tags
               ORDER BY g."index""#,
        )?;
        let mut rows = tags.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(&n) = by_uuid.get(row.get_ref(0)?.as_str().unwrap_or_default()) {
                items[n].tags.push(row.get(1)?);
            }
        }

        let mut checks = tx.prepare_cached(
            r#"SELECT task, title, status FROM TMChecklistItem ORDER BY "index""#,
        )?;
        let mut rows = checks.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(&n) = by_uuid.get(row.get_ref(0)?.as_str().unwrap_or_default()) {
                items[n].checklist.push(Check {
                    title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    status: status(row.get(2)?),
                });
            }
        }

        let areas = tx
            .prepare_cached(r#"SELECT uuid, title, "index" FROM TMArea ORDER BY "index""#)?
            .query_map([], |row| {
                Ok(Area {
                    uuid: row.get(0)?,
                    title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    index: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let tags = tx
            .prepare_cached("SELECT title FROM TMTag WHERE title != ''")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(Self {
            items,
            areas,
            tags,
            settings: Settings::load(&tx),
            by_uuid,
        })
    }

    pub fn get(&self, uuid: &str) -> Option<&Item> {
        self.by_uuid.get(uuid).map(|&n| &self.items[n])
    }

    pub fn get_mut(&mut self, uuid: &str) -> Option<&mut Item> {
        self.by_uuid.get(uuid).map(|&n| &mut self.items[n])
    }

    /// What is in a project goes to the Trash with it.
    pub fn trash_children(&mut self, project: &str) {
        for item in &mut self.items {
            if item.project_uuid() == Some(project) {
                item.parent_trashed = true;
            }
        }
    }

    /// Add an item above all others, where Things puts new ones.
    pub fn insert_first(&mut self, mut item: Item) {
        item.index = self.items.first().map_or(0, |i| i.index) - 1;
        self.by_uuid.values_mut().for_each(|n| *n += 1);
        self.by_uuid.insert(item.uuid.clone(), 0);
        self.items.insert(0, item);
    }

    /// Put these items or areas in this order, in the places they have now.
    pub fn order(&mut self, uuids: &[String]) {
        let place = |a: &Area| uuids.iter().position(|u| *u == a.uuid);
        if !self.areas.is_empty() && self.areas.iter().all(|a| place(a).is_some()) {
            self.areas.sort_by_key(place);
            // Today can be grouped by area, and goes by this.
            for (n, area) in (0..).zip(&mut self.areas) {
                area.index = n;
            }
            return;
        }
        let from: Vec<usize> = uuids
            .iter()
            .filter_map(|uuid| self.by_uuid.get(uuid).copied())
            .collect();
        let mut to = from.clone();
        to.sort_unstable();
        let moved: Vec<Item> = from.iter().map(|&n| self.items[n].clone()).collect();
        for (n, item) in to.into_iter().zip(moved) {
            self.by_uuid.insert(item.uuid.clone(), n);
            self.items[n] = item;
        }
    }

    /// The same for Today, where the day an item got there counts first.
    pub fn order_today(&mut self, uuids: &[String]) {
        let day = pack_date(today());
        for (n, uuid) in (0..).zip(uuids) {
            if let Some(item) = self.get_mut(uuid) {
                item.today_reference = day;
                item.today_index = n;
            }
        }
    }

    /// Take the tags out of a title like "Buy milk #errand". Only tags that
    /// exist count, so "Fix #42" stays as it is.
    pub fn split_tags(&self, text: &str) -> (String, Vec<String>) {
        let (mut title, mut tags, mut rest) = (String::new(), Vec::new(), text);
        while let Some(c) = rest.chars().next() {
            let after = &rest[c.len_utf8()..];
            let word_starts = title.chars().last().is_none_or(char::is_whitespace);
            match self.tag_at(after).filter(|_| c == '#' && word_starts) {
                Some((tag, after)) => {
                    if !tags.contains(tag) {
                        tags.push(tag.clone());
                    }
                    rest = after.trim_start();
                }
                None => {
                    title.push(c);
                    rest = after;
                }
            }
        }
        match title.trim() {
            // Without anything else, it is the title.
            "" => (text.into(), Vec::new()),
            title => (title.into(), tags),
        }
    }

    /// The longest tag that `text` starts with, and what comes after it.
    fn tag_at<'a>(&self, text: &'a str) -> Option<(&String, &'a str)> {
        let after = |tag: &str| {
            let mut rest = text.chars();
            let same = |c: char| {
                let typed = rest.next();
                typed.is_some_and(|t| t.to_lowercase().eq(c.to_lowercase()))
            };
            let fits = tag.chars().all(same);
            let rest = rest.as_str();
            (fits && !rest.starts_with(|c: char| !c.is_whitespace())).then_some(rest)
        };
        let found = self.tags.iter().filter_map(|t| Some((t, after(t)?)));
        found.max_by_key(|(tag, _)| tag.chars().count())
    }

    /// A link to the area or project with this ID.
    pub fn link(&self, uuid: &str) -> Option<Link> {
        let area = self.areas.iter().find(|a| a.uuid == uuid);
        let title = area
            .map(|a| &a.title)
            .or_else(|| self.get(uuid).map(|i| &i.title))?;
        Some(Link {
            uuid: uuid.into(),
            title: title.clone(),
        })
    }
}

impl Settings {
    /// Columns that this version of Things doesn't have are left at their default.
    fn load(conn: &Connection) -> Self {
        let (log_interval, logged_at) = conn
            .query_row(
                "SELECT IFNULL(logInterval, 0), manualLogDate FROM TMSettings",
                [],
                |row| Ok((Some(row.get(0)?), row.get(1)?)),
            )
            .unwrap_or_default();
        let group_today = conn
            .query_row("SELECT groupTodayByParent FROM TMSettings", [], |row| {
                row.get::<_, Option<bool>>(0)
            })
            .ok()
            .flatten()
            .unwrap_or(false);
        let token = conn
            .query_row(
                "SELECT uriSchemeAuthenticationToken FROM TMSettings
                 WHERE uuid = 'RhAzEf6qDxCD5PmnZVtBZR'",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten()
            .filter(|t| !t.is_empty());
        Self {
            log_interval,
            logged_at,
            group_today,
            token,
        }
    }
}
