mod common;

use common::{Db, hours_ago, packed};
use things_rs::groups;
use things_rs::model::{Item, Status};

fn ids(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.uuid.as_str()).collect()
}

#[test]
fn today_follows_today_index_and_skips_someday_projects() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET startDate = ? WHERE uuid IN ('DREAM', 'DREAM-HEAD')",
        [packed(0)],
    );
    assert_eq!(ids(&db.load().today()), ["BRIEF", "VENUE", "MILK", "MUM"]);
}

#[test]
fn today_sorts_by_reference_date_before_index() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET todayIndexReferenceDate = ?",
        [packed(-1)],
    );
    db.run(
        "UPDATE TMTask SET todayIndexReferenceDate = ? WHERE uuid = 'MILK'",
        [packed(0)],
    );
    assert_eq!(ids(&db.load().today()), ["MILK", "BRIEF", "VENUE", "MUM"]);
}

#[test]
fn today_groups_by_parent_when_things_does() {
    let db = Db::new();
    db.run("UPDATE TMSettings SET groupTodayByParent = 1", []);
    // No parent, then Work's project (VENUE through a heading), then Home.
    assert_eq!(ids(&db.load().today()), ["MUM", "BRIEF", "VENUE", "MILK"]);
}

#[test]
fn today_includes_overdue_deadlines_and_past_scheduled_items() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, deadline, deadlineSuppressionDate) VALUES \
         ('DUE', 'Due', ?1, NULL), ('HUSHED', 'Hushed', ?1, 1)",
        [packed(-1)],
    );
    db.run(
        "INSERT INTO TMTask (uuid, title, start, startDate) VALUES ('CAME', 'Came up', 2, ?)",
        [packed(0)],
    );
    let snapshot = db.load();
    let today = snapshot.today();
    let today = ids(&today);
    assert!(today.contains(&"DUE") && today.contains(&"CAME"));
    assert!(!today.contains(&"HUSHED"));
}

#[test]
fn done_items_stay_in_today_until_things_logs_them() {
    // Last logged by hand 24 hours ago.
    for (hours, shown) in [(1, true), (30, false)] {
        let db = Db::new();
        db.run(
            "UPDATE TMTask SET status = 3, stopDate = ? WHERE uuid = 'MILK'",
            [hours_ago(hours)],
        );
        assert_eq!(ids(&db.load().today()).contains(&"MILK"), shown);
    }
}

#[test]
fn done_items_stay_in_every_list_until_they_are_logged() {
    for (hours, shown) in [(1, true), (30, false)] {
        let db = Db::new();
        let done = |uuid: &str| {
            db.run(
                "UPDATE TMTask SET status = 3, stopDate = ? WHERE uuid = ?",
                rusqlite::params![hours_ago(hours), uuid],
            )
        };
        for uuid in ["INBOX", "BRIEF", "VENUE", "MILK"] {
            done(uuid);
        }
        let snapshot = db.load();
        let has = |items: Vec<Item>, uuid: &str| ids(&items).contains(&uuid);
        assert_eq!(has(snapshot.inbox(), "INBOX"), shown);
        assert_eq!(has(snapshot.anytime(), "MILK"), shown);
        assert_eq!(has(snapshot.area_items("AREA-HOME"), "MILK"), shown);
        assert_eq!(has(snapshot.project_todos("PROJ-LAUNCH"), "BRIEF"), shown);
        assert_eq!(has(snapshot.project_todos("PROJ-LAUNCH"), "VENUE"), shown);
        // It goes with its heading.
        done("HEAD-PREP");
        let snapshot = db.load();
        assert!(!has(snapshot.project_todos("PROJ-LAUNCH"), "VENUE"));
    }
}

#[test]
fn with_automatic_logging_yesterdays_done_items_are_gone() {
    let db = Db::new();
    db.run(
        "UPDATE TMSettings SET logInterval = 1, manualLogDate = NULL",
        [],
    );
    db.run(
        "UPDATE TMTask SET status = 3, stopDate = ? WHERE uuid = 'MILK'",
        [hours_ago(25)],
    );
    assert!(!ids(&db.load().today()).contains(&"MILK"));
}

#[test]
fn evening_items_get_their_own_group() {
    let groups = groups::today_and_evening(Db::new().load().today());
    assert_eq!(groups[1].label.as_deref(), Some("This Evening"));
    assert_eq!(ids(&groups[1].items), ["MUM"]);
}

#[test]
fn upcoming_lists_each_next_repeat_once_in_date_order() {
    let snapshot = Db::new().load();
    let items = snapshot.upcoming();
    assert_eq!(ids(&items), ["BINS", "LATER"]);
    let groups = groups::by_start_date(items);
    assert_eq!(groups[0].label.as_deref(), Some("Tomorrow"));
}

#[test]
fn anytime_and_someday_respect_someday_projects() {
    let snapshot = Db::new().load();
    let anytime = snapshot.anytime();
    let anytime = ids(&anytime);
    assert!(anytime.contains(&"PROJ-LAUNCH") && !anytime.contains(&"DREAM"));
    assert!(!anytime.iter().any(|i| i.starts_with("HEAD")));
    assert_eq!(
        ids(&snapshot.someday()),
        ["PROJ-DREAM", "SOME", "DREAM", "DREAM-HEAD"]
    );
}

#[test]
fn logbook_is_the_last_month_newest_first() {
    assert_eq!(ids(&Db::new().load().logbook()), ["CALLED", "TAXES"]);
}

#[test]
fn inbox_trash_projects_and_areas() {
    let snapshot = Db::new().load();
    assert_eq!(ids(&snapshot.inbox()), ["INBOX"]);
    assert_eq!(ids(&snapshot.trash()), ["TRASH"]);
    assert_eq!(
        ids(&snapshot.project_todos("PROJ-LAUNCH")),
        ["BRIEF", "VENUE"]
    );
    assert_eq!(ids(&snapshot.area_items("AREA-WORK")), ["PROJ-LAUNCH"]);
    assert_eq!(ids(&snapshot.area_items("AREA-HOME")), ["MILK"]);
}

#[test]
fn whats_in_a_trashed_project_is_hidden() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET trashed = 1 WHERE uuid = 'PROJ-LAUNCH'",
        [],
    );
    assert_eq!(ids(&db.load().today()), ["MILK", "MUM"]);
}

#[test]
fn search_ignores_case_and_looks_in_notes_and_areas() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET notes = 'ask for ÖL' WHERE uuid = 'MUM'",
        [],
    );
    let snapshot = db.load();
    assert_eq!(ids(&snapshot.search("BUY")), ["MILK"]);
    assert_eq!(ids(&snapshot.search("öl")), ["MUM"]);
    assert_eq!(ids(&snapshot.search("home")), ["MILK"]);
    assert!(snapshot.search("taxes").is_empty());
}

#[test]
fn tags_and_checklists_are_in_things_order() {
    let snapshot = Db::new().load();
    assert_eq!(snapshot.get("MILK").unwrap().tags, ["errand", "chores"]);
    let checks = &snapshot.get("BRIEF").unwrap().checklist;
    assert_eq!(
        (checks[0].title.as_str(), checks[0].status),
        ("Outline", Status::Completed)
    );
}

#[test]
fn the_database_is_opened_read_only() {
    let db = Db::new();
    let conn = things_rs::model::open(&db.path).unwrap();
    assert!(conn.execute("DELETE FROM TMTask", []).is_err());
}

#[test]
fn a_things_without_the_newer_settings_still_loads() {
    let db = Db::new();
    db.run("ALTER TABLE TMSettings DROP COLUMN groupTodayByParent", []);
    db.run("ALTER TABLE TMSettings DROP COLUMN logInterval", []);
    assert_eq!(db.load().today().len(), 4);
}
