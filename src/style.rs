//! Colours, icons and the text of rows and cards. Nothing here draws.

use std::sync::OnceLock;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{Builtin, Key, Source};
use crate::finder::Found;
use crate::model::{Item, Kind, Snapshot, Start, Status, today};

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const BG: Color = rgb(0x22262d);
pub const SIDEBAR: Color = rgb(0x1d2026);
pub const TOAST: Color = rgb(0x3a4049);
pub const RULE: Color = rgb(0x48505d);
pub const FG: Color = rgb(0xe6e8eb);
pub const MUTED: Color = rgb(0x8f97a3);
pub const FAINT: Color = rgb(0x737c8a);
pub const BLUE: Color = rgb(0x5ca5ff);
pub const RED: Color = rgb(0xff453a);
pub const AMBER: Color = rgb(0xffb340);
pub const GREEN: Color = rgb(0x34c759);
pub const YELLOW: Color = rgb(0xffd60a);
const EVENING: Color = rgb(0x9fb4ef);
const PROJECT: Color = BLUE;
const AREA: Color = rgb(0xa1a1a6);
const TAG: Color = rgb(0xd1d1d6);

pub struct Icons {
    pub inbox: &'static str,
    pub today: &'static str,
    pub evening: &'static str,
    pub upcoming: &'static str,
    pub anytime: &'static str,
    pub someday: &'static str,
    pub logbook: &'static str,
    pub trash: &'static str,
    pub area: &'static str,
    pub project: &'static str,
    pub search: &'static str,
    pub deadline: &'static str,
    pub checklist: &'static str,
    pub notes: &'static str,
    pub reminder: &'static str,
    pub heading: &'static str,
    pub repeat: &'static str,
    pub todo: &'static str,
    pub done: &'static str,
    pub canceled: &'static str,
    pub project_done: &'static str,
    pub project_canceled: &'static str,
    /// Circles from empty to full.
    pub pies: [&'static str; 5],
    /// Between an icon and its text inside a row.
    pub gap: &'static str,
}

const UNICODE: Icons = Icons {
    inbox: "⊟",
    today: "★",
    evening: "☾",
    upcoming: "▦",
    anytime: "≋",
    someday: "◫",
    logbook: "✔",
    trash: "⌫",
    area: "⬢",
    project: "◔",
    search: "⌕",
    deadline: "⚑",
    checklist: "≡",
    notes: "✎",
    reminder: "◷",
    heading: "▸",
    repeat: "↻",
    todo: "☐",
    done: "☑",
    canceled: "☒",
    project_done: "●",
    project_canceled: "⊘",
    pies: ["○", "◔", "◑", "◕", "●"],
    gap: " ",
};

/// The Material Design icons of the Nerd Fonts. Most fonts draw them two
/// columns wide, over the space after them.
const NERD: Icons = Icons {
    inbox: "\u{f0687}",
    today: "\u{f04ce}",
    evening: "\u{f0594}",
    upcoming: "\u{f0e17}",
    anytime: "\u{f0328}",
    someday: "\u{f003c}",
    logbook: "\u{f14f3}",
    trash: "\u{f0a79}",
    area: "\u{f01a7}",
    project: "\u{f0a9f}",
    search: "\u{f0349}",
    deadline: "\u{f023b}",
    checklist: "\u{f0756}",
    notes: "\u{f09a8}",
    reminder: "\u{f009a}",
    heading: "\u{f0142}",
    repeat: "\u{f0456}",
    todo: "\u{f0131}",
    done: "\u{f0132}",
    canceled: "\u{f0157}",
    project_done: "\u{f0aa5}",
    project_canceled: "\u{f0159}",
    pies: [
        "\u{f0766}",
        "\u{f0a9f}",
        "\u{f0aa1}",
        "\u{f0aa3}",
        "\u{f0aa5}",
    ],
    gap: "  ",
};

static NERDY: OnceLock<bool> = OnceLock::new();

/// Call before anything is drawn; without it, VITHINGS_ICONS decides.
pub fn use_nerd_icons(on: bool) {
    let _ = NERDY.set(on);
}

pub fn icons() -> &'static Icons {
    let nerdy = NERDY.get_or_init(|| {
        std::env::var("VITHINGS_ICONS").is_ok_and(|v| v.eq_ignore_ascii_case("nerd"))
    });
    if *nerdy { &NERD } else { &UNICODE }
}

/// `top` at `percent` opacity over `bottom`.
pub fn blend(top: Color, bottom: Color, percent: u32) -> Color {
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (top, bottom) else {
        return bottom;
    };
    let mix = |a: u8, b: u8| ((a as u32 * percent + b as u32 * (100 - percent)) / 100) as u8;
    Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
}

pub type Spans = Vec<Span<'static>>;

fn span(text: impl Into<String>, colour: Color) -> Span<'static> {
    Span::styled(text.into(), Style::new().fg(colour))
}

fn bold(text: impl Into<String>, colour: Color) -> Span<'static> {
    Span::styled(text.into(), Style::new().fg(colour).bold())
}

pub fn width(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.width()).sum()
}

/// Shorten to `max` columns, ending in … if anything was cut.
pub fn truncate(spans: Spans, max: usize) -> Spans {
    if width(&spans) <= max {
        return spans;
    }
    let mut room = max.saturating_sub(1);
    let mut out = Spans::new();
    for s in spans {
        let mut text = String::new();
        let mut full = false;
        for c in s.content.chars() {
            let w = c.width().unwrap_or(0);
            if w > room {
                full = true;
                break;
            }
            room -= w;
            text.push(c);
        }
        if full {
            if max > 0 {
                text.push('…');
            }
            out.push(Span::styled(text, s.style));
            break;
        }
        out.push(Span::styled(text, s.style));
    }
    out
}

pub fn list_icon(key: &Key) -> Span<'static> {
    let i = icons();
    let (icon, colour) = match key {
        Key::Builtin(list) => match list {
            Builtin::Inbox => (i.inbox, rgb(0x3e9bff)),
            Builtin::Today => (i.today, YELLOW),
            Builtin::Upcoming => (i.upcoming, rgb(0xff375f)),
            Builtin::Anytime => (i.anytime, rgb(0x30c8b8)),
            Builtin::Someday => (i.someday, rgb(0xcdb77d)),
            Builtin::Logbook => (i.logbook, GREEN),
            Builtin::Trash => (i.trash, MUTED),
        },
        Key::Project(_) => (i.project, PROJECT),
        Key::Area(_) => (i.area, AREA),
        Key::Search(_) => (i.search, MUTED),
        Key::LogCompleted => (i.logbook, MUTED),
    };
    span(icon, colour)
}

/// A circle that fills up as the project gets done. Only an untouched project
/// is empty, and only a finished one full.
fn pie((done, all): (usize, usize)) -> &'static str {
    icons().pies[match done {
        0 => 0,
        _ if done == all => 4,
        _ => 1 + ((done * 8 / all).saturating_sub(1) / 2).min(2),
    }]
}

pub fn source_icon(source: &Source) -> Span<'static> {
    icon(&source.key, source.progress)
}

/// `progress` is for projects: how many to-dos are done, and how many there are.
fn icon(key: &Key, progress: (usize, usize)) -> Span<'static> {
    match key {
        Key::Project(_) => span(pie(progress), PROJECT),
        _ => list_icon(key),
    }
}

fn builtin_icon(list: Builtin) -> Span<'static> {
    list_icon(&Key::Builtin(list))
}

pub fn empty_message(key: &Key) -> &'static str {
    match key {
        Key::Builtin(Builtin::Inbox) => "Inbox zero.",
        Key::Builtin(Builtin::Today) => "Nothing left for today.",
        Key::Builtin(Builtin::Upcoming) => "Nothing scheduled.",
        Key::Builtin(Builtin::Someday) => "No someday plans.",
        Key::Builtin(Builtin::Logbook) => "Nothing logged this month.",
        Key::Builtin(Builtin::Trash) => "Trash is empty.",
        Key::LogCompleted => "Press enter to move everything done to the Logbook.",
        _ => "Nothing here.",
    }
}

// -- rows ---------------------------------------------------------------------

fn checkbox(item: &Item) -> Span<'static> {
    let i = icons();
    let (icon, colour) = match (item.kind, item.status) {
        (Kind::Heading, _) => (i.heading, PROJECT),
        (Kind::Project, Status::Completed) => (i.project_done, GREEN),
        (Kind::Project, Status::Canceled) => (i.project_canceled, FAINT),
        (Kind::Project, Status::Open) => (i.project, PROJECT),
        (Kind::Todo, Status::Completed) => (i.done, BLUE),
        (Kind::Todo, Status::Canceled) => (i.canceled, FAINT),
        (Kind::Todo, Status::Open) => (i.todo, MUTED),
    };
    span(icon, colour)
}

fn title(item: &Item) -> Span<'static> {
    let text = if item.title.is_empty() {
        "(untitled)".to_string()
    } else {
        item.title.replace(['\n', '\t'], " ")
    };
    match item.status {
        Status::Completed => span(text, MUTED),
        Status::Canceled => span(text, FAINT).add_modifier(Modifier::CROSSED_OUT),
        Status::Open if item.kind == Kind::Project => bold(text, FG),
        Status::Open => span(text, FG),
    }
}

/// Checkbox and title, then ↻ if it repeats and ✎ if it has notes.
pub fn row_title(item: &Item) -> Spans {
    let mut spans = vec![checkbox(item), Span::raw("  "), title(item)];
    if item.template {
        spans.push(span(format!(" {}", icons().repeat), FAINT));
    }
    if !item.notes.is_empty() && item.kind != Kind::Heading {
        spans.push(span(format!(" {}", icons().notes), FAINT));
    }
    spans
}

fn labelled(icon: &str, text: &str) -> String {
    format!("{icon}{}{text}", icons().gap)
}

fn short_day(date: NaiveDate) -> String {
    let now = today();
    let format = match (date - now).num_days() {
        1 => return "Tomorrow".into(),
        2..=6 => "%a",
        _ if date.year() == now.year() => "%-d %b",
        _ => "%-d %b %Y",
    };
    date.format(format).to_string()
}

fn plural(count: i64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

fn deadline_label(date: NaiveDate) -> String {
    match (date - today()).num_days() {
        0 => "today".into(),
        days @ ..0 => format!("{} ago", plural(-days, "day")),
        days @ 1..=7 => format!("{} left", plural(days, "day")),
        _ => short_day(date),
    }
}

fn deadline_badge(date: NaiveDate) -> Span<'static> {
    let badge = span(labelled(icons().deadline, &deadline_label(date)), RED);
    match (date - today()).num_days() {
        ..=0 => badge.bold(),
        1..=7 => badge,
        _ => badge.dim(),
    }
}

/// Right-hand details: schedule, deadline, checklist progress and tags.
pub fn row_info(item: &Item, list: &Key) -> Spans {
    let now = today();
    let is = |b| *list == Key::Builtin(b);
    let mut parts = Spans::new();
    if item.status != Status::Open {
        // The Logbook's date headings already say when.
        if let Some(day) = item
            .stopped
            .map(|t| t.date())
            .filter(|_| !is(Builtin::Logbook))
        {
            let label = if day == now {
                "today".into()
            } else {
                short_day(day)
            };
            parts.push(span(label, FAINT));
        }
    } else if item.evening && !is(Builtin::Today) {
        parts.push(span(icons().evening, EVENING));
    } else if let Some(start) = item.start_date {
        if start <= now && !is(Builtin::Today) {
            parts.push(builtin_icon(Builtin::Today));
        } else if start > now && !is(Builtin::Upcoming) {
            parts.push(span(labelled(icons().upcoming, &short_day(start)), MUTED));
        }
    }
    parts.extend(item.deadline.map(deadline_badge));
    if !item.checklist.is_empty() {
        let done = item
            .checklist
            .iter()
            .filter(|c| c.status == Status::Completed)
            .count();
        parts.push(span(
            labelled(
                icons().checklist,
                &format!("{done}/{}", item.checklist.len()),
            ),
            MUTED,
        ));
    }
    if !item.tags.is_empty() {
        parts.push(span(hashtags(&item.tags, " "), TAG));
    }
    let mut spans = Spans::new();
    for part in parts {
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
        }
        spans.push(part);
    }
    spans
}

pub fn hashtags(tags: &[String], separator: &str) -> String {
    let tags: Vec<String> = tags.iter().map(|t| format!("#{t}")).collect();
    tags.join(separator)
}

/// "Area › Project › Heading", without the one the row is already grouped under.
fn location(item: &Item, omit: Option<&str>) -> String {
    let parts: Vec<&str> = [&item.area, &item.project, &item.heading]
        .into_iter()
        .flatten()
        .map(|link| link.title.as_str())
        .filter(|t| !t.is_empty() && Some(*t) != omit)
        .collect();
    parts.join(" › ")
}

const WHERE_WIDTH: usize = 24;

pub fn row_location(item: &Item, omit: Option<&str>) -> Spans {
    truncate(vec![span(location(item, omit), FAINT)], WHERE_WIDTH)
}

pub fn group_heading(label: &str, list: &Key) -> Span<'static> {
    let colour = match list {
        _ if label == "This Evening" => EVENING,
        Key::Builtin(_) | Key::Search(_) => list_icon(list).style.fg.unwrap_or(PROJECT),
        _ => PROJECT,
    };
    bold(label, colour)
}

pub fn banner(label: &str, list: &Key, icon: Span, count: usize) -> Line<'static> {
    let mut spans = vec![
        Span::styled(format!(" {}  ", icon.content), icon.style.bold()),
        bold(label, FG),
    ];
    if *list != Key::LogCompleted {
        spans.push(span(format!("   {}", plural(count as i64, "item")), FAINT));
    }
    Line::from(spans)
}

/// `note` goes at the right edge.
pub fn sidebar_entry(source: &Source, note: String, max: usize) -> Spans {
    let name = if matches!(source.key, Key::Area(_)) {
        bold(&source.label, FG)
    } else {
        span(&source.label, FG)
    };
    let room = max.saturating_sub(if note.is_empty() { 0 } else { note.width() + 1 });
    let mut spans = truncate(
        vec![Span::raw("  "), source_icon(source), Span::raw("  "), name],
        room,
    );
    if !note.is_empty() {
        let gap = max.saturating_sub(width(&spans) + note.width());
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(span(note, MUTED));
    }
    spans
}

// -- detail card ----------------------------------------------------------------

fn age(time: NaiveDateTime) -> String {
    match (Local::now().naive_local() - time).num_days() {
        ..=0 => "today".into(),
        days @ 1..30 => format!("{} ago", plural(days, "day")),
        days @ 30..365 => format!("{} ago", plural(days / 30, "month")),
        days => format!("{} ago", plural(days / 365, "year")),
    }
}

fn schedule(item: &Item) -> Option<(Span<'static>, String)> {
    let now = today();
    if item.evening {
        return Some((span(icons().evening, EVENING), "This Evening".into()));
    }
    match (item.start_date, item.start) {
        // What started earlier stays in Today until it is done.
        (Some(d), _) if d == now || d < now && item.status == Status::Open => {
            Some((builtin_icon(Builtin::Today), "Today".into()))
        }
        (Some(d), _) => {
            let format = if d.year() == now.year() {
                "%A %-d %B"
            } else {
                "%A %-d %B %Y"
            };
            Some((
                builtin_icon(Builtin::Upcoming),
                d.format(format).to_string(),
            ))
        }
        (None, Start::Someday) => Some((builtin_icon(Builtin::Someday), "Someday".into())),
        (None, Start::Inbox) => Some((builtin_icon(Builtin::Inbox), "Inbox".into())),
        (None, Start::Anytime) => None,
    }
}

fn facts(item: &Item) -> Vec<(Span<'static>, String)> {
    let now = today();
    let mut facts: Vec<_> = schedule(item).into_iter().collect();
    if let Some(time) = &item.reminder {
        facts.push((span(icons().reminder, AMBER), format!("Reminder at {time}")));
    }
    if let Some(date) = item.deadline {
        let format = if date.year() == now.year() {
            "Deadline %a %-d %b"
        } else {
            "Deadline %a %-d %b %Y"
        };
        let mut label = date.format(format).to_string();
        if (date - now).num_days() <= 7 {
            label.push_str(&format!(" · {}", deadline_label(date)));
        }
        facts.push((span(icons().deadline, RED), label));
    }
    let place = location(item, None);
    if !place.is_empty() {
        facts.push((span(icons().project, PROJECT), place));
    }
    if !item.tags.is_empty() {
        facts.push((span("#", MUTED), hashtags(&item.tags, "  ")));
    }
    if let Some(time) = item.stopped {
        let verb = if item.status == Status::Canceled {
            "Canceled"
        } else {
            "Completed"
        };
        facts.push((
            builtin_icon(Builtin::Logbook),
            format!("{verb} {}", age(time)),
        ));
    } else if let Some(time) = item.created {
        facts.push((span("+", FAINT), format!("Created {}", age(time))));
    }
    facts
}

/// A card like the one Things opens: title, notes, checklist, then the facts.
pub fn detail_card(item: &Item, snapshot: &Snapshot) -> Vec<Line<'static>> {
    const INDENT: &str = "   "; // lines up with the title, after "☐  "
    let i = icons();
    let mut lines = vec![Line::from(vec![
        checkbox(item),
        Span::raw("  "),
        title(item).bold(),
    ])];
    if !item.notes.trim().is_empty() {
        lines.push(Line::default());
        for line in item.notes.trim().lines() {
            let text = line.replace('\t', "    ");
            lines.push(Line::from(span(format!("{INDENT}{text}"), MUTED)));
        }
    }
    if !item.checklist.is_empty() {
        lines.push(Line::default());
        for check in &item.checklist {
            let (icon, colour, text) = match check.status {
                Status::Completed => (i.done, BLUE, MUTED),
                Status::Canceled => (i.canceled, FAINT, FAINT),
                Status::Open => (i.todo, MUTED, FG),
            };
            lines.push(Line::from(vec![
                Span::raw(INDENT),
                span(format!("{icon}  "), colour),
                span(check.title.clone(), text),
            ]));
        }
    }
    if item.kind == Kind::Heading {
        lines.push(Line::default());
        for todo in snapshot.heading_todos(&item.uuid) {
            lines.push(Line::from(span(format!("{INDENT}- {}", todo.title), MUTED)));
        }
    }
    let facts = facts(item);
    if !facts.is_empty() {
        lines.push(Line::default());
        for (icon, label) in facts {
            lines.push(Line::from(vec![
                Span::raw(INDENT),
                icon,
                span(format!("  {label}"), MUTED),
            ]));
        }
    }
    lines
}

/// An area or project in the Move list.
pub fn destination(key: &Key, name: &str, area: &str, progress: (usize, usize)) -> Spans {
    let title = if matches!(key, Key::Area(_)) {
        bold(name, FG)
    } else {
        span(name, FG)
    };
    let mut spans = vec![icon(key, progress), Span::raw("  "), title];
    if !area.is_empty() {
        spans.push(span(format!("  {area}"), FAINT));
    }
    spans
}

/// A row of Quick Find.
pub fn found(found: &Found) -> Spans {
    match found {
        Found::List {
            key,
            name,
            area,
            progress,
        } => destination(key, name, area, *progress),
        Found::Item { item, place } => {
            let mut spans = row_title(item);
            spans.push(span(format!("  {place}"), FAINT));
            spans
        }
        Found::All(query) => vec![
            span(icons().search, MUTED),
            span(format!("  Show all matches for “{query}” as a list"), MUTED),
        ],
    }
}
