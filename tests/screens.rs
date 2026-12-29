mod common;

use common::{Db, app, packed, press, screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use vithings::app::App;
use vithings::keys::{COMMANDS, HELP, Keymap};
use vithings::ui;

fn line<'a>(lines: &'a [String], text: &str) -> &'a str {
    let found = lines.iter().find(|l| l.contains(text));
    found.unwrap_or_else(|| panic!("{text:?} isn't on screen:\n{}", lines.join("\n")))
}

fn column(line: &str, text: &str) -> usize {
    line[..line.find(text).unwrap()].chars().count()
}

#[test]
fn today_looks_like_the_original() {
    let db = Db::new();
    let mut app = app(&db);
    let lines = screen(&mut app, 110, 24);
    println!("{}", lines.join("\n"));
    assert!(lines[1].starts_with("  ⊟  Inbox"));
    assert!(lines[1].contains("★  Today   4 items"));
    let brief = line(&lines, "☐  Write brief  Launch");
    assert!(brief.contains("⚑ 2 days left  ≡ 1/2"));
    assert!(line(&lines, "Buy milk").contains("#errand #chores"));
    // Group headings line up with the checkboxes.
    assert_eq!(
        column(line(&lines, "This Evening"), "This"),
        column(brief, "☐")
    );
    assert!(lines[23].starts_with("  o New  space Done  i Rename"));
}

#[test]
fn sequences_use_the_bottom_line_and_prompts_the_middle() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "s");
    let lines = screen(&mut app, 110, 24);
    assert_eq!(
        lines[22],
        "  s …  t today  e evening  a anytime  s someday  d date…"
    );
    press(&mut app, "d");
    let lines = screen(&mut app, 110, 24);
    println!("{}", lines.join("\n"));
    assert_eq!(
        column(line(&lines, "When should 'Write brief'"), "When"),
        13
    );
    assert_eq!(column(&lines[13], "today, tmw"), 13);
    assert!(lines[13].contains("tmw@10:00 "), "the whole hint fits");
    assert_eq!(lines[22], "");
    press(&mut app, "tmw");
    assert!(screen(&mut app, 110, 24)[13].contains("│  tmw "));
}

#[test]
fn vims_normal_mode_shows() {
    let db = Db::new();
    let mut app = app(&db);
    app.keys = Keymap::parse("vim-typing = on").unwrap();
    press(&mut app, "i");
    assert!(!screen(&mut app, 110, 24).concat().contains("NORMAL"));
    press(&mut app, "\x1b");
    assert!(screen(&mut app, 110, 24)[11].contains(" NORMAL "));
}

#[test]
fn the_keys_page_fits_a_small_terminal() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "?");
    let lines = screen(&mut app, 100, 24);
    println!("{}", lines.join("\n"));
    let default = Keymap::default();
    for section in HELP.iter().copied().flatten() {
        line(&lines, section.title);
        for (names, text, things) in section.rows {
            for name in *names {
                assert!(COMMANDS.iter().any(|c| c.0 == *name), "no command {name}");
            }
            let keys = default.row_keys(names);
            let row = lines
                .iter()
                .find(|l| l.contains(&keys) && l.contains(text) && l.contains(things));
            assert!(row.is_some(), "{keys} {text} {things} is cut off");
        }
    }
}

#[test]
fn your_own_keys_show_up_on_screen() {
    let db = Db::new();
    let mut app = app(&db);
    app.keys = Keymap::parse("new = a\ndone =\nfold = zz\nhelp = H").unwrap();
    let footer = screen(&mut app, 110, 24).pop().unwrap();
    assert!(footer.starts_with("  a New  i Rename"), "{footer}");
    assert!(footer.contains("s Schedule…  g Go to…"), "{footer}");
    press(&mut app, "z");
    assert!(screen(&mut app, 110, 24)[22].contains("z …  z fold/unfold"));
    press(&mut app, "\x1bH");
    let lines = screen(&mut app, 100, 24);
    assert!(line(&lines, "Fold heading / area").contains("zz  Fold"));
    assert!(line(&lines, "Done, again").contains("–  Done"));
}

#[test]
fn long_titles_are_shortened_so_details_stay_visible() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET title = ? WHERE uuid = 'MILK'",
        ["wörd ".repeat(60)],
    );
    let mut app = app(&db);
    let lines = screen(&mut app, 90, 30);
    let row = line(&lines, "wörd");
    assert!(row.contains('…') && row.contains("#errand #chores"));
}

#[test]
fn long_lists_scroll_with_the_cursor() {
    let db = Db::new();
    for n in 0..100 {
        db.run(
            "INSERT INTO TMTask (uuid, title, startDate, todayIndex) VALUES (?1, ?1, ?2, 10)",
            rusqlite::params![format!("item-{n:03}"), packed(0)],
        );
    }
    let mut app = app(&db);
    press(&mut app, "G");
    line(&screen(&mut app, 100, 30), "Call mum");
    press(&mut app, "gg");
    line(&screen(&mut app, 100, 30), "☐  Write brief");
    press(&mut app, &"j".repeat(50));
    let title = app.selected().unwrap().title.clone();
    line(&screen(&mut app, 100, 30), &title);
}

#[test]
fn empty_lists_and_loading_say_so() {
    let mut app = App::new(Default::default());
    line(&screen(&mut app, 100, 24), "Nothing left for today.");
    app.loading = true;
    line(&screen(&mut app, 100, 24), "Loading…");
}

#[test]
fn a_projects_circle_fills_up() {
    let db = Db::new();
    for n in 0..14 {
        db.run(
            "INSERT INTO TMTask (uuid, title, project) VALUES (?, 'x', 'PROJ-LAUNCH')",
            [format!("X{n}")],
        );
    }
    // With the two that were there, 16; one of them is under a heading.
    for (done, icon) in [
        (0, "○"),
        (1, "◔"),
        (5, "◔"),
        (6, "◑"),
        (9, "◑"),
        (10, "◕"),
        (15, "◕"),
        (16, "●"),
    ] {
        db.run("UPDATE TMTask SET status = 0 WHERE type = 0", []);
        // Logged long ago, and that still counts.
        db.run(
            "UPDATE TMTask SET status = 3, stopDate = 1 WHERE uuid IN (SELECT uuid FROM TMTask \
             WHERE type = 0 AND (project = 'PROJ-LAUNCH' OR heading = 'HEAD-PREP') LIMIT ?)",
            [done],
        );
        let mut app = App::new(db.load());
        press(&mut app, "gplaunch\n");
        let lines = screen(&mut app, 110, 40);
        let entry = format!("  {icon}  Launch");
        assert!(
            lines.iter().any(|l| l.starts_with(&entry)),
            "{done}: {}",
            lines.join("\n")
        );
        assert!(
            lines[1].contains(&format!("{icon}  Launch   ")),
            "{}",
            lines[1]
        );
        // Also as a row, in Quick Find and in the move list.
        for (keys, count) in [("gpwork\n", 2), ("/laun", 1), ("\x1bgtm", 1)] {
            press(&mut app, keys);
            let lines = screen(&mut app, 110, 40).join("\n");
            let found = lines.matches(&format!("{icon}  Launch")).count();
            assert!(found >= count, "{done} {keys:?}:\n{lines}");
        }
    }
}

#[test]
fn the_move_list_shows_where_projects_are() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "m");
    let lines = screen(&mut app, 100, 24);
    line(&lines, "Move Write brief to…");
    line(&lines, "○  Launch  Work");
}

#[test]
fn any_size_draws_in_every_state() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET notes = ? WHERE uuid = 'BRIEF'",
        ["a long note 日本語 ".repeat(40)],
    );
    for keys in [
        "",
        "?",
        "K",
        "m",
        "i",
        "sd",
        "gu ",
        "b",
        "\n",
        "gpwork\n",
        "gl",
        "Vj",
        "Vjm",
        "hG",
        "hG\n",
        "/",
        "/a",
        "gplaunch\njdd",
        "gplaunch\njf",
    ] {
        let mut app = app(&db);
        press(&mut app, keys);
        for width in [1, 2, 5, 20, 36, 40, 80, 200] {
            for height in [1, 2, 3, 5, 8, 24, 60] {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
            }
        }
    }
}

#[test]
fn a_folded_area_shows_how_many_projects_it_hides() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "gpwork\nfgt");
    let lines = screen(&mut app, 110, 40);
    assert!(line(&lines, "Work").contains("▸ 1"));
    assert!(!line(&lines, "Home").contains("▸"));
}

#[test]
fn log_completed_is_at_the_bottom_of_the_sidebar() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "hG");
    let lines = screen(&mut app, 110, 40);
    // Below it are only the command line and the key hints.
    assert!(lines[37].starts_with("▌ ✔  Log Completed"), "{}", lines[37]);
    // It stays there if the list is too long to fit.
    press(&mut app, "gg");
    assert!(screen(&mut app, 110, 14)[11].starts_with("  ✔  Log Completed"));
    press(&mut app, "G");
    line(&lines, "Press enter to move everything done");
    press(&mut app, "\n");
    let lines = screen(&mut app, 110, 40);
    println!("{}", lines.join("\n"));
    line(&lines, "Move everything done to the Logbook?");
    line(&lines, "y Yes   n No");
}

#[test]
fn a_to_do_unfolds_in_the_list() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET notes = 'Two pages' WHERE uuid = 'BRIEF'",
        [],
    );
    let mut app = app(&db);
    let row = |app: &mut App, text: &str| {
        let lines = screen(app, 110, 40);
        lines.iter().position(|l| l.contains(text))
    };
    let title = row(&mut app, "Write brief").unwrap();
    let next = row(&mut app, "Buy milk").unwrap();
    assert!(row(&mut app, "Two pages").is_none());
    press(&mut app, "\n");
    println!("{}", screen(&mut app, 110, 40).join("\n"));
    assert!(row(&mut app, "☑  Outline").is_some());
    let notes = row(&mut app, "Two pages").unwrap();
    let below = row(&mut app, "Buy milk").unwrap();
    assert!(title < notes && notes < row(&mut app, "Draft").unwrap());
    assert!(row(&mut app, "Draft").unwrap() < below);
    app.set_snapshot(db.load());
    assert!(
        row(&mut app, "Two pages").is_some(),
        "a reload keeps it open"
    );
    // Enter, esc or going elsewhere closes it, and esc doesn't quit then.
    app.esc_quits = true;
    for close in ["\n", "\x1b", "jk", "gigt"] {
        press(&mut app, close);
        assert_eq!(row(&mut app, "Buy milk"), Some(next), "{close:?}");
        assert!(!app.quit);
        press(&mut app, "\n");
        assert!(row(&mut app, "Two pages").is_some());
    }
}

#[test]
fn long_details_leave_the_title_in_view() {
    let db = Db::new();
    db.run(
        "UPDATE TMTask SET notes = ? WHERE uuid = 'MILK'",
        ["a line\n".repeat(60)],
    );
    let mut app = app(&db);
    while app.selected().unwrap().uuid != "MILK" {
        press(&mut app, "j");
    }
    press(&mut app, "\n");
    let lines = screen(&mut app, 110, 24);
    println!("{}", lines.join("\n"));
    line(&lines, "Buy milk");
    assert!(lines[21].contains("… all of it: K"), "{}", lines[21]);
}

#[test]
fn a_project_shows_empty_headings_and_long_titles() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-NEW', 'Just added', 2, 'PROJ-LAUNCH', -5)",
        [],
    );
    let long = "A title that is quite a bit longer than fifty characters, really";
    db.run("UPDATE TMTask SET title = ? WHERE uuid = 'BRIEF'", [long]);
    let mut app = app(&db);
    press(&mut app, "gplaunch\n");
    let lines = screen(&mut app, 160, 30);
    let row = |text: &str| lines.iter().position(|l| l.contains(text)).unwrap();
    assert!(lines[row(long)].contains("☐"));
    assert!(row(long) < row("Just added") && row("Just added") < row("Prep"));
    assert!(row("Prep") < row("Book venue"));
}

#[test]
fn quick_find_and_deleting_a_heading_say_what_they_do() {
    let db = Db::new();
    let mut app = app(&db);
    press(&mut app, "/launch");
    let lines = screen(&mut app, 110, 40);
    println!("{}", lines.join("\n"));
    line(&lines, "○  Launch  Work");
    line(&lines, "☐  Book venue  Launch › Prep");
    line(&lines, "Show all matches for “launch” as a list");
    assert!(lines[39].starts_with("  enter Open"));
    press(&mut app, "\x1bgplaunch\njdd");
    let lines = screen(&mut app, 110, 40);
    line(&lines, "Delete heading 'Prep'? Its to-do stays.");
    line(&lines, "y Yes   n No");
}

#[test]
fn headings_show_how_many_to_dos_they_have() {
    let db = Db::new();
    db.run(
        "INSERT INTO TMTask (uuid, title, type, project, \"index\") VALUES \
         ('HEAD-LAST', 'Last', 2, 'PROJ-LAUNCH', 90)",
        [],
    );
    let mut app = app(&db);
    press(&mut app, "gplaunch\nj");
    let lines = screen(&mut app, 110, 40);
    assert!(!line(&lines, "Prep (1)").contains("▸"));
    press(&mut app, "f");
    let lines = screen(&mut app, 110, 40);
    println!("{}", lines.join("\n"));
    line(&lines, "▸ Prep (1)");
    assert!(!line(&lines, "Last (0)").contains("▸"));
}

#[test]
fn an_empty_to_do_is_a_line() {
    let db = Db::new();
    db.run("UPDATE TMTask SET title = '' WHERE uuid = 'VENUE'", []);
    let mut app = app(&db);
    let lines = screen(&mut app, 110, 24);
    // Headings have a line too, but after their title.
    let divider = |l: &String| l.contains("│    ──────────");
    assert!(lines.iter().any(divider));
    assert!(!lines.iter().any(|l| l.contains("(untitled)  ")));
    // It is still a to-do: the cursor stops there.
    press(&mut app, "j");
    assert_eq!(common::selected(&app), "VENUE");

    // With something in it, it has to look like a to-do.
    db.run(
        "UPDATE TMTask SET notes = 'Call them' WHERE uuid = 'VENUE'",
        [],
    );
    let mut app = common::app(&db);
    let lines = screen(&mut app, 110, 24);
    assert!(line(&lines, "(untitled)").contains("☐  (untitled) ✎"));
    assert!(!lines.iter().any(divider));
}

#[test]
fn the_terminals_own_background_can_show_through() {
    use ratatui::style::Color;
    use vithings::style::{BG, SIDEBAR};
    let db = Db::new();
    for (settings, keys, own) in [
        ("", "", true),
        ("theme = things", "?", true),
        ("theme = terminal", "", false),
        ("theme = terminal", "?", false),
        ("theme = terminal", "i", false),
    ] {
        let mut app = app(&db);
        app.keys = Keymap::parse(settings).unwrap();
        press(&mut app, keys);
        let mut terminal = Terminal::new(TestBackend::new(110, 40)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
        let cells = &terminal.backend().buffer().content;
        let has = |colour: Color| cells.iter().any(|c| c.bg == colour);
        assert_eq!(has(BG) || has(SIDEBAR), own, "{settings:?} {keys:?}");
        assert_eq!(has(Color::Reset), !own, "{settings:?} {keys:?}");
    }
    assert!(Keymap::parse("theme = blue").is_err());
    assert!(Keymap::parse("icons = big").is_err());
    assert_eq!(
        Keymap::parse("icons = nerd").unwrap().nerd_icons,
        Some(true)
    );
}

#[test]
fn a_project_marks_what_is_in_today_since_an_earlier_day() {
    let db = Db::new();
    let yesterday = "UPDATE TMTask SET startDate = ? WHERE uuid = 'BRIEF'";
    db.run(yesterday, [packed(-1)]);
    let mut app = app(&db);
    press(&mut app, "gplaunch\n");
    // The sidebar has a star too, left of the title.
    let starred = |lines: &[String]| {
        let row = line(lines, "☐  Write brief");
        row.split("Write brief").nth(1).unwrap().contains("★")
    };
    assert!(starred(&screen(&mut app, 110, 24)));
    press(&mut app, "\n");
    let stars = screen(&mut app, 110, 24)
        .concat()
        .matches("★  Today")
        .count();
    assert_eq!(stars, 2, "in the sidebar and in the details");
}

#[test]
fn the_logbook_says_which_day_something_was_planned_for() {
    let db = Db::new();
    let planned = "UPDATE TMTask SET startDate = ? WHERE uuid = 'CALLED'";
    db.run(planned, [packed(-5)]);
    let mut app = app(&db);
    press(&mut app, "gl\n");
    assert_eq!(common::selected(&app), "CALLED");
    let lines = screen(&mut app, 110, 24).concat();
    assert_eq!(lines.matches("★  Today").count(), 1, "only in the sidebar");
    let day = common::day(-5).format("%A %-d %B").to_string();
    assert!(lines.contains(&day), "{day}");
}
