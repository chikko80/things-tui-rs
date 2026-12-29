mod common;

use common::{Db, app, day, packed, press, selected, send, shown};
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};
use vithings::app::{App, Builtin, Focus, Key, Level, Popup};
use vithings::keys::{self, Keymap};
use vithings::model::{Kind, Status};
use vithings::state;
use vithings::writes::{self, ListName, Write};

fn url(write: &Write) -> &str {
    match write {
        Write::Url(url) => url,
        other => panic!("not a URL: {other:?}"),
    }
}

fn only_url(app: &App) -> &str {
    assert_eq!(app.outbox.len(), 1, "expected one change");
    url(&app.outbox[0])
}

fn update(id: &str, change: &str) -> String {
    format!("things:///update?id={id}&{change}&auth-token=test-token")
}

#[test]
fn moving_around_the_list_skips_headings() {
    let db = Db::new();
    let mut app = app(&db);
    app.areas.list.height = 6;
    for (keys, uuid) in [
        ("j", "VENUE"),
        ("k", "BRIEF"),
        ("k", "BRIEF"),
        ("G", "MUM"),
        ("j", "MUM"),
        ("gg", "BRIEF"),
        ("^d", "MUM"), // three rows down is the gap above This Evening
        ("^u", "MILK"),
        ("^u", "BRIEF"),
    ] {
        press(&mut app, keys);
        assert_eq!(selected(&app), uuid, "after {keys}");
    }
    assert!(app.outbox.is_empty());
}

#[test]
fn h_and_l_switch_panes_and_l_only_opens_projects() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "l");
    assert!(app.prompt.is_none());
    press(&mut app, "bh"); // h brings a hidden sidebar back
    assert!(app.show_sidebar && app.focus == Focus::Sidebar);
    press(&mut app, "j");
    assert_eq!(app.current, Key::Builtin(Builtin::Upcoming));
    press(&mut app, "G");
    assert_eq!(app.current, Key::LogCompleted);
    press(&mut app, "kkk"); // Home, Launch, then Work
    press(&mut app, "ll");
    assert_eq!(app.current, Key::Project("PROJ-LAUNCH".into()));
    press(&mut app, "^o");
    assert_eq!(app.current, Key::Area("AREA-WORK".into()));
}

#[test]
fn go_to_keys_and_back() {
    let db = Db::new();
    for (letter, number, list) in [
        ("gi", "1", Builtin::Inbox),
        ("gt", "2", Builtin::Today),
        ("gu", "3", Builtin::Upcoming),
        ("ga", "4", Builtin::Anytime),
        ("gs", "5", Builtin::Someday),
        ("gl", "6", Builtin::Logbook),
    ] {
        for keys in [letter, number] {
            let mut app = app(&db);
            press(&mut app, keys);
            assert_eq!(app.current, Key::Builtin(list));
            press(&mut app, "^o");
            assert_eq!(app.current, Key::Builtin(Builtin::Today));
        }
    }
}

#[test]
fn an_unknown_second_key_only_cancels() {
    let db = Db::new();
    for second in ["x", "\x1b", "q", "^d", " "] {
        let mut app = app(&db);
        press(&mut app, "s");
        assert!(app.keys.hint(&app.pending).contains("evening"));
        press(&mut app, second);
        assert!(app.pending.is_empty() && app.outbox.is_empty() && !app.quit);
        press(&mut app, "j");
        assert_eq!(selected(&app), "VENUE");
    }
}

#[test]
fn space_and_x_complete_and_reopen() {
    let db = Db::new();
    for key in [" ", "x"] {
        let mut app = app(&db);
        press(&mut app, key);
        assert_eq!(only_url(&app), update("BRIEF", "completed=true"));
        assert_eq!(app.selected().unwrap().status, Status::Completed);
        app.outbox.clear();
        press(&mut app, key);
        assert_eq!(only_url(&app), update("BRIEF", "completed=false"));
        assert_eq!(app.selected().unwrap().status, Status::Open);
    }
}

#[test]
fn one_key_changes() {
    let db = Db::new();
    let in_three = format!("deadline={}", day(3));
    for (keys, change) in [
        ("X", "canceled=true"),
        ("st", "when=today"),
        ("se", "when=evening"),
        ("sa", "when=anytime"),
        ("ss", "when=someday"),
        ("[", "when=today"),
        (">", in_three.as_str()), // it was due in two days
    ] {
        let mut app = app(&db);
        press(&mut app, keys);
        assert_eq!(only_url(&app), update("BRIEF", change), "after {keys}");
    }
}

#[test]
fn projects_use_their_own_command() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\n ");
    assert_eq!(
        only_url(&app),
        "things:///update-project?id=PROJ-LAUNCH&completed=true&auth-token=test-token"
    );
}

#[test]
fn text_is_encoded_and_command_keys_are_just_text_in_prompts() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "ojgs 2/3 & ü\"$(x)\n");
    assert_eq!(
        only_url(&app),
        "things:///add?title=jgs%202%2F3%20%26%20%C3%BC%22%24%28x%29&when=today"
    );
}

#[test]
fn new_to_dos_go_into_the_current_list() {
    let db = Db::new();
    for (go, target) in [
        ("gi", ""),
        ("ga", "&when=anytime"),
        ("gplaunch\n", "&list-id=PROJ-LAUNCH"),
        ("gphome\n", "&list-id=AREA-HOME"),
    ] {
        let mut app = app(&db);
        press(&mut app, go);
        press(&mut app, "oA\n");
        assert_eq!(only_url(&app), format!("things:///add?title=A{target}"));
    }
    let mut app = app(&db);
    press(&mut app, "glo");
    assert!(app.prompt.is_none());
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Warning);
}

#[test]
fn a_new_to_do_without_text_is_a_line() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gio\n");
    assert!(app.items().any(|i| i.is_divider()));
    assert_eq!(only_url(&app), "things:///add?title=");
    // Other names can't be empty.
    press(&mut app, "gpwork\nO\n");
    assert_eq!(app.outbox.len(), 1);
}

#[test]
fn renaming_edits_the_old_title() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "i");
    assert_eq!(app.prompt.as_ref().unwrap().field.text, "Write brief");
    press(&mut app, "^wmemo");
    common::send(&mut app, KeyCode::Home, KeyModifiers::NONE);
    press(&mut app, "é\n");
    assert_eq!(only_url(&app), update("BRIEF", "title=%C3%A9Write%20memo"));
    assert_eq!(app.selected().unwrap().title, "éWrite memo");
}

#[test]
fn dates_tags_and_deadlines_ask_first() {
    let db = Db::new();
    let tomorrow = day(1);
    let (when, at_ten, deadline) = (
        format!("when={tomorrow}"),
        format!("when={tomorrow}%4010%3A00am"),
        format!("deadline={tomorrow}"),
    );
    for (keys, uuid, change) in [
        ("sdtomorrow\n", "BRIEF", when.as_str()),
        ("sdtmw@10:00\n", "BRIEF", &at_ten),
        ("jDtmw\n", "VENUE", &deadline),
        ("jD2030-01-02\n", "VENUE", "deadline=2030-01-02"),
        ("jjt, #new\n", "MILK", "tags=errand%2Cchores%2Cnew"),
        ("jjt^u\n", "MILK", "tags="),
    ] {
        let mut app = app(&db);
        press(&mut app, keys);
        assert_eq!(only_url(&app), update(uuid, change));
    }
    let mut app = app(&db);
    press(&mut app, "sdtoday\x1b\x1b");
    press(&mut app, "sd\n");
    assert!(app.outbox.is_empty() && app.prompt.is_none());
    press(&mut app, "sdtmw@25:00\n");
    assert!(app.outbox.is_empty() && app.toast.is_some());
}

#[test]
fn move_filters_picks_and_cancels() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "m\x1b");
    assert!(app.popup.is_none() && app.outbox.is_empty());
    press(&mut app, "mlaujk\x08\x08");
    let Some(Popup::Move(picker)) = &app.popup else {
        panic!("no Move list")
    };
    assert_eq!(picker.matches().len(), 1);
    press(&mut app, "\n");
    assert_eq!(only_url(&app), update("BRIEF", "list-id=PROJ-LAUNCH"));
}

#[test]
fn repeats_cant_be_completed_or_rescheduled() {
    let db = Db::new();
    for keys in ["gu ", "guX", "gust", "gu]", "gu>", "gudd"] {
        let mut app = app(&db);
        press(&mut app, keys);
        assert_eq!(selected(&app), "BINS");
        assert!(app.outbox.is_empty(), "after {keys}");
        assert!(app.toast.as_ref().unwrap().text.contains("repeating"));
        assert_eq!(app.selected().unwrap().status, Status::Open);
    }
    let mut app = app(&db);
    press(&mut app, "gui!\n");
    assert!(only_url(&app).contains("title=Put%20the%20bins%20out%21"));
}

#[test]
fn without_a_token_nothing_is_sent() {
    let db = Db::new();
    db.run(
        "UPDATE TMSettings SET uriSchemeAuthenticationToken = ''",
        [],
    );
    let mut app = app(&db);
    press(&mut app, " ");
    assert!(app.outbox.is_empty());
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Error);
    assert_eq!(app.selected().unwrap().status, Status::Open);
}

#[test]
fn done_items_stay_in_place_until_they_are_logged() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gplaunch\njj ");
    db.run(
        "UPDATE TMTask SET status = 3, stopDate = ? WHERE uuid = 'VENUE'",
        [common::hours_ago(0)],
    );
    app.set_snapshot(db.load());
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE"]);
    assert_eq!(selected(&app), "VENUE");
    press(&mut app, "gt^o");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE"]);
    assert_eq!((app.open_count(), app.heading_count("HEAD-PREP")), (1, 0));
    press(&mut app, "jdd");
    assert!(app.popup.is_some(), "a heading with done items isn't empty");
    press(&mut app, "\x1bf");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP"]);
    press(&mut app, "f");
    db.run(
        "UPDATE TMSettings SET manualLogDate = ?",
        [common::hours_ago(-1)],
    );
    press(&mut app, "gt");
    app.set_snapshot(db.load());
    press(&mut app, "^o");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP"]);
}

#[test]
fn done_items_move_like_the_others() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, project, \"index\") VALUES \
         ('P1', 'a', 'PROJ-LAUNCH', -9), ('P2', 'b', 'PROJ-LAUNCH', -8), \
         ('P3', 'c', 'PROJ-LAUNCH', -7)",
        [],
    );
    let start = ["P1", "P2", "P3", "BRIEF", "HEAD-PREP", "VENUE"];
    for (keys, expected) in [
        (" ~j", ["P2", "P1", "P3", "BRIEF", "HEAD-PREP", "VENUE"]),
        (" ~j~j", ["P2", "P3", "P1", "BRIEF", "HEAD-PREP", "VENUE"]),
        ("jX~k", ["P2", "P1", "P3", "BRIEF", "HEAD-PREP", "VENUE"]),
        // past another done one, and an open one past a done one
        (" j ~k", ["P2", "P1", "P3", "BRIEF", "HEAD-PREP", "VENUE"]),
        (" j~k", ["P2", "P1", "P3", "BRIEF", "HEAD-PREP", "VENUE"]),
        (" jjV~k", ["P1", "P3", "P2", "BRIEF", "HEAD-PREP", "VENUE"]),
        // on to the next heading
        ("jjj ~j", ["P1", "P2", "P3", "HEAD-PREP", "BRIEF", "VENUE"]),
        ("G ~k", ["P1", "P2", "P3", "BRIEF", "VENUE", "HEAD-PREP"]),
        (" ddjp", ["P2", "P3", "P1", "BRIEF", "HEAD-PREP", "VENUE"]),
    ] {
        let mut app = app(&db);
        press(&mut app, &format!("gplaunch\n{keys}"));
        assert_eq!(shown(&app), expected, "{keys:?}");
        let done = app.items().filter(|i| i.status != Status::Open).count();
        assert_eq!(done, keys.matches([' ', 'X']).count(), "{keys:?}");
        let cursor = selected(&app).to_string();
        app.set_snapshot(db.load());
        assert_eq!(shown(&app), expected, "{keys:?} after a reload");
        assert_eq!(selected(&app), cursor);
        press(&mut app, "uuuu");
        assert_eq!(shown(&app), start, "{keys:?} undone");
        assert!(app.items().all(|i| i.status == Status::Open));
    }
}

#[test]
fn new_data_waits_for_an_open_prompt() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "sd");
    db.run("DELETE FROM TMTask WHERE uuid = 'MILK'", []);
    app.set_snapshot(db.load());
    assert_eq!(shown(&app).len(), 4);
    press(&mut app, "\x1b\x1b");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MUM"]);
}

#[test]
fn the_cursor_follows_its_item_when_data_changes() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "jj");
    db.run("DELETE FROM TMTask WHERE uuid = 'BRIEF'", []);
    app.set_snapshot(db.load());
    assert_eq!(selected(&app), "MILK");
}

#[test]
fn search_then_open_in_things() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "/milk^n\n");
    assert_eq!(shown(&app), ["MILK"]);
    press(&mut app, "gx");
    assert_eq!(only_url(&app), "things:///show?id=MILK");
    app.outbox.clear();
    press(&mut app, "/zzz\ngx");
    assert_eq!(only_url(&app), "things:///search?query=zzz");
}

#[test]
fn parent_list_selects_the_same_item() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "jL"); // filed under a heading
    assert_eq!(app.current, Key::Project("PROJ-LAUNCH".into()));
    assert_eq!(selected(&app), "VENUE");
}

#[test]
fn pop_ups_close_and_dont_leak_keys() {
    let db = Db::new();
    for (open, close) in [("?", "?"), ("?", "\x1b"), ("K", "K"), ("K", "q")] {
        let mut app = app(&db);
        press(&mut app, open);
        press(&mut app, " G");
        assert!(app.popup.is_some() && app.outbox.is_empty());
        press(&mut app, close);
        assert!(app.popup.is_none() && !app.quit);
        assert_eq!(selected(&app), "BRIEF");
    }
}

#[test]
fn pasted_text_cant_press_keys() {
    let db = Db::new();
    let mut app = app(&db);
    app.handle(Event::Paste("q  X".into()));
    assert!(!app.quit && app.outbox.is_empty());
    press(&mut app, "o");
    app.handle(Event::Paste("two\nlines".into()));
    assert_eq!(app.prompt.as_ref().unwrap().field.text, "two lines");
}

#[test]
fn esc_quits_only_a_popup_with_nothing_to_cancel() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "\x1b");
    assert!(!app.quit);
    app.esc_quits = true;
    for open in ["V", "g", "?", "o\x1b"] {
        press(&mut app, open);
        press(&mut app, "\x1b");
        assert!(!app.quit, "{open}");
    }
    press(&mut app, "\x1b");
    assert!(app.quit);
}

#[test]
fn an_empty_database_is_fine() {
    let mut app = App::new(Default::default());
    press(&mut app, "jkGgg^d^u iXyymtDsd[.KhjGLl");
    press(&mut app, "\x1bq");
    assert!(app.quit && app.outbox.is_empty());
}

#[test]
fn a_past_start_date_moves_as_if_it_was_today() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET startDate = ? WHERE uuid = 'BRIEF'",
        [packed(-3)],
    );
    for (key, when) in [("]", day(1).to_string()), ("[", "today".into())] {
        let mut app = app(&db);
        press(&mut app, &format!("jj{key}")); // sorted last by its older date
        assert_eq!(only_url(&app), update("BRIEF", &format!("when={when}")));
    }
}

#[test]
fn a_new_to_do_shows_at_once_and_gets_its_real_id() {
    let db = Db::new();
    let mut app = app(&db);
    let before = app.sources[1].count;
    press(&mut app, "oFresh\n");
    assert!(app.items().any(|i| i.title == "Fresh"));
    assert_eq!(app.sources[1].count, before + 1);
    app.outbox.clear();
    press(&mut app, "gg ");
    assert_eq!(app.selected().unwrap().title, "Fresh");
    assert!(app.outbox.is_empty(), "it has no ID to change yet");

    app.set_snapshot(db.load()); // Things hasn't saved it yet
    assert_eq!(app.items().filter(|i| i.title == "Fresh").count(), 1);
    db.run(
        "INSERT INTO TMTask (uuid, title, startDate, todayIndex, creationDate)
         SELECT 'FRESH', 'Fresh', startDate, -9, ? FROM TMTask WHERE uuid = 'BRIEF'",
        [common::hours_ago(0)],
    );
    app.set_snapshot(db.load());
    assert_eq!(app.items().filter(|i| i.title == "Fresh").count(), 1);
    assert_eq!(selected(&app), "FRESH");
}

#[test]
fn an_older_database_state_doesnt_undo_a_tick() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, " ");
    app.set_snapshot(db.load());
    assert_eq!(app.selected().unwrap().status, Status::Completed);
    press(&mut app, " ");
    // Things only got round to the first change.
    db.run(
        "UPDATE TMTask SET status = 3, stopDate = ? WHERE uuid = 'BRIEF'",
        [common::hours_ago(0)],
    );
    app.set_snapshot(db.load());
    assert_eq!(app.selected().unwrap().status, Status::Open);
}

#[test]
fn a_change_that_fails_is_taken_back() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, " ");
    app.write_failed("no".into());
    assert_eq!(app.selected().unwrap().status, Status::Open);
}

#[test]
fn nudging_a_date_twice_moves_the_same_item() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "]]");
    assert_eq!(
        url(&app.outbox[0]),
        update("BRIEF", &format!("when={}", day(1)))
    );
    assert_eq!(
        url(&app.outbox[1]),
        update("BRIEF", &format!("when={}", day(2)))
    );
}

#[test]
fn scheduled_items_change_lists_at_once() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "ss");
    assert!(!shown(&app).contains(&"BRIEF"));
    press(&mut app, "gs");
    assert!(shown(&app).contains(&"BRIEF"));
}

#[test]
fn after_a_while_the_database_has_the_last_word() {
    use std::time::Instant;
    use vithings::edits::{Edits, HOLD};
    use vithings::writes::Change;
    let db = Db::new();
    let base = db.load();
    let (mut edits, now) = (Edits::default(), Instant::now());
    edits.change("BRIEF", Change::Completed(true), now);
    let status = |s: &vithings::model::Snapshot| s.get("BRIEF").unwrap().status;
    assert_eq!(status(&edits.overlay(&base, now).0), Status::Completed);
    assert_eq!(status(&edits.overlay(&base, now + HOLD).0), Status::Open);
}

#[test]
fn dd_moves_to_the_trash() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "dj");
    assert!(app.outbox.is_empty(), "one d does nothing");
    press(&mut app, "dd");
    assert_eq!(app.outbox, [Write::Trash(Kind::Todo, "BRIEF".into())]);
    assert!(!shown(&app).contains(&"BRIEF"));
    assert_eq!(selected(&app), "VENUE");
    app.set_snapshot(db.load()); // Things hasn't done it yet
    assert!(!shown(&app).contains(&"BRIEF"));

    app.write_failed("no".into());
    assert!(shown(&app).contains(&"BRIEF"));
}

#[test]
fn dd_works_on_ticked_items_but_not_in_the_trash() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, " dd");
    assert!(!shown(&app).contains(&"BRIEF"));
    app.outbox.clear();
    press(&mut app, "glhjl"); // the Trash is below the Logbook
    assert_eq!(app.current, Key::Builtin(Builtin::Trash));
    press(&mut app, "dd");
    assert!(app.selected().is_some() && app.outbox.is_empty());
}

#[test]
fn a_deleted_project_takes_its_to_dos_along() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\ndd");
    assert_eq!(
        app.outbox,
        [Write::Trash(Kind::Project, "PROJ-LAUNCH".into())]
    );
    press(&mut app, "gt");
    assert_eq!(shown(&app), ["MILK", "MUM"]);
}

#[test]
fn n_and_o_both_add_a_to_do() {
    let db = Db::new();
    for key in ["n", "o"] {
        let mut app = app(&db);
        press(&mut app, &format!("{key}Tea\n"));
        assert_eq!(only_url(&app), "things:///add?title=Tea&when=today");
    }
}

fn in_sidebar(app: &App, key: &Key) -> bool {
    let rows = app.sidebar_rows();
    rows.iter().flatten().any(|n| app.sources[*n].key == *key)
}

#[test]
fn f_folds_the_area_you_are_in() {
    let db = Db::new();
    let mut app = app(&db);
    let (area, project) = (
        Key::Area("AREA-WORK".into()),
        Key::Project("PROJ-LAUNCH".into()),
    );
    press(&mut app, "f");
    assert!(!app.folds_changed, "Today isn't in an area");
    press(&mut app, "gplaunch\nf");
    assert!(app.folds_changed);
    assert_eq!(app.current, area);
    assert!(!in_sidebar(&app, &project));
    press(&mut app, "hj");
    assert_eq!(app.current, Key::Area("AREA-HOME".into()), "j skips it");
    press(&mut app, "k");
    assert_eq!(app.current, area);

    // Jumping into a folded area shows where you are.
    press(&mut app, "gplaunch\n");
    assert!(in_sidebar(&app, &project));
    press(&mut app, "gt");
    assert!(!in_sidebar(&app, &project));

    app.set_snapshot(db.load());
    assert!(!in_sidebar(&app, &project), "new data keeps it folded");
    press(&mut app, "gpwork\nf");
    assert!(in_sidebar(&app, &project));
}

#[test]
fn folds_survive_a_restart() {
    let folder = std::env::temp_dir().join(format!("vithings-folds-{}", std::process::id()));
    let file = folder.join("folded-areas");
    assert!(state::load_folds(&file).is_empty());
    let db = Db::new();
    let mut first = app(&db);
    press(&mut first, "gpwork\nf");
    state::save_folds(&file, &first.folded).unwrap();
    let mut second = app(&db);
    second.folded = state::load_folds(&file);
    assert_eq!(second.folded, first.folded);
    assert!(!in_sidebar(&second, &Key::Project("PROJ-LAUNCH".into())));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_last_list_opens_after_a_restart() {
    let folder = std::env::temp_dir().join(format!("vithings-page-{}", std::process::id()));
    let file = folder.join("last-page");
    assert_eq!(state::load_page(&file), None);
    let db = Db::new();
    let restart = |page: &Key| {
        state::save_page(&file, page).unwrap();
        let mut app = App::new(Default::default());
        app.loading = true;
        app.start_at(state::load_page(&file).unwrap());
        app.set_snapshot(db.load());
        app
    };
    let mut first = app(&db);
    let pages: Vec<Key> = first.sources.iter().map(|s| s.key.clone()).collect();
    for page in pages.iter().filter(|p| **p != Key::LogCompleted) {
        first.start_at(page.clone());
        let second = restart(page);
        assert_eq!(second.current, *page);
        assert_eq!(
            (&second.label, shown(&second)),
            (&first.label, shown(&first))
        );
    }
    // A search isn't a list to come back to.
    let last = restart(&Key::Search("x".into()));
    assert_eq!(Some(&last.current), pages.iter().rev().nth(1));
    let gone = restart(&Key::Project("GONE".into()));
    assert_eq!(gone.current, Key::Builtin(Builtin::Today));
    assert_eq!(gone.label, "Today");
    std::fs::remove_dir_all(folder).unwrap();
}

fn with_keys(db: &Db, settings: &str) -> App {
    let mut app = app(db);
    app.keys = Keymap::parse(settings).unwrap();
    app
}

#[test]
fn your_own_keys_replace_the_default_ones() {
    let db = Db::new();
    let settings = "# mine\n\nquit = Q\nfold = zz ctrl+f\nnew =\nsearch = f\n";
    let mut app = with_keys(&db, settings);
    press(&mut app, "qon");
    assert!(!app.quit && app.prompt.is_none(), "the old keys are gone");
    press(&mut app, "j");
    assert_eq!(selected(&app), "VENUE", "the rest stays");
    press(&mut app, "gpwork\nzz");
    assert!(app.folds_changed);
    app.folds_changed = false;
    press(&mut app, "^f");
    assert!(app.folds_changed);
    press(&mut app, "f");
    assert!(matches!(app.popup, Some(Popup::Find(_))));
    press(&mut app, "\x1bQ");
    assert!(app.quit);
}

#[test]
fn a_key_you_take_is_gone_from_the_defaults() {
    let db = Db::new();
    // g alone can't work if it also starts sequences.
    let mut app = with_keys(&db, "help = g");
    press(&mut app, "g");
    assert!(app.popup.is_some());
    press(&mut app, "\x1b1");
    assert_eq!(app.current, Key::Builtin(Builtin::Inbox));
    // And the other way round.
    let mut app = with_keys(&db, "done = jj");
    press(&mut app, "j");
    assert_eq!(selected(&app), "BRIEF");
    assert!(!app.pending.is_empty());
}

#[test]
fn mistakes_in_your_keys_are_explained() {
    for (settings, message) in [
        ("fold f", "line 1: write it like 'new = o n'"),
        ("\nflod = f", "line 2: there is no command 'flod'"),
        ("fold = ctl+f", "line 1: there is no key 'ctl+f'"),
        ("fold = ctrl+c", "line 1: ctrl+c always quits"),
        (
            "fold = shift+f",
            "line 1: shift+ only works with keys like up or enter; for letters, write J",
        ),
        ("fold = f\nfold = F", "line 2: 'fold' is already set above"),
        (
            "fold = z\nnew = zz",
            "line 2: 'zz' gets in the way of 'z' for 'fold'",
        ),
    ] {
        assert_eq!(Keymap::parse(settings).err().as_deref(), Some(message));
    }
}

#[test]
fn the_default_keys_dont_clash_and_can_be_used_as_settings() {
    assert!(Keymap::parse(&keys::defaults()).is_ok());
}

#[test]
fn the_log_completed_button_asks_first() {
    let db = Db::new();
    for (answer, open, sent) in [
        ("n", false, false),
        ("\x1b", false, false),
        ("\n", true, false),
        ("y", false, true),
    ] {
        let mut app = app(&db);
        press(&mut app, "hG");
        assert_eq!(app.current, Key::LogCompleted);
        assert!(app.popup.is_none() && app.outbox.is_empty());
        press(&mut app, "\n");
        assert!(app.popup.is_some() && app.outbox.is_empty());
        press(&mut app, answer);
        assert_eq!(app.popup.is_some(), open, "{answer:?}");
        assert_eq!(app.outbox == [Write::LogCompleted], sent, "{answer:?}");
    }
    let mut app = app(&db);
    press(&mut app, "C");
    assert!(app.popup.is_none(), "no key of its own");
}

fn moved(app: &App) -> Vec<(String, bool, String, ListName)> {
    let write = |w: &Write| match w {
        Write::Reorder {
            items,
            before,
            neighbour,
            list,
        } => (
            items[0].1.clone(),
            *before,
            neighbour.1.clone(),
            list.clone(),
        ),
        other => panic!("{other:?}"),
    };
    app.outbox.iter().map(write).collect()
}

#[test]
fn alt_j_and_k_move_an_item_in_today() {
    let db = Db::new();
    let mut app = app(&db);
    let before: Vec<String> = shown(&app).into_iter().map(Into::into).collect();
    let (first, second) = (before[0].clone(), before[1].clone());
    press(&mut app, "~k");
    assert!(app.outbox.is_empty(), "it's at the top already");
    press(&mut app, "~j");
    let today = ListName::Builtin("today");
    let down = (first.clone(), false, second.clone(), today.clone());
    assert_eq!(moved(&app), std::slice::from_ref(&down));
    assert_eq!(shown(&app)[..2], [second.as_str(), first.as_str()]);
    assert_eq!(selected(&app), first, "the cursor goes with it");
    // An older or newer state of the database doesn't undo it.
    app.set_snapshot(db.load());
    assert_eq!(shown(&app)[..2], [second.as_str(), first.as_str()]);
    press(&mut app, "~k");
    assert_eq!(moved(&app), [down, (first, true, second, today)]);
    assert_eq!(shown(&app), before);
}

#[test]
fn today_and_this_evening_dont_mix() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "G~k");
    assert_eq!(selected(&app), "MUM");
    assert!(app.outbox.is_empty());
}

#[test]
fn items_move_in_a_project_but_not_in_the_logbook() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gplaunch\n");
    db.run(
        "UPDATE TMTask SET heading = NULL, project = 'PROJ-LAUNCH' WHERE uuid IN ('BRIEF', 'VENUE')",
        [],
    );
    app.set_snapshot(db.load());
    press(&mut app, "gg~j");
    let list = ListName::Project("PROJ-LAUNCH".into());
    assert_eq!(moved(&app), [("BRIEF".into(), false, "VENUE".into(), list)]);
    assert_eq!(shown(&app)[..2], ["VENUE", "BRIEF"]);
    app.write_failed("no".into());
    assert_eq!(
        shown(&app)[..2],
        ["BRIEF", "VENUE"],
        "a failed move is undone"
    );
    app.outbox.clear();
    press(&mut app, "gl~j");
    assert!(app.outbox.is_empty() && app.toast.is_some());
}

#[test]
fn a_move_is_written_the_way_things_wants_it() {
    let json = writes::reorder(
        &[("to-do", "A1".into()), ("to-do", "A2".into())],
        true,
        &("project", "B2".into()),
        &ListName::Area("C3".into()),
    );
    assert_eq!(
        json,
        r#"{"items":[{"type":"to-do","id":"A1"},{"type":"to-do","id":"A2"}],"position":{"before":{"type":"project","id":"B2"}},"list":{"type":"area","id":"C3"}}"#
    );
}

#[test]
fn a_grouped_today_says_why_it_stops() {
    let db = Db::new();
    db.run("UPDATE TMSettings SET groupTodayByParent = 1", []);
    let mut app = app(&db);
    press(&mut app, "~j");
    assert_eq!(app.outbox.len(), 1, "both are in the same project");
    assert!(app.toast.is_none());
    press(&mut app, "~j");
    assert_eq!(app.outbox.len(), 1);
    assert!(app.toast.as_ref().unwrap().text.contains("grouped"));
}

#[test]
fn shift_and_an_arrow_move_an_item_too() {
    let db = Db::new();
    let mut app = app(&db);
    let first = selected(&app).to_string();
    send(&mut app, KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!((selected(&app), app.outbox.len()), (first.as_str(), 1));
    assert_eq!(shown(&app)[1], first);
    send(&mut app, KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!((shown(&app)[0], app.outbox.len()), (first.as_str(), 2));
    send(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert_ne!(selected(&app), first, "without shift the cursor moves");
    assert_eq!(app.outbox.len(), 2);
}

#[test]
fn projects_move_within_their_area_in_the_sidebar() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, type, title, area, \"index\") VALUES \
         ('PROJ-A', 1, 'Aaa', 'AREA-WORK', 50), ('PROJ-B', 1, 'Bbb', 'AREA-WORK', 51)",
        [],
    );
    let mut app = app(&db);
    let projects = |app: &App| -> Vec<String> {
        let inside = |s: &&vithings::app::Source| s.area.as_deref() == Some("AREA-WORK");
        app.sources
            .iter()
            .filter(inside)
            .map(|s| s.label.clone())
            .collect()
    };
    press(&mut app, "h~j");
    assert!(app.outbox.is_empty(), "Today isn't a project");
    assert_eq!(selected(&app), "BRIEF", "and its to-dos stay put");
    press(&mut app, "gpaaa\nh");
    assert_eq!(projects(&app), ["Launch", "Aaa", "Bbb"]);
    press(&mut app, "~j");
    assert_eq!(projects(&app), ["Launch", "Bbb", "Aaa"]);
    press(&mut app, "~j");
    assert_eq!(app.outbox.len(), 1, "it can't leave its area");
    let area = ListName::Area("AREA-WORK".into());
    assert_eq!(
        moved(&app),
        [("PROJ-A".into(), false, "PROJ-B".into(), area)]
    );
    press(&mut app, "~k~k");
    assert_eq!(projects(&app), ["Aaa", "Launch", "Bbb"]);
    assert_eq!(app.current, Key::Project("PROJ-A".into()));
}

/// Four to-dos in the Inbox: INBOX, then A, B and C.
fn full_inbox() -> Db {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, start, \"index\") VALUES \
         ('A', 'a', 0, 10), ('B', 'b', 0, 11), ('C', 'c', 0, 12)",
        [],
    );
    db
}

#[test]
fn several_items_move_up_and_down_together() {
    let db = full_inbox();
    let mut app = app(&db);
    press(&mut app, "gi");
    assert_eq!(shown(&app), ["INBOX", "A", "B", "C"]);
    press(&mut app, "Vj~j");
    assert_eq!(shown(&app), ["B", "INBOX", "A", "C"]);
    assert_eq!(app.selection(), Some(1..=2), "they stay selected");
    press(&mut app, "~j~j");
    assert_eq!(shown(&app), ["B", "C", "INBOX", "A"]);
    assert_eq!(app.outbox.len(), 2, "the last one had nowhere to go");
    let ids = |w: &Write| match w {
        Write::Reorder { items, .. } => items.iter().map(|i| i.1.clone()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(ids(&app.outbox[0]), ["INBOX", "A"]);
    // Selecting upwards works the same way.
    press(&mut app, "\x1bVk~k");
    assert_eq!(shown(&app), ["B", "INBOX", "A", "C"]);
    app.set_snapshot(db.load());
    assert_eq!(app.selection(), Some(1..=2), "new data keeps the selection");
}

#[test]
fn several_items_go_to_a_project_together() {
    let db = full_inbox();
    let mut app = app(&db);
    press(&mut app, "gijVjmlaunch\n");
    let urls: Vec<&String> = app
        .outbox
        .iter()
        .map(|w| match w {
            Write::Url(url) => url,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(urls.len(), 2);
    assert!(urls[0].contains("id=A&list-id=PROJ-LAUNCH"));
    assert!(urls[1].contains("id=B&list-id=PROJ-LAUNCH"));
    assert_eq!(shown(&app), ["INBOX", "C"]);
    assert!(app.selection().is_none());
}

#[test]
fn several_items_are_cut_and_pasted_together() {
    let db = full_inbox();
    for (keys, expected, undone) in [
        ("jVjdGp", vec!["INBOX", "C", "A", "B"], 2),
        ("jjVkdggP", vec!["A", "B", "INBOX", "C"], 2),
        ("VjdP", vec!["INBOX", "A", "B", "C"], 2),
        ("jVd", vec!["INBOX", "B", "C"], 1),
        ("VGdp", vec!["INBOX", "A", "B", "C"], 2),
        // Undoing the paste gives it back for another one.
        ("jVjdGpuggP", vec!["A", "B", "INBOX", "C"], 2),
    ] {
        let mut app = app(&db);
        press(&mut app, &format!("gi{keys}"));
        assert_eq!(shown(&app), expected, "{keys:?}");
        assert!(app.selection().is_none());
        press(&mut app, &"u".repeat(undone));
        assert_eq!(shown(&app), ["INBOX", "A", "B", "C"], "{keys:?} undone");
    }
    // Into a project, under the heading at the cursor.
    let mut app = app(&db);
    press(&mut app, "gijVjdgplaunch\nGp");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE", "A", "B"]);
    // Copies stay in order too, and leave the originals.
    press(&mut app, "giVjyGp");
    let titles: Vec<&str> = app.items().map(|i| i.title.as_str()).collect();
    assert_eq!(titles.len(), 4);
    assert_eq!(titles[2..], titles[..2]);
    // A heading can't come along.
    let mut app = common::app(&db);
    press(&mut app, "gplaunch\nVGd");
    assert!(app.outbox.is_empty() && app.selection().is_some());
}

#[test]
fn a_selection_never_changes_just_one_item() {
    let db = full_inbox();
    let mut app = app(&db);
    press(&mut app, "giVj");
    for keys in ["e", "c", "st", "D", "i"] {
        press(&mut app, keys);
        assert!(app.outbox.is_empty() && app.prompt.is_none(), "{keys:?}");
    }
    assert!(app.wants_edit.is_none());
    press(&mut app, "\x1b");
    assert!(app.selection().is_none());
    press(&mut app, "V");
    press(&mut app, "gt");
    assert!(app.selection().is_none(), "another list starts afresh");
    press(&mut app, "hV");
    assert!(app.selection().is_none(), "not in the sidebar");
}

#[test]
fn the_cursor_starts_in_the_list() {
    let db = Db::new();
    let mut app = app(&db);
    assert_eq!(app.focus, Focus::List);
    press(&mut app, "j");
    assert_eq!(app.current, Key::Builtin(Builtin::Today));
    assert_eq!(selected(&app), "VENUE");
}

#[test]
fn areas_move_in_the_sidebar_with_their_projects() {
    let db = Db::new();
    let mut app = app(&db);
    let labels = |app: &App| -> Vec<String> {
        let rows = app.sidebar_rows();
        let all = rows.iter().flatten().map(|n| app.sources[*n].label.clone());
        all.skip(8).collect() // the lists and the project without an area
    };
    assert_eq!(labels(&app), ["Work", "Launch", "Home"]);
    press(&mut app, "gpwork\nh~k");
    assert!(app.outbox.is_empty(), "it's the first area");
    press(&mut app, "~j");
    let list = ListName::Builtin("sidebar");
    assert_eq!(
        moved(&app),
        [("AREA-WORK".into(), false, "AREA-HOME".into(), list)]
    );
    assert_eq!(labels(&app), ["Home", "Work", "Launch"]);
    assert_eq!(app.current, Key::Area("AREA-WORK".into()));
    press(&mut app, "~j~k");
    assert_eq!(labels(&app), ["Work", "Launch", "Home"]);
}

#[test]
fn big_o_adds_a_heading_to_a_project() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "O");
    assert!(app.prompt.is_none(), "Today has no headings");
    press(&mut app, "gplaunch\nONext \"big\" steps\n");
    let heading = Write::Heading {
        title: "Next \"big\" steps".into(),
        project: "PROJ-LAUNCH".into(),
    };
    assert_eq!(app.outbox, [heading]);
    assert_eq!(
        writes::new_heading("a \"b\" \\ é", "P1"),
        r#"{"items":[{"type":"heading","attributes":{"title":"a \"b\" \\ é","list-id":"P1"}}]}"#
    );
}

#[test]
fn to_dos_move_on_to_the_next_heading() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', 90)",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "gplaunch\n");
    let groups = |app: &App| -> Vec<Vec<String>> {
        let ids = |g: &vithings::groups::Group| {
            let todos = g.items.iter().filter(|i| i.kind == Kind::Todo);
            todos.map(|i| i.uuid.clone()).collect()
        };
        app.groups.iter().map(ids).collect()
    };
    assert_eq!(groups(&app), [vec!["BRIEF"], vec!["VENUE"], vec![]]);
    press(&mut app, "~k");
    assert!(app.outbox.is_empty(), "nothing is above it");

    press(&mut app, "~j");
    let under = |heading: Option<&str>| Write::Under {
        items: vec![("to-do", "BRIEF".into())],
        heading: heading.map(Into::into),
        project: "PROJ-LAUNCH".into(),
    };
    assert_eq!(app.outbox[0], under(Some("HEAD-PREP")));
    let to_the_top = matches!(&app.outbox[1], Write::Reorder { before: true, neighbour, .. } if neighbour.1 == "VENUE");
    assert!(to_the_top && app.outbox.len() == 2);
    assert_eq!(groups(&app), [vec![], vec!["BRIEF", "VENUE"], vec![]]);
    assert_eq!(selected(&app), "BRIEF");

    app.outbox.clear();
    press(&mut app, "~j~j");
    assert_eq!(app.outbox.len(), 2, "past VENUE, then to the empty one");
    assert_eq!(app.outbox[1], under(Some("HEAD-LAST")));
    assert_eq!(groups(&app), [vec![], vec!["VENUE"], vec!["BRIEF"]]);
    press(&mut app, "~j");
    assert_eq!(app.outbox.len(), 2, "that was the last one");

    app.outbox.clear();
    press(&mut app, "~k~k~k");
    assert_eq!(app.outbox.last(), Some(&under(None)));
    assert_eq!(groups(&app), [vec!["BRIEF"], vec!["VENUE"], vec![]]);
    assert_eq!(
        writes::put_under(&[("to-do", "A1".into())], Some("H1"), "P1"),
        r#"{"items":[{"type":"to-do","id":"A1","operation":"update","attributes":{"heading-id":"H1"}}]}"#
    );
}

#[test]
fn the_cursor_goes_on_headings() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', 90)",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "gplaunch\n");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE", "HEAD-LAST"]);
    assert_eq!(app.open_count(), 2, "headings aren't counted");
    press(&mut app, "j");
    assert_eq!(selected(&app), "HEAD-PREP");
    for keys in [" ", "X", "st", "i", "m", "\n"] {
        press(&mut app, keys);
        assert!(app.outbox.is_empty() && app.prompt.is_none() && app.popup.is_none());
    }

    // It takes its to-dos along.
    press(&mut app, "~j");
    let list = ListName::Project("PROJ-LAUNCH".into());
    assert_eq!(
        moved(&app),
        [("HEAD-PREP".into(), false, "HEAD-LAST".into(), list)]
    );
    assert_eq!(shown(&app), ["BRIEF", "HEAD-LAST", "HEAD-PREP", "VENUE"]);
    assert_eq!(selected(&app), "HEAD-PREP");
    press(&mut app, "~j");
    assert_eq!(app.outbox.len(), 1, "it's the last one");

    app.outbox.clear();
    press(&mut app, "oTea\n");
    assert_eq!(
        only_url(&app),
        "things:///add?title=Tea&list-id=PROJ-LAUNCH&heading-id=HEAD-PREP"
    );
    let added = &shown(&app)[3..];
    assert!(added.len() == 2 && added.contains(&"VENUE"), "{added:?}");
}

#[test]
fn quick_find_goes_to_the_item_in_its_list() {
    let db = Db::new();
    for (typed, list, item) in [
        ("milk", Key::Area("AREA-HOME".into()), "MILK"),
        ("launch venue", Key::Project("PROJ-LAUNCH".into()), "VENUE"), // title and place
        ("bkven", Key::Project("PROJ-LAUNCH".into()), "VENUE"),        // letters left out
        ("prep", Key::Project("PROJ-LAUNCH".into()), "HEAD-PREP"),
        ("errand", Key::Area("AREA-HOME".into()), "MILK"), // a tag
        ("japan", Key::Project("PROJ-DREAM".into()), "DREAM"),
        ("passport", Key::Builtin(Builtin::Upcoming), "LATER"),
        ("inbox idea", Key::Builtin(Builtin::Inbox), "INBOX"),
        ("work", Key::Area("AREA-WORK".into()), "PROJ-LAUNCH"),
        ("logb", Key::Builtin(Builtin::Logbook), "CALLED"),
    ] {
        let mut app = app(&db);
        press(&mut app, &format!("h/{typed}\n"));
        assert_eq!((&app.current, selected(&app)), (&list, item), "{typed}");
        assert!(app.popup.is_none() && app.focus == Focus::List);
        press(&mut app, "^o");
        assert_eq!(app.current, Key::Builtin(Builtin::Today), "{typed}");
    }
}

#[test]
fn quick_find_starts_with_the_lists_and_esc_changes_nothing() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "j/\x1b");
    assert_eq!(selected(&app), "VENUE");
    press(&mut app, "/^n^n^p\n"); // empty: Inbox, Today, …
    assert_eq!(app.current, Key::Builtin(Builtin::Today));
    press(&mut app, "/^p\n");
    assert_eq!(app.current, Key::Builtin(Builtin::Inbox));
    assert!(app.outbox.is_empty());
}

#[test]
fn quick_find_skips_what_is_left_in_finished_projects() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET status = 3 WHERE uuid = 'PROJ-LAUNCH'",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "/prep\n");
    assert_eq!(app.current, Key::Search("prep".into()));
}

#[test]
fn dd_deletes_a_heading_but_keeps_its_to_dos() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gplaunch\njdd");
    assert!(app.popup.is_some() && app.outbox.is_empty());
    press(&mut app, "n");
    assert!(app.popup.is_none() && app.outbox.is_empty());
    press(&mut app, "ddy");
    assert_eq!(app.outbox, [Write::DeleteHeading("HEAD-PREP".into())]);
    assert_eq!(shown(&app), ["BRIEF", "VENUE"]);
    assert_eq!(
        writes::delete_heading("H1"),
        r#"{"items":[{"type":"heading","id":"H1"}]}"#
    );
}

#[test]
fn the_to_dos_of_a_deleted_heading_go_to_the_one_above() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, heading, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', NULL, 90), \
         ('CLEAN', 'Clean up', 0, NULL, 'HEAD-LAST', -9)",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "gplaunch\njjjddy");
    assert_eq!(app.outbox, [Write::DeleteHeading("HEAD-LAST".into())]);
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE", "CLEAN"]);
}

#[test]
fn dd_deletes_an_empty_heading_right_away() {
    let db = Db::new();
    db.run("DELETE FROM TMTask WHERE uuid = 'VENUE'", []);
    let mut app = app(&db);
    press(&mut app, "gplaunch\njdd");
    assert!(app.popup.is_none());
    assert_eq!(app.outbox, [Write::DeleteHeading("HEAD-PREP".into())]);
    assert_eq!(shown(&app), ["BRIEF"]);
}

#[test]
fn f_folds_the_heading_you_are_at() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', 90)",
        [],
    );
    let folded = ["BRIEF", "HEAD-PREP", "HEAD-LAST"];
    let open = ["BRIEF", "HEAD-PREP", "VENUE", "HEAD-LAST"];
    let mut app = app(&db);
    press(&mut app, "gplaunch\njjf"); // on the to-do under it
    assert_eq!(shown(&app), folded);
    assert_eq!(selected(&app), "HEAD-PREP");
    assert!(app.folds_changed && app.outbox.is_empty());
    assert_eq!(app.open_count(), 2, "hidden to-dos still count");
    app.set_snapshot(db.load());
    press(&mut app, "gtgplaunch\n");
    assert_eq!(shown(&app), folded, "it stays folded");
    press(&mut app, "jf");
    assert_eq!(shown(&app), open);
    press(&mut app, "Gf");
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Warning);
    assert!(app.folded.is_empty(), "nothing to fold in an empty one");

    // It unfolds when you go to, add or move something in it.
    press(&mut app, "kf/venue\n");
    assert_eq!((shown(&app), selected(&app)), (open.to_vec(), "VENUE"));
    press(&mut app, "fk~j");
    assert_eq!(selected(&app), "BRIEF");
    assert_eq!(shown(&app)[..3], ["HEAD-PREP", "BRIEF", "VENUE"]);
    press(&mut app, "foTea\n");
    assert_eq!(app.items().count(), 5);

    // From the sidebar it is still the area.
    press(&mut app, "hf");
    assert_eq!(app.current, Key::Area("AREA-WORK".into()));
}

#[test]
fn a_folded_heading_still_moves_with_its_to_dos() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', 90)",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "gplaunch\njf~jdd");
    assert!(app.popup.is_some(), "it isn't empty, so dd asks");
    press(&mut app, "nf");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-LAST", "HEAD-PREP", "VENUE"]);
}

fn restored(app: &App) -> String {
    match &app.outbox[..] {
        [_, Write::Restore { item, attributes }, ..] => writes::restore(item, attributes),
        other => panic!("not restored: {other:?}"),
    }
}

#[test]
fn u_undoes_each_kind_of_change() {
    let db = Db::new();
    let date = |n| day(n).to_string();
    for (keys, attribute) in [
        (" ", r#""completed":false"#.to_string()),
        ("X", r#""canceled":false"#.into()),
        ("i!\n", r#""title":"Write brief""#.into()),
        ("dd", r#""trashed":false"#.into()),
        ("D^u+9\n", format!(r#""deadline":"{}""#, date(2))),
        ("sa", format!(r#""when":"{}""#, date(0))),
        ("tx\n", r#""tags":[]"#.into()),
        ("mhome\n", r#""list-id":"PROJ-LAUNCH""#.into()),
    ] {
        let mut app = app(&db);
        let before = format!("{:?}", app.groups);
        press(&mut app, keys);
        assert_ne!(format!("{:?}", app.groups), before, "{keys}");
        press(&mut app, "u");
        let expected = format!(
            r#"{{"items":[{{"type":"to-do","id":"BRIEF","operation":"update","attributes":{{{attribute}}}}}]}}"#
        );
        assert_eq!(restored(&app), expected);
        assert_eq!(selected(&app), "BRIEF", "{keys}");
        assert_eq!(app.items().next().unwrap().title, "Write brief");
        assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"], "{keys}");
        let sent = app.outbox.len();
        press(&mut app, "u");
        assert_eq!(app.outbox.len(), sent, "nothing is left to undo");
    }
}

#[test]
fn undo_remembers_reminders_headings_and_the_inbox() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET reminderTime = ? WHERE uuid = 'MUM'",
        [(18 << 26) | (30 << 20)],
    );
    let mut app = app(&db);
    press(&mut app, "Gssu");
    assert!(restored(&app).contains(r#""when":"evening@18:30""#));
    app.outbox.clear();
    press(&mut app, "ggjmhome\nu"); // filed under a heading
    assert!(restored(&app).contains(r#""heading-id":"HEAD-PREP""#));
    app.outbox.clear();
    press(&mut app, "gistu");
    assert_eq!(app.outbox[1], Write::ToInbox("INBOX".into()));
    assert_eq!(shown(&app), ["INBOX"]);
}

#[test]
fn u_takes_back_moves_one_by_one() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "~j~juu");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);
    let sent = moved(&app);
    let list = || ListName::Builtin("today");
    assert_eq!(sent[2], ("BRIEF".into(), true, "MILK".into(), list()));
    assert_eq!(sent[3], ("BRIEF".into(), true, "VENUE".into(), list()));

    app.outbox.clear();
    press(&mut app, "gplaunch\n~j"); // under the heading, and back
    assert_eq!(shown(&app), ["HEAD-PREP", "BRIEF", "VENUE"]);
    press(&mut app, "u");
    assert_eq!(shown(&app), ["BRIEF", "HEAD-PREP", "VENUE"]);
    assert!(matches!(&app.outbox[2], Write::Under { heading: None, .. }));
}

#[test]
fn undoing_a_move_of_several_restores_all_of_them() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "Vjmhome\n");
    app.outbox.clear();
    press(&mut app, "u");
    let count = |app: &App| {
        let restore = |w: &&Write| matches!(w, Write::Restore { .. });
        app.outbox.iter().filter(restore).count()
    };
    assert_eq!(count(&app), 2);
    assert_eq!(selected(&app), "BRIEF");
    press(&mut app, "u");
    assert_eq!(count(&app), 2, "it was one change");
}

#[test]
fn undoing_a_new_to_do_waits_for_its_id() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "oBuy milk\n"); // there is one with this name already
    app.outbox.clear();
    press(&mut app, "u");
    assert!(app.outbox.is_empty());
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Warning);
    db.run(
        "INSERT INTO TMTask (uuid, title, startDate, creationDate) VALUES ('NEW', 'Buy milk', ?, ?)",
        [packed(0) as f64, common::hours_ago(0) + 1.0],
    );
    app.set_snapshot(db.load());
    press(&mut app, "u");
    assert_eq!(app.outbox, [Write::Trash(Kind::Todo, "NEW".into())]);
    assert!(!shown(&app).contains(&"NEW") && shown(&app).contains(&"MILK"));
}

#[test]
fn undo_brings_back_a_heading_with_its_to_dos() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gplaunch\njddyu");
    let Write::RestoreHeading {
        title,
        project,
        todos,
    } = &app.outbox[1]
    else {
        panic!("{:?}", app.outbox);
    };
    assert_eq!(app.outbox.len(), 2, "no heading was above it");
    assert_eq!(
        writes::restore_heading(title, project, todos),
        concat!(
            r#"{"items":[{"type":"heading","id":"again","attributes":{"title":"Prep","list-id":"PROJ-LAUNCH"}},"#,
            r#"{"type":"to-do","id":"VENUE","operation":"update","attributes":{"heading-id":"again"}}]}"#
        )
    );
    assert_eq!(
        writes::to_top(&[("heading", "H1".into())], "P1"),
        r#"{"items":[{"type":"heading","id":"H1"}],"position":"top","list":{"type":"project","id":"P1"}}"#
    );
}

#[test]
fn ctrl_r_does_again_what_u_took_back() {
    let db = Db::new();
    for keys in [
        " ",
        "X",
        "i!\n",
        "dd",
        "Vjd",
        "D^u+9\n",
        "sa",
        "tx\n",
        "mhome\n",
        "Vjmhome\n",
        "~j",
        "~j~j",
        "gplaunch\n~j",           // under the heading
        "gplaunch\nddjp",         // the same, pasted
        "gplaunch\nVjjdgpwork\n", // a heading is in the way, so nothing
        "gpwork\nh~j",            // an area
        "jyyp",
        "yyjp ",
    ] {
        let mut app = app(&db);
        let look = |app: &App| {
            // The time it was done is a new one, and only the order counts.
            let row = |i: &vithings::model::Item| {
                let mut i = i.clone();
                (i.stopped, i.index, i.today_index) = (None, 0, 0);
                format!("{i:?}")
            };
            let labels: Vec<_> = app.sources.iter().map(|s| s.label.clone()).collect();
            (app.items().map(row).collect::<Vec<_>>(), labels)
        };
        press(&mut app, keys);
        let after = look(&app);
        let count = {
            // Takes back all there is.
            let mut count = 0;
            loop {
                press(&mut app, "u");
                if app.toast.as_ref().unwrap().text == "Nothing to undo" {
                    break count;
                }
                count += 1;
            }
        };
        let before = look(&app);
        for _ in 0..2 {
            press(&mut app, &"^r".repeat(count));
            assert_eq!(look(&app), after, "{keys:?} done again");
            let sent = app.outbox.len();
            press(&mut app, "^r");
            assert_eq!(app.outbox.len(), sent, "{keys:?}: nothing is left");
            press(&mut app, &"u".repeat(count));
            assert_eq!(look(&app), before, "{keys:?} undone again");
        }
    }
}

#[test]
fn doing_again_sends_the_same_change() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "sd2030-01-02@10:00\nu");
    let first = app.outbox[0].clone();
    app.outbox.clear();
    press(&mut app, "^r");
    assert_eq!(app.outbox, [first], "with the reminder");
    // `.` does the change again, not the redo.
    press(&mut app, "gg.");
    assert!(url(&app.outbox[1]).contains("id=VENUE&when=2030-01-02"));

    // After another change there is nothing to do again.
    press(&mut app, "u ");
    let sent = app.outbox.len();
    press(&mut app, "^r");
    assert_eq!(app.outbox.len(), sent);

    // What was deleted again can be pasted.
    let mut app = common::app(&db);
    press(&mut app, "Vjdu^rgip");
    assert_eq!(shown(&app), ["INBOX", "BRIEF", "VENUE"]);

    let mut app = common::app(&db);
    press(&mut app, "~ju");
    app.outbox.clear();
    press(&mut app, "^r");
    let list = ListName::Builtin("today");
    assert_eq!(moved(&app), [("BRIEF".into(), false, "VENUE".into(), list)]);
}

#[test]
fn a_new_to_do_comes_back_out_of_the_trash() {
    let db = Db::new();
    let mut app = app(&db);
    let add = |uuid: &str, ago: f64| {
        db.run(
            "INSERT INTO TMTask (uuid, title, startDate, creationDate) VALUES (?, 'Tea', ?, ?)",
            rusqlite::params![uuid, packed(0), common::hours_ago(0) + ago],
        );
    };
    // Two with the same name.
    press(&mut app, "oTea\n");
    add("NEW1", 1.0);
    app.set_snapshot(db.load());
    press(&mut app, "oTea\n");
    add("NEW2", 2.0);
    app.set_snapshot(db.load());
    press(&mut app, "uu");
    app.outbox.clear();
    press(&mut app, "^r^r");
    let back: Vec<_> = app
        .outbox
        .iter()
        .filter(|w| matches!(w, Write::Restore { .. }))
        .collect();
    let expected = |uuid: &str| Write::Restore {
        item: ("to-do", uuid.into()),
        attributes: vec![("trashed", false.into())],
    };
    assert_eq!(back, [&expected("NEW1"), &expected("NEW2")]);
    assert!(shown(&app).contains(&"NEW1") && shown(&app).contains(&"NEW2"));
}

#[test]
fn headings_can_be_added_and_deleted_again() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gplaunch\nOTea\n");
    let add = app.outbox[0].clone();
    assert!(matches!(&add, Write::Heading { title, .. } if title == "Tea"));
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, creationDate, \"index\") \
         VALUES ('TEA', 'Tea', 2, 'PROJ-LAUNCH', ?, -1)",
        [common::hours_ago(0)],
    );
    app.set_snapshot(db.load());
    press(&mut app, "u^r");
    assert_eq!(app.outbox[1..], [Write::DeleteHeading("TEA".into()), add]);

    let mut app = common::app(&db);
    press(&mut app, "gplaunch\nGkdd"); // Prep has a to-do
    assert!(app.popup.is_some());
    press(&mut app, "yu");
    app.outbox.clear();
    press(&mut app, "^r");
    assert!(app.outbox.is_empty(), "Things hasn't made it again yet");
    db.run(
        "UPDATE TMTask SET heading = 'PREP2' WHERE heading = 'HEAD-PREP'",
        [],
    );
    db.run(
        "UPDATE TMTask SET uuid = 'PREP2' WHERE uuid = 'HEAD-PREP'",
        [],
    );
    app.set_snapshot(db.load());
    press(&mut app, "^r");
    assert_eq!(app.outbox, [Write::DeleteHeading("PREP2".into())]);
    press(&mut app, "u");
    assert!(matches!(app.outbox[1], Write::RestoreHeading { .. }));
}

#[test]
fn braces_jump_between_headings() {
    let db = Db::new();
    let mut app = app(&db);
    for (keys, expected) in [
        ("gplaunch\n", "BRIEF"),
        ("}", "HEAD-PREP"),
        ("}", "VENUE"), // no more headings: the end
        ("{", "HEAD-PREP"),
        ("{", "BRIEF"),
        ("{", "BRIEF"),
        ("gt}", "MUM"), // This Evening
        ("{", "BRIEF"),
    ] {
        press(&mut app, keys);
        assert_eq!(selected(&app), expected, "{keys}");
    }
    assert!(app.outbox.is_empty());
}

#[test]
fn several_can_be_done_canceled_and_tagged() {
    let db = Db::new();
    for (keys, change) in [("Vj ", "completed=true"), ("VjX", "canceled=true")] {
        let mut app = app(&db);
        press(&mut app, keys);
        assert_eq!(app.outbox.len(), 2, "{keys}");
        assert_eq!(url(&app.outbox[0]), update("BRIEF", change));
        assert_eq!(url(&app.outbox[1]), update("VENUE", change));
        assert!(app.selection().is_none());
        let open = |app: &App| app.items().filter(|i| i.status == Status::Open).count();
        assert_eq!(open(&app), 2);
        press(&mut app, "u");
        assert_eq!(open(&app), 4, "{keys}: it was one change");
        press(&mut app, "^r");
        assert_eq!(open(&app), 2);
    }
    // What is done already stays done, unless all of it is.
    let mut app = app(&db);
    press(&mut app, " ggVj ");
    assert_eq!(app.outbox.len(), 2);
    press(&mut app, "ggVj ");
    let sent: Vec<&str> = app.outbox[2..].iter().map(url).collect();
    let reopened = |uuid| update(uuid, "completed=false");
    assert_eq!(sent, [reopened("BRIEF"), reopened("VENUE")]);

    // Tags are added to what each has, and nothing else gets them with a dot.
    let mut app = common::app(&db);
    press(&mut app, "jVjtchores, errand\n");
    let tags = |app: &App, uuid: &str| app.snapshot.get(uuid).unwrap().tags.clone();
    assert_eq!(tags(&app, "VENUE"), ["chores", "errand"]);
    assert_eq!(tags(&app, "MILK"), ["errand", "chores"]);
    press(&mut app, "G.");
    assert_eq!(app.outbox.len(), 2);
    press(&mut app, "u");
    assert!(tags(&app, "VENUE").is_empty());
    let sent = app.outbox.len();
    press(&mut app, "ggVjt\n");
    assert_eq!(app.outbox.len(), sent, "no tags to add");

    // All or none: the second one repeats.
    let mut app = common::app(&db);
    press(&mut app, "gu");
    assert!(shown(&app).contains(&"BINS") && shown(&app).contains(&"LATER"));
    press(&mut app, "VG ");
    assert!(app.outbox.is_empty());
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Error);
}

#[test]
fn tags_can_be_typed_in_a_title() {
    let db = Db::new();
    db.run("INSERT INTO TMTag VALUES ('T3', 'errand for mum', 3)", []);
    for (typed, title, tags) in [
        ("Tea #errand", "Tea", "errand"),
        ("Tea #ERRAND  now #chores", "Tea now", "errand,chores"),
        ("#errand for mum Tea", "Tea", "errand for mum"),
        ("Tea #errand #errand", "Tea", "errand"),
        ("Fix #42", "Fix #42", ""),
        ("Tea #errands", "Tea #errands", ""),
        ("C#errand", "C#errand", ""),
        ("#errand", "#errand", ""),
        ("#", "#", ""),
    ] {
        let split = db.load().split_tags(typed);
        assert_eq!(
            (split.0.as_str(), split.1.join(",").as_str()),
            (title, tags),
            "{typed}"
        );
    }
    let mut app = app(&db);
    press(&mut app, "oTea #errand\n");
    let new = url(&app.outbox[0]);
    assert!(
        new.starts_with("things:///add?title=Tea&tags=errand&"),
        "{new}"
    );
    let shown = app.items().find(|i| i.title == "Tea").unwrap();
    assert_eq!(shown.tags, ["errand"]);

    // Renaming adds it to the ones there are. Both are undone at once.
    let mut app = common::app(&db);
    press(&mut app, "jji now #errand for mum\n");
    let milk = |app: &App| app.snapshot.get("MILK").unwrap().clone();
    assert_eq!(milk(&app).title, "Buy milk now");
    assert_eq!(milk(&app).tags, ["errand", "chores", "errand for mum"]);
    press(&mut app, "u");
    assert_eq!(milk(&app).title, "Buy milk");
    assert_eq!(milk(&app).tags, ["errand", "chores"]);

    let mut app = common::app(&db);
    press(&mut app, "gpwork\nhnBig #errand\n");
    assert_eq!(
        only_url(&app),
        "things:///add-project?title=Big&tags=errand&area-id=AREA-WORK"
    );
}

#[test]
fn notes_and_checklists_are_changed_in_your_editor() {
    let db = Db::new();
    db.run("UPDATE TMTask SET notes = 'old' WHERE uuid = 'BRIEF'", []);
    let mut app = app(&db);
    let brief = |app: &App| app.snapshot.get("BRIEF").unwrap().clone();
    let sent = |app: &App| match app.outbox.last() {
        Some(write @ Write::Restore { item, attributes }) => {
            assert!(write.from_editor());
            writes::restore(item, attributes)
        }
        other => panic!("{other:?}"),
    };
    press(&mut app, "e");
    let edit = app.wants_edit.take().unwrap();
    assert_eq!(edit.text, "old");
    assert!(app.edited(edit, "new\n\"line\"".into()));
    assert_eq!(brief(&app).notes, "new\n\"line\"");
    assert!(sent(&app).ends_with(r#""attributes":{"notes":"new\u000a\"line\""}}]}"#));
    press(&mut app, "u");
    assert_eq!(brief(&app).notes, "old");
    assert!(sent(&app).ends_with(r#"{"notes":"old"}}]}"#));
    press(&mut app, "^r");
    assert_eq!(brief(&app).notes, "new\n\"line\"");

    press(&mut app, "c");
    let edit = app.wants_edit.take().unwrap();
    assert_eq!(edit.text, "- [x] Outline\n- [ ] Draft");
    assert!(app.edited(edit, "- [x] Outline\n- [-] Draft\nSend it".into()));
    assert_eq!(brief(&app).checklist.len(), 3);
    let sent = sent(&app);
    for part in [
        r#"{"title":"Outline","completed":true}"#,
        r#"{"title":"Draft","completed":false,"canceled":true}"#,
        r#"{"title":"Send it","completed":false}"#,
    ] {
        assert!(sent.contains(part), "{sent}");
    }
    press(&mut app, "u");
    assert_eq!(brief(&app).checklist.len(), 2);

    // Without a change, nothing is sent.
    let sent = app.outbox.len();
    for key in ["e", "c", "jc"] {
        press(&mut app, key);
        let edit = app.wants_edit.take().unwrap();
        let text = edit.text.clone();
        assert!(!app.edited(edit, text), "{key}");
    }
    press(&mut app, "gplaunch\nje");
    assert!(app.wants_edit.is_none(), "headings have no notes");
    press(&mut app, "gpwork\nc");
    assert!(app.wants_edit.is_none(), "projects have no checklist");
    assert_eq!(app.outbox.len(), sent);

    let keys = Keymap::parse("editor = code --wait").unwrap();
    assert_eq!(keys.editor.as_deref(), Some("code --wait"));
    assert!(Keymap::parse("editor =").unwrap().editor.is_none());
}

#[test]
fn dot_repeats_the_last_change_on_the_current_item() {
    let db = Db::new();
    let trash = |uuid: &str| Write::Trash(Kind::Todo, uuid.into());
    let mut app = app(&db);
    press(&mut app, ".");
    assert!(app.outbox.is_empty(), "nothing to repeat yet");
    press(&mut app, "ddj."); // moving around doesn't count
    assert_eq!(app.outbox, [trash("BRIEF"), trash("MILK")]);
    press(&mut app, "uu");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);

    for (keys, change) in [
        ("sd2030-01-02\nj.", "when=2030-01-02"),
        ("txx\nj.", "tags=xx"),
        ("mhome\nj.", "list-id=AREA-HOME"),
        ("ssj.", "when=someday"),
        (" j.", "completed=true"),
    ] {
        let mut app = common::app(&db);
        press(&mut app, keys);
        assert_eq!(app.outbox.len(), 2, "{keys}");
        assert!(app.prompt.is_none() && app.popup.is_none());
        for write in &app.outbox {
            assert!(url(write).contains(change), "{}", url(write));
        }
        assert!(!url(&app.outbox[1]).contains("BRIEF"));
    }
}

#[test]
fn dot_doesnt_repeat_what_came_before_a_new_name() {
    let db = Db::new();
    for keys in ["ddi!\n.", "ddoTea\n."] {
        let mut app = app(&db);
        press(&mut app, keys);
        assert_eq!(app.outbox.len(), 2, "{keys}");
    }
}

#[test]
fn dd_and_p_move_a_to_do_within_a_list() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "p");
    assert!(app.outbox.is_empty(), "nothing was deleted yet");
    press(&mut app, "ddjp");
    assert_eq!(shown(&app), ["VENUE", "MILK", "BRIEF", "MUM"]);
    assert_eq!(selected(&app), "BRIEF");
    let Write::Restore { item, attributes } = &app.outbox[1] else {
        panic!("{:?}", app.outbox);
    };
    assert!(writes::restore(item, attributes).contains(r#"{"trashed":false}"#));
    assert_eq!(app.outbox.len(), 3, "it was in Today already");
    let sent = app.outbox.len();
    press(&mut app, "p");
    assert_eq!(app.outbox.len(), sent, "it is pasted once");

    press(&mut app, "ddggP");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);
}

#[test]
fn p_puts_the_deleted_to_do_in_the_list_you_are_in() {
    let db = Db::new();
    for (go, attribute) in [
        ("gplaunch\n", r#""list-id":"PROJ-LAUNCH""#), // on BRIEF, above the headings
        ("gplaunch\nj", r#""heading-id":"HEAD-PREP""#),
        ("gplaunch\njf", r#""heading-id":"HEAD-PREP""#), // folded
        ("gpwork\n", r#""list-id":"AREA-WORK""#),
        ("gs", r#""when":"someday""#),
        ("gtG", r#""when":"evening""#),
    ] {
        let mut app = app(&db);
        press(&mut app, &format!("jjdd{go}p"));
        let mut place = app.outbox.iter().filter_map(|w| match w {
            Write::Restore { item, attributes } => Some(writes::restore(item, attributes)),
            _ => None,
        });
        assert!(place.next_back().unwrap().contains(attribute), "{go}");
        assert_eq!(selected(&app), "MILK", "{go}");

        // Back to the Trash, then back to where it came from.
        press(&mut app, "u");
        assert_eq!(
            app.outbox.last(),
            Some(&Write::Trash(Kind::Todo, "MILK".into()))
        );
        assert!(!shown(&app).contains(&"MILK"));
        press(&mut app, "ugt");
        assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"], "{go}");
    }
    let mut app = app(&db);
    press(&mut app, "jjddgip");
    assert_eq!(app.outbox[2], Write::ToInbox("MILK".into()));
    assert!(shown(&app).contains(&"MILK"));
    press(&mut app, "ddglp");
    assert_eq!(app.toast.as_ref().unwrap().level, Level::Warning);
    press(&mut app, "gtp");
    assert!(
        shown(&app).contains(&"MILK"),
        "it can still be pasted elsewhere"
    );
}

fn copies(app: &App) -> Vec<String> {
    let copy = |w: &Write| match w {
        Write::Copy { id, attributes } => Some(writes::copy_of(id, attributes)),
        _ => None,
    };
    app.outbox.iter().filter_map(copy).collect()
}

#[test]
fn yy_only_copies_and_p_pastes_as_often_as_you_like() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "yy");
    assert!(app.outbox.is_empty(), "nothing changes yet");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);

    press(&mut app, "jpp");
    assert_eq!(
        shown(&app),
        ["BRIEF", "VENUE", "copy:1", "copy:2", "MILK", "MUM"]
    );
    assert_eq!(selected(&app), "copy:2");
    let today = day(0);
    let deadline = day(2);
    assert_eq!(
        copies(&app)[0],
        format!(
            concat!(
                r#"{{"items":[{{"type":"to-do","id":"copy:1","operation":"create","attributes":{{"#,
                r#""title":"Write brief","notes":"","tags":[],"checklist-items":["#,
                r#"{{"type":"checklist-item","attributes":{{"title":"Outline","completed":true}}}},"#,
                r#"{{"type":"checklist-item","attributes":{{"title":"Draft","completed":false}}}}],"#,
                r#""deadline":"{}","when":"{}","list-id":"PROJ-LAUNCH"}}}}]}}"#
            ),
            deadline, today
        )
    );
    let place = &app.outbox[3];
    let Write::Reorder {
        items, neighbour, ..
    } = place
    else {
        panic!("{place:?}");
    };
    assert_eq!(items[0].1, "copy:2");
    assert_eq!(neighbour.1, "copy:1");
    let known = [("copy:1", "REAL1"), ("copy:2", "REAL2")];
    let known = known.map(|(id, real)| (id.to_string(), real.to_string()));
    let resolved = writes::resolve(place, &known.into());
    assert!(matches!(resolved, Write::Reorder { items, neighbour, .. }
        if items[0].1 == "REAL2" && neighbour.1 == "REAL1"));

    press(&mut app, "u");
    assert_eq!(
        app.outbox.last(),
        Some(&Write::Trash(Kind::Todo, "copy:2".into()))
    );
    press(&mut app, "u");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);
}

#[test]
fn pasted_copies_stay_in_place_when_things_has_saved_them() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "yyPp");
    assert_eq!(shown(&app)[..3], ["copy:1", "copy:2", "BRIEF"]);
    // They arrive one by one, at the end, before Things has moved them.
    for (uuid, expected) in [("R1", ["R1", "copy:2"]), ("R2", ["R1", "R2"])] {
        db.run(
            "INSERT INTO TMTask (uuid, title, startDate, todayIndex, creationDate) \
             VALUES (?, 'Write brief', ?, 99, ?)",
            rusqlite::params![uuid, packed(0), common::hours_ago(0) + 1.0],
        );
        app.set_snapshot(db.load());
        assert_eq!(shown(&app)[..2], expected);
        assert_eq!(selected(&app), expected[1]);
    }
    press(&mut app, "uu");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);
}

#[test]
fn a_copy_goes_where_you_paste_it() {
    let db = Db::new();
    for (go, attributes) in [
        (
            "gplaunch\nj",
            r#""when":"anytime","heading-id":"HEAD-PREP""#,
        ),
        ("gpwork\n", r#""list-id":"AREA-WORK""#),
        ("gs", r#""when":"someday","list-id":"""#),
    ] {
        let mut app = app(&db);
        // Done long ago, but the copy is still to do.
        press(&mut app, &format!("glGyy{go}p"));
        assert!(copies(&app)[0].contains(attributes), "{}", copies(&app)[0]);
        assert_eq!(app.selected().unwrap().status, Status::Open);
        assert_eq!(selected(&app), "copy:1", "{go}");
    }
    let mut app = app(&db);
    press(&mut app, "yygip");
    assert!(!copies(&app)[0].contains("when") && !copies(&app)[0].contains("list-id"));
    assert!(shown(&app).contains(&"copy:1"));
    // Deleting takes the place of what was copied, but undoing that doesn't matter.
    press(&mut app, "gtddjyyup");
    assert!(copies(&app)[1].contains("Buy milk"));
}

#[test]
fn a_copied_project_is_left_to_things() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\nyy");
    assert!(app.outbox.is_empty());
    press(&mut app, "p");
    assert!(only_url(&app).starts_with("things:///update-project?id=PROJ-LAUNCH&duplicate=true"));
}

#[test]
fn a_copy_never_jumps_to_the_top() {
    let db = Db::new();
    // Below a done to-do.
    let mut app = app(&db);
    press(&mut app, "yyjj p");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "copy:1", "MUM"]);
    let after = |app: &App| match app.outbox.last() {
        Some(Write::Reorder {
            before: false,
            neighbour,
            ..
        }) => neighbour.1.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(after(&app), "MILK");

    // Things keeps projects together, so it goes below the last of its own.
    db.run("UPDATE TMSettings SET groupTodayByParent = 1", []);
    let mut app = common::app(&db);
    let shown = |app: &App| app.items().map(|i| i.uuid.clone()).collect::<Vec<_>>();
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "MILK", "MUM"]);
    press(&mut app, "yyjjp");
    assert_eq!(shown(&app), ["BRIEF", "VENUE", "copy:1", "MILK", "MUM"]);
    assert_eq!(after(&app), "VENUE");
}

#[test]
fn ctrl_h_and_l_jump_between_the_columns() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\n");
    let area = app.current.clone();
    for (key, focus) in [
        ("^h", Focus::Sidebar),
        ("^h", Focus::Sidebar),
        ("^l", Focus::List),
        ("^l", Focus::List), // `l` would open the project here
    ] {
        press(&mut app, key);
        assert_eq!(app.focus, focus);
        assert_eq!(app.current, area);
    }
}

#[test]
fn n_on_an_area_in_the_sidebar_adds_a_project() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\nhfnBig & new\n");
    assert_eq!(
        only_url(&app),
        "things:///add-project?title=Big%20%26%20new&area-id=AREA-WORK"
    );
    assert!(app.folded.is_empty(), "so that you can see it");
    db.run(
        "INSERT INTO TMTask (uuid, title, type, area, creationDate) \
         VALUES ('BIG', 'Big & new', 1, 'AREA-WORK', ?)",
        [common::hours_ago(0)],
    );
    app.set_snapshot(db.load());
    assert!(app.sources.iter().any(|s| s.label == "Big & new"));
    press(&mut app, "u");
    let trash = Write::Trash(Kind::Project, "BIG".into());
    assert_eq!(app.outbox.last(), Some(&trash));

    // In the list, it is a to-do as before.
    let mut app = common::app(&db);
    press(&mut app, "gpwork\nnTea\n");
    assert!(only_url(&app).starts_with("things:///add?title=Tea"));
}

#[test]
fn vim_keys_edit_text() {
    let db = Db::new();
    // Renames "Write brief"; `|` is the cursor.
    for (keys, expected) in [
        ("!", "Write brief!|"),
        ("\x1b", "Write brie|f"),
        ("\x1bhh", "Write br|ief"),
        ("\x1b0", "|Write brief"),
        ("\x1b0w", "Write |brief"),
        ("\x1b0ww", "Write brie|f"),
        ("\x1b0e", "Writ|e brief"),
        ("\x1b0ee", "Write brie|f"),
        ("\x1bb", "Write |brief"),
        ("\x1bbb", "|Write brief"),
        ("\x1bbbb", "|Write brief"),
        ("\x1b0$", "Write brie|f"),
        ("\x1bx", "Write bri|e"),
        ("\x1b0dw", "|brief"),
        ("\x1b0cwRead", "Read| brief"),
        ("\x1b0de", "| brief"),
        ("\x1bciwmail", "Write mail|"),
        ("\x1b0llciwRead", "Read| brief"),
        ("\x1b0lldiw", "| brief"),
        ("\x1b0ellciw\u{fc}", "Write \u{fc}|"),
        ("\x1b0eldiw", "Write|brief"), // the space
        ("\x1bddciwTea", "Tea|"),
        ("\x1b0diwu", "|Write brief"),
        ("\x1b0di\x1bw", "Write |brief"),
        ("\x1b0dizw", "Write |brief"),
        ("\x1bdb", "Write |f"),
        ("\x1bbD", "Write| "),
        ("\x1bbCmail", "Write mail|"),
        ("\x1bdd", "|"),
        ("\x1bddx", "|"),
        ("\x1bccTea", "Tea|"),
        ("\x1b0iRe", "Re|Write brief"),
        ("\x1b0aa", "Wa|rite brief"),
        ("\x1bbIRe", "Re|Write brief"),
        ("\x1b0i  \x1bA!\x1bIRe", "  Re|Write brief!"),
        ("\x1b0cbx", "|rite brief"),
        ("\x1b0A!", "Write brief!|"),
        ("\x1b0d\x1bw", "Write |brief"), // esc drops the d
        ("\x1b0dzw", "Write |brief"),
        ("\x1b0dwu", "|Write brief"),
        ("\x1bxxuu", "Write brie|f"),
        ("\x1bxxuuuu", "Write brie|f"),
        (" now\x1bu", "Write brie|f"),
        ("\x1bccTea\x1bu", "Write brie|f"),
        ("s 2/3, \u{fc}b\x1bbb", "Write briefs 2/3|, \u{fc}b"),
        ("\x1b^a^kq", "Write brie|f"),
    ] {
        let mut app = with_keys(&db, "vim-typing = on");
        press(&mut app, &format!("i{keys}"));
        let field = &app.prompt.as_ref().expect(keys).field;
        let mut shown = field.text.clone();
        shown.insert(field.before_cursor().len(), '|');
        assert_eq!(shown, expected, "{keys:?}");
    }

    let text = r#"Buy "a (b [c]) d" now, ok"#;
    for (keys, expected) in [
        ("0sM", r#"M|uy "a (b [c]) d" now, ok"#),
        ("STea", "Tea|"),
        ("0rM", r#"|Muy "a (b [c]) d" now, ok"#),
        ("r!", r#"Buy "a (b [c]) d" now, o|!"#),
        ("0r\x1bx", r#"|uy "a (b [c]) d" now, ok"#), // esc drops the r
        ("X", r#"Buy "a (b [c]) d" now, |k"#),
        ("0X", r#"|Buy "a (b [c]) d" now, ok"#),
        ("0f(", r#"Buy "a |(b [c]) d" now, ok"#),
        ("0t(", r#"Buy "a| (b [c]) d" now, ok"#),
        ("F(", r#"Buy "a |(b [c]) d" now, ok"#),
        ("T(", r#"Buy "a (|b [c]) d" now, ok"#),
        ("0fz", r#"|Buy "a (b [c]) d" now, ok"#),
        ("0f ;", r#"Buy "a| (b [c]) d" now, ok"#),
        ("0f ;;,", r#"Buy "a| (b [c]) d" now, ok"#),
        ("0t ;", r#"Buy "|a (b [c]) d" now, ok"#),
        ("F ;", r#"Buy "a (b [c]) d"| now, ok"#),
        ("T ;", r#"Buy "a (b [c]) d" |now, ok"#),
        ("0dt(", r#"|(b [c]) d" now, ok"#),
        ("0df(", r#"|b [c]) d" now, ok"#),
        ("0cf\"My ", r#"My |a (b [c]) d" now, ok"#),
        ("dF,", r#"Buy "a (b [c]) d" now|k"#),
        ("0f d;", r#"Buy|(b [c]) d" now, ok"#),
        ("0daw", r#"|"a (b [c]) d" now, ok"#),
        ("daw", r#"Buy "a (b [c]) d" now|,"#),
        ("0cawSell", r#"Sell|"a (b [c]) d" now, ok"#),
        ("0ci\"x", r#"Buy "x|" now, ok"#), // jumps ahead to the quotes
        ("0fcci\"x", r#"Buy "x|" now, ok"#),
        ("0da\"", r#"Buy |now, ok"#),
        ("ci\"", r#"Buy "a (b [c]) d" now, o|k"#), // none here
        ("0fcci(x", r#"Buy "a (x|) d" now, ok"#),
        ("0fcci[x", r#"Buy "a (b [x|]) d" now, ok"#),
        ("0fcdab", r#"Buy "a | d" now, ok"#),
        ("0f)di(", r#"Buy "a (|) d" now, ok"#),
        ("0ci(x", r#"Buy "a (x|) d" now, ok"#), // and to brackets
        ("0f(dib", r#"Buy "a (|) d" now, ok"#),
        ("0f]lci)x", r#"Buy "a (x|) d" now, ok"#),
        ("0fddi(", r#"Buy "a (b [c]) |d" now, ok"#),
        ("0dwdwuu^r", r#"|"a (b [c]) d" now, ok"#),
        ("0dwu^r^r", r#"|"a (b [c]) d" now, ok"#),
        ("0dwuxu^r^r", r#"|uy "a (b [c]) d" now, ok"#),
        // Numbers
        ("02w", r#"Buy "|a (b [c]) d" now, ok"#),
        ("0100w", r#"Buy "a (b [c]) d" now, o|k"#),
        ("010l", r#"Buy "a (b |[c]) d" now, ok"#),
        ("2b", r#"Buy "a (b [c]) d" now|, ok"#),
        ("99999999999999999999b", r#"|Buy "a (b [c]) d" now, ok"#),
        ("02e", r#"Buy |"a (b [c]) d" now, ok"#),
        ("03dw", r#"|(b [c]) d" now, ok"#),
        ("0d3w", r#"|(b [c]) d" now, ok"#),
        ("02d2wu", r#"|Buy "a (b [c]) d" now, ok"#),
        ("02d2w", r#"|b [c]) d" now, ok"#),
        ("02cwMy", r#"My|a (b [c]) d" now, ok"#),
        ("03cwMy", r#"My| (b [c]) d" now, ok"#),
        ("04x", r#"|"a (b [c]) d" now, ok"#),
        ("3X", r#"Buy "a (b [c]) d" now|k"#),
        ("02f ", r#"Buy "a| (b [c]) d" now, ok"#),
        ("02t ", r#"Buy "|a (b [c]) d" now, ok"#),
        ("09f ", r#"|Buy "a (b [c]) d" now, ok"#), // not that many
        ("0d9f ", r#"|Buy "a (b [c]) d" now, ok"#),
        ("0f 2;", r#"Buy "a (b| [c]) d" now, ok"#),
        ("03rx", r#"xx|x "a (b [c]) d" now, ok"#),
        ("3rx", r#"Buy "a (b [c]) d" now, o|k"#), // not that many
        ("03rxu", r#"|Buy "a (b [c]) d" now, ok"#),
        ("0f(2daw", r#"Buy "a |[c]) d" now, ok"#),
        ("0fc2di[", r#"Buy "a (b [|c]) d" now, ok"#),
        ("0dwdw2u", r#"|Buy "a (b [c]) d" now, ok"#),
        ("0dwdw2u2^r", r#"|a (b [c]) d" now, ok"#),
        ("03\x1bx", r#"|uy "a (b [c]) d" now, ok"#), // esc drops the 3
        ("dd2daw", "|"),
        ("dd3x2~2rx3w2dw2cwTea", "Tea|"),
        ("0r2", r#"|2uy "a (b [c]) d" now, ok"#),
    ] {
        let mut app = with_keys(&db, "vim-typing = on");
        press(&mut app, "i\x1bS");
        app.handle(Event::Paste(text.into()));
        press(&mut app, &format!("\x1b{keys}"));
        let field = &app.prompt.as_ref().expect(keys).field;
        let mut shown = field.text.clone();
        shown.insert(field.before_cursor().len(), '|');
        assert_eq!(shown, expected, "{keys:?}");
    }

    // `press` takes ~ for Alt and ^ for Control.
    let mut app = with_keys(&db, "vim-typing = on");
    press(&mut app, "i\x1b0");
    for _ in 0..2 {
        send(&mut app, KeyCode::Char('~'), KeyModifiers::NONE);
    }
    let field = &app.prompt.as_ref().unwrap().field;
    assert_eq!((field.text.as_str(), field.cursor), ("wRite brief", 2));
    let mut app = with_keys(&db, "vim-typing = on");
    press(&mut app, "i\x1b0i  \x1b$");
    send(&mut app, KeyCode::Char('^'), KeyModifiers::NONE);
    assert_eq!(app.prompt.as_ref().unwrap().field.cursor, 2);

    let mut app = with_keys(&db, "vim-typing = on");
    press(&mut app, "i\x1b\x1b");
    assert!(app.prompt.is_none() && app.outbox.is_empty());
    press(&mut app, "i\x1b0cwRead\x1b\n");
    assert_eq!(only_url(&app), update("BRIEF", "title=Read%20brief"));
    // One escape still closes Quick Find.
    press(&mut app, "/x\x1b");
    assert!(app.popup.is_none());

    assert!(Keymap::parse("vim-typing = yes").is_err());
    assert!(Keymap::default().vim);
    // Without it, one escape cancels.
    let mut app = with_keys(&db, "vim-typing = off");
    press(&mut app, "i\x1b");
    assert!(app.prompt.is_none() && app.outbox.is_empty());
    assert!(Keymap::parse(&keys::defaults()).is_ok());
}

#[test]
fn quick_find_knows_tags_with_their_sign() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "/#errand\n");
    assert_eq!(selected(&app), "MILK");
}
