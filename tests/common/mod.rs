//! A small made-up Things database, and helpers to drive the app on it.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use chrono::{Datelike, Duration, Local, NaiveDate};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use rusqlite::{Connection, params};
use things_rs::app::App;
use things_rs::model::{self, Snapshot};
use things_rs::ui;

const SCHEMA: &str = r#"
CREATE TABLE TMSettings (uuid TEXT PRIMARY KEY, uriSchemeAuthenticationToken TEXT,
    logInterval INTEGER, manualLogDate REAL, groupTodayByParent INTEGER);
CREATE TABLE TMArea (uuid TEXT PRIMARY KEY, title TEXT, visible INTEGER, "index" INTEGER);
CREATE TABLE TMTag (uuid TEXT PRIMARY KEY, title TEXT, "index" INTEGER);
CREATE TABLE TMTaskTag (tasks TEXT, tags TEXT);
CREATE TABLE TMChecklistItem (uuid TEXT PRIMARY KEY, title TEXT, status INTEGER,
    task TEXT, "index" INTEGER);
CREATE TABLE TMTask (
    uuid TEXT PRIMARY KEY, type INTEGER DEFAULT 0, title TEXT, notes TEXT DEFAULT '',
    status INTEGER DEFAULT 0, start INTEGER DEFAULT 1, startDate INTEGER, startBucket INTEGER,
    deadline INTEGER, deadlineSuppressionDate INTEGER, reminderTime INTEGER, stopDate REAL,
    creationDate REAL, "index" INTEGER DEFAULT 0, todayIndex INTEGER,
    todayIndexReferenceDate INTEGER, area TEXT, project TEXT, heading TEXT,
    trashed INTEGER DEFAULT 0, rt1_recurrenceRule BLOB, rt1_instanceCreationPaused INTEGER,
    rt1_nextInstanceStartDate INTEGER
);
"#;

pub fn day(offset: i64) -> NaiveDate {
    Local::now().date_naive() + Duration::days(offset)
}

pub fn packed(offset: i64) -> i64 {
    let d = day(offset);
    ((d.year() as i64) << 16) | ((d.month() as i64) << 12) | ((d.day() as i64) << 7)
}

pub fn hours_ago(hours: i64) -> f64 {
    (Local::now() - Duration::hours(hours)).timestamp() as f64
}

pub struct Db {
    pub path: PathBuf,
    conn: Connection,
}

impl Drop for Db {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Db {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("things-rs-test-{}-{n}.sqlite", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path);
        let db = Self {
            conn: Connection::open(&path).unwrap(),
            path,
        };
        db.fill();
        db
    }

    pub fn run(&self, sql: &str, values: impl rusqlite::Params) {
        self.conn.execute(sql, values).unwrap();
    }

    pub fn load(&self) -> Arc<Snapshot> {
        Arc::new(Snapshot::load(&model::open(&self.path).unwrap()).unwrap())
    }

    fn fill(&self) {
        self.conn.execute_batch(SCHEMA).unwrap();
        self.run(
            "INSERT INTO TMSettings VALUES ('RhAzEf6qDxCD5PmnZVtBZR', 'test-token', 4, ?, 0)",
            [hours_ago(24)],
        );
        self.conn
            .execute_batch(
                r#"
INSERT INTO TMArea VALUES ('AREA-WORK', 'Work', 1, 1), ('AREA-HOME', 'Home', 1, 2);
INSERT INTO TMTag VALUES ('TAG-ERRAND', 'errand', 1), ('TAG-HOME', 'chores', 2);
INSERT INTO TMTask (uuid, title, type, start, area, project) VALUES
    ('PROJ-LAUNCH', 'Launch', 1, 1, 'AREA-WORK', NULL),
    ('PROJ-DREAM', 'Dream project', 1, 2, NULL, NULL),
    ('HEAD-PREP', 'Prep', 2, 1, NULL, 'PROJ-LAUNCH'),
    ('HEAD-DREAM', 'Later', 2, 1, NULL, 'PROJ-DREAM');
INSERT INTO TMTask (uuid, title, start) VALUES
    ('INBOX', 'Inbox idea', 0), ('SOME', 'Someday thing', 2);
INSERT INTO TMTask (uuid, title, project) VALUES ('DREAM', 'Learn Japanese', 'PROJ-DREAM');
INSERT INTO TMTask (uuid, title, heading) VALUES ('DREAM-HEAD', 'Book a flight', 'HEAD-DREAM');
INSERT INTO TMTask (uuid, title, trashed) VALUES ('TRASH', 'Binned', 1);
INSERT INTO TMTaskTag VALUES ('MILK', 'TAG-HOME'), ('MILK', 'TAG-ERRAND');
INSERT INTO TMChecklistItem VALUES ('C2', 'Draft', 0, 'BRIEF', 2), ('C1', 'Outline', 3, 'BRIEF', 1);
"#,
            )
            .unwrap();
        let today = packed(0);
        let add = "INSERT INTO TMTask (uuid, title, startDate, todayIndex, \"index\", project, \
                   heading, area, startBucket, deadline) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
        let none = None::<String>;
        self.run(
            add,
            params![
                "BRIEF",
                "Write brief",
                today,
                1,
                1,
                "PROJ-LAUNCH",
                none,
                none,
                0,
                packed(2)
            ],
        );
        self.run(
            add,
            params![
                "VENUE",
                "Book venue",
                today,
                2,
                2,
                none,
                "HEAD-PREP",
                none,
                0,
                none
            ],
        );
        self.run(
            add,
            params![
                "MILK",
                "Buy milk",
                today,
                3,
                3,
                none,
                none,
                "AREA-HOME",
                0,
                none
            ],
        );
        self.run(
            add,
            params!["MUM", "Call mum", today, 4, 4, none, none, none, 1, none],
        );
        self.run(
            "INSERT INTO TMTask (uuid, title, start, startDate) VALUES ('LATER', 'Renew passport', 2, ?)",
            [packed(10)],
        );
        self.run(
            "INSERT INTO TMTask (uuid, title, status, stopDate) VALUES ('TAXES', 'Filed taxes', 3, ?), \
             ('CALLED', 'Called it off', 2, ?), ('OLD', 'Ancient chore', 3, ?)",
            [hours_ago(48), hours_ago(30), hours_ago(24 * 40)],
        );
        self.run(
            "INSERT INTO TMTask (uuid, title, start, rt1_recurrenceRule, rt1_instanceCreationPaused, \
             rt1_nextInstanceStartDate) VALUES ('BINS', 'Put the bins out', 2, 'r', 0, ?1), \
             ('PAUSED', 'Paused repeat', 2, 'r', 1, ?1), ('UNSET', 'Finished repeat', 2, 'r', 0, 69760)",
            [packed(1)],
        );
    }
}

pub fn app(db: &Db) -> App {
    let mut app = App::new(db.load());
    press(&mut app, "l"); // the sidebar has the keyboard at first
    app
}

pub fn send(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle(Event::Key(KeyEvent::new(code, modifiers)));
}

/// Press each character in turn; `\n` is Enter, `\x1b` Escape, `^x` Control-x, `~x` Alt-x.
pub fn press(app: &mut App, keys: &str) {
    let mut chars = keys.chars();
    while let Some(c) = chars.next() {
        match c {
            '\n' => send(app, KeyCode::Enter, KeyModifiers::NONE),
            '\x1b' => send(app, KeyCode::Esc, KeyModifiers::NONE),
            '\x08' => send(app, KeyCode::Backspace, KeyModifiers::NONE),
            '~' => send(app, KeyCode::Char(chars.next().unwrap()), KeyModifiers::ALT),
            '^' => {
                let code = KeyCode::Char(chars.next().unwrap());
                send(app, code, KeyModifiers::CONTROL);
            }
            c => send(app, KeyCode::Char(c), KeyModifiers::NONE),
        }
    }
}

pub fn selected(app: &App) -> &str {
    app.selected().map_or("", |i| i.uuid.as_str())
}

pub fn shown(app: &App) -> Vec<&str> {
    app.items().map(|i| i.uuid.as_str()).collect()
}

/// What the app looks like, as lines of text.
pub fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            let line: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            line.trim_end().to_string()
        })
        .collect()
}
