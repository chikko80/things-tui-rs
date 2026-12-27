//! Drawing. Flat like Things: one background, a darker sidebar, thin lines.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Widget, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::{
    App, Confirm, Field, Focus, Key, Level, ListRow, MovePicker, Popup, Prompt, Source, Toast,
};
use crate::finder::Finder;
use crate::keys::{self, Theme};
use crate::model::{Item, Kind, Snapshot};
use crate::style::{self, AMBER, BG, BLUE, FAINT, FG, MUTED, RED, RULE, SIDEBAR, Spans};

const SIDEBAR_WIDTH: u16 = 34;
const TITLE_MAX: usize = 50;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let screen = frame.area();
    frame.render_widget(Block::new().style(Style::new().bg(BG).fg(FG)), screen);
    let [panes, command, footer] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(screen);
    let sidebar_width = if app.show_sidebar { SIDEBAR_WIDTH } else { 0 };
    let [sidebar, main] =
        Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(0)]).areas(panes);
    app.areas = Default::default();
    if app.show_sidebar {
        draw_sidebar(frame, app, sidebar);
    }
    draw_main(frame, app, main);
    draw_command(frame, app, command);
    draw_footer(frame, app, footer);
    let inherit = app.keys.theme == Theme::Terminal;
    if inherit {
        clear_background(frame.buffer_mut());
    }
    if app.popup.is_some() {
        dim(frame.buffer_mut(), screen);
        draw_popup(frame, app, screen);
    }
    if let Some(prompt) = &app.prompt {
        dim(frame.buffer_mut(), screen);
        draw_prompt(frame, prompt, screen);
    }
    if inherit {
        clear_background(frame.buffer_mut());
    }
    if let Some(toast) = &app.toast {
        draw_toast(frame, toast, panes);
    }
}

/// Let the terminal's own background show through.
/// shortcut: the text colours are for dark terminals, add light ones if someone asks.
fn clear_background(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.bg == BG || cell.bg == SIDEBAR {
            cell.bg = Color::Reset;
        }
    }
}

fn put(buffer: &mut Buffer, area: Rect, x: u16, y: u16, spans: Spans) {
    if x < area.right() && y < area.bottom() {
        buffer.set_line(x, y, &Line::from(spans), area.right() - x);
    }
}

/// Mark the line of `area` at `y` as selected, with a bar in front if the
/// cursor is there.
fn select(buffer: &mut Buffer, area: Rect, y: u16, cursor: bool) {
    let line = Rect {
        y,
        height: 1,
        ..area
    };
    let colour = style::blend(BLUE, BG, if cursor { 28 } else { 18 });
    buffer.set_style(line, Style::new().bg(colour));
    if cursor {
        let bar = Span::styled("▌", Style::new().fg(AMBER));
        put(buffer, area, area.x, y, vec![bar]);
    }
}

/// A thin line from `x` to just before the right edge.
fn rule(buffer: &mut Buffer, area: Rect, x: u16, y: u16, colour: Color) {
    let width = area.right().saturating_sub(4).saturating_sub(x);
    let line = Span::styled("─".repeat(width as usize), Style::new().fg(colour));
    put(buffer, area, x, y, vec![line]);
}

/// Scroll just enough to keep `row` in view.
fn follow(scroll: usize, row: usize, height: usize, total: usize) -> usize {
    let lowest = (row + 1).saturating_sub(height);
    scroll
        .clamp(lowest, row.max(lowest))
        .min(total.saturating_sub(height))
}

fn draw_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    frame.render_widget(Block::new().style(Style::new().bg(SIDEBAR)), area);
    let buffer = frame.buffer_mut();
    let edge = area.right().saturating_sub(1);
    for y in area.y..area.bottom() {
        let line = Span::styled("│", Style::new().fg(RULE));
        put(buffer, area, edge, y, vec![line]);
    }
    let area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    let list = Rect {
        y: area.y + 1,
        // Leaves a blank line and the button at the bottom.
        height: area.height.saturating_sub(3),
        ..area
    };
    let button = Rect {
        y: area.bottom().saturating_sub(1),
        height: area.height.min(1),
        ..area
    };
    let rows = app.sidebar_rows();
    let selected = app.source_index();
    let at = rows.iter().position(|r| r.is_some() && *r == selected);
    let height = list.height as usize;
    app.sidebar_scroll = match at {
        // Show everything above the first entries rather than scroll past it.
        Some(row) => follow(app.sidebar_scroll, row, height, rows.len()),
        None => app.sidebar_scroll.min(rows.len().saturating_sub(height)),
    };
    app.areas.sidebar = list;
    app.areas.button = button;
    let visible = rows.iter().skip(app.sidebar_scroll).take(height);
    let listed = (list.y..).zip(visible.copied());
    let last = app.sources.iter().position(|s| s.key == Key::LogCompleted);
    for (y, row) in listed.chain([(button.y, last)]) {
        let Some(n) = row else { continue };
        let source = &app.sources[n];
        let note = match &source.key {
            Key::Area(uuid) if app.folded.contains(uuid) => match app.project_count(uuid) {
                0 => String::new(),
                hidden => format!("▸ {hidden}"),
            },
            _ if source.count > 0 => source.count.to_string(),
            _ => String::new(),
        };
        let entry = style::sidebar_entry(source, note, 32);
        put(buffer, area, area.x, y, entry);
        if Some(n) == selected {
            select(buffer, area, y, app.focus == Focus::Sidebar);
        }
    }
}

fn draw_main(frame: &mut Frame, app: &mut App, area: Rect) {
    let icon = match app.source_index() {
        Some(n) => style::source_icon(&app.sources[n]),
        None => style::list_icon(&app.current),
    };
    let banner = style::banner(&app.label, &app.current, icon, app.open_count());
    let top = Rect {
        y: area.y + 1,
        height: area.height.saturating_sub(1).min(1),
        ..area
    };
    put(frame.buffer_mut(), top, area.x + 3, top.y, banner.spans);

    let rest = Rect {
        y: area.y + 3,
        height: area.height.saturating_sub(3),
        ..area
    };
    draw_list(frame.buffer_mut(), app, rest);
}

/// How wide the title and location columns are, so a row always fits.
fn columns(app: &App, width: usize) -> (usize, usize) {
    let in_project = matches!(app.current, crate::app::Key::Project(_));
    let (mut titles, mut places, mut infos) = (0, 0, 0);
    for group in &app.groups {
        for item in &group.items {
            titles = titles.max(style::width(&style::row_title(item)));
            infos = infos.max(style::width(&style::row_info(item, &app.current)));
            if !in_project {
                let place = style::row_location(item, group.label.as_deref());
                places = places.max(style::width(&place));
            }
        }
    }
    let room = width.saturating_sub(10 + infos);
    if room < places + 20 {
        // Titles come first: shrink, then drop, locations.
        places = if room >= 28 { room - 20 } else { 0 };
    }
    // Without locations next to them, titles can have all the space.
    let most = if places == 0 { usize::MAX } else { TITLE_MAX };
    let widest = (room - places.min(room)).clamp(12, most);
    (titles.min(widest), places)
}

fn draw_list(buffer: &mut Buffer, app: &mut App, area: Rect) {
    app.areas.list = area;
    app.rows.retain(|r| *r != ListRow::Detail);
    if app.rows.is_empty() {
        let message = if app.loading {
            "Loading…"
        } else {
            style::empty_message(&app.current)
        };
        let message = Line::from(message).fg(FAINT);
        let middle = Rect {
            y: area.y + area.height / 2,
            height: area.height.min(1),
            ..area
        };
        return message.centered().render(middle, buffer);
    }
    let height = area.height as usize;
    let row = app.cursor_row();
    // Keep a group's heading in view when its first item is selected.
    let lead = app.rows[..row]
        .iter()
        .rev()
        .take_while(|r| !matches!(r, ListRow::Item(_)))
        .count();
    let (details, more) = unfolded(app, unfolded_width(area), height.saturating_sub(1));
    let below = std::iter::repeat_n(ListRow::Detail, more);
    app.rows.splice(row + 1..row + 1, below);
    let mut scroll = follow(app.list_scroll, row + more, height, app.rows.len());
    if lead + more < height {
        scroll = scroll.min(row - lead);
    }
    app.list_scroll = scroll;

    let (title_width, place_width) = columns(app, area.width as usize);
    let in_project = matches!(app.current, crate::app::Key::Project(_));
    let title_x = area.x + 4;
    let place_x = title_x + title_width as u16 + 2;
    let info_x = place_x + place_width as u16 + 2;
    let room = unfolded_width(area) as usize;
    let items: Vec<_> = app
        .groups
        .iter()
        .flat_map(|g| g.items.iter().map(|i| (g.label.as_deref(), i)))
        .collect();
    for (y, row) in (area.y..).zip(app.rows.iter().skip(scroll).take(height)) {
        match row {
            ListRow::Gap | ListRow::Detail => {}
            ListRow::Heading(n) => {
                let label = app.groups[*n].label.as_deref().unwrap_or_default();
                let heading = vec![style::group_heading(label, &app.current)];
                let end = title_x + style::width(&heading) as u16 + 1;
                put(buffer, area, title_x, y, heading);
                rule(buffer, area, end, y, RULE);
            }
            ListRow::Item(n) => {
                let (group, item) = items[*n];
                let selected = app.selection().is_some_and(|s| s.contains(n));
                if *n == app.cursor || selected {
                    let cursor = app.focus == Focus::List && *n == app.cursor;
                    select(buffer, area, y, cursor);
                }
                if item.kind == Kind::Heading {
                    let count = app.heading_count(&item.uuid);
                    let hides = app.snapshot.heading_todos(&item.uuid).next().is_some();
                    if hides && app.folded.contains(&item.uuid) {
                        let mark = Span::styled("▸", Style::new().fg(MUTED));
                        put(buffer, area, title_x.saturating_sub(2), y, vec![mark]);
                    }
                    let count = format!(" ({count})");
                    let room = (area.width as usize).saturating_sub(5 + count.len());
                    let heading = vec![style::group_heading(&item.title, &app.current)];
                    let mut heading = style::truncate(heading, room);
                    heading.push(Span::styled(count, Style::new().fg(MUTED)));
                    let end = title_x + style::width(&heading) as u16 + 1;
                    put(buffer, area, title_x, y, heading);
                    rule(buffer, area, end, y, RULE);
                    continue;
                }
                if item.is_divider() {
                    rule(buffer, area, title_x, y, FAINT);
                    continue;
                }
                // What the columns say is in the details too, so the title gets their space.
                let open = *n == app.cursor && app.unfolded().is_some();
                let title_width = if open { room } else { title_width };
                let mut title = style::truncate(style::row_title(item), title_width);
                fill_circle(&app.sources, item, &mut title);
                put(buffer, area, title_x, y, title);
                if open {
                    continue;
                }
                if place_width > 0 && !in_project {
                    let place = style::row_location(item, group);
                    put(
                        buffer,
                        area,
                        place_x,
                        y,
                        style::truncate(place, place_width),
                    );
                }
                put(buffer, area, info_x, y, style::row_info(item, &app.current));
            }
        }
    }
    let track = Rect {
        x: area.right().saturating_sub(1),
        width: area.width.min(1),
        ..area
    };
    scrollbar(buffer, track, scroll, app.rows.len());
    let y = area.y + (row - scroll.min(row)) as u16 + 1;
    let below = Rect {
        y,
        height: more as u16,
        width: area.width.saturating_sub(1),
        ..area
    };
    draw_unfolded(buffer, app, details, below.intersection(area));
}

/// A thumb on the right edge, if there is more than fits.
fn scrollbar(buffer: &mut Buffer, track: Rect, scroll: usize, total: usize) {
    let height = track.height as usize;
    if total <= height || height == 0 {
        return;
    }
    let size = (height * height / total).max(1);
    let start = (height - size) * scroll / (total - height);
    let thumb = Rect {
        y: track.y + start as u16,
        height: size as u16,
        ..track
    };
    buffer.set_style(thumb, Style::new().bg(RULE));
}

/// Show in front of an open project how much of it is done.
fn fill_circle(sources: &[Source], item: &Item, spans: &mut Spans) {
    if item.kind != Kind::Project {
        return;
    }
    let mut sources = sources.iter();
    let source = sources.find(|s| matches!(&s.key, Key::Project(uuid) if *uuid == item.uuid));
    if let (Some(source), Some(icon)) = (source, spans.first_mut()) {
        *icon = style::source_icon(source);
    }
}

fn card(item: &Item, snapshot: &Snapshot, sources: &[Source]) -> Vec<Line<'static>> {
    let mut lines = style::detail_card(item, snapshot);
    if let Some(title) = lines.first_mut() {
        fill_circle(sources, item, &mut title.spans);
    }
    lines
}

/// The details of the unfolded item, wrapped to `width`, and how many rows of
/// the list they take: at most `room`.
fn unfolded(app: &App, width: u16, room: usize) -> (Vec<Line<'static>>, usize) {
    let Some(item) = app.unfolded() else {
        return (Vec::new(), 0);
    };
    let mut lines = style::detail_card(item, &app.snapshot);
    lines.remove(0); // the title, which is in the row itself
    lines.push(Line::default());
    let rows = wrapped_height(&lines, width).min(room);
    (lines, rows)
}

/// Draw the details below their row, with a bar in front.
fn draw_unfolded(buffer: &mut Buffer, app: &App, lines: Vec<Line>, area: Rect) {
    if area.is_empty() {
        return;
    }
    for y in area.y..area.bottom() {
        let bar = Span::styled("▌", Style::new().fg(AMBER));
        put(buffer, area, area.x, y, vec![bar]);
    }
    let text = Rect {
        x: area.x + 4,
        width: unfolded_width(area),
        ..area
    }
    .intersection(area);
    let cut = wrapped_height(&lines, text.width) > area.height as usize;
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .render(text, buffer);
    if cut {
        let last = Rect {
            y: text.bottom() - 1,
            height: 1,
            ..text
        };
        let more = format!("   … all of it: {}", app.keys.row_keys(&["details"]));
        Clear.render(last, buffer);
        buffer.set_style(last, Style::new().bg(BG));
        put(
            buffer,
            last,
            last.x,
            last.y,
            vec![Span::styled(more, Style::new().fg(FAINT))],
        );
    }
}

fn unfolded_width(area: Rect) -> u16 {
    area.width.saturating_sub(8)
}

/// Draw wrapped lines at `scroll`; returns `scroll` limited to what there is.
fn scrolled(buffer: &mut Buffer, area: Rect, lines: Vec<Line>, scroll: u16) -> u16 {
    if area.is_empty() {
        return 0;
    }
    let total = wrapped_height(&lines, area.width);
    let scroll = scroll.min((total as u16).saturating_sub(area.height));
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .render(area, buffer);
    let track = Rect {
        x: area.right().min(buffer.area.right() - 1),
        width: 1,
        ..area
    };
    scrollbar(buffer, track, scroll as usize, total);
    scroll
}

/// How many rows the lines take once wrapped. Off-screen rendering is the only
/// exact way to know, so measure in a scratch buffer.
fn wrapped_height(lines: &[Line], width: u16) -> usize {
    let limit: usize = lines
        .iter()
        .map(|l| 1 + 2 * l.width() / width.max(1) as usize)
        .sum();
    if width == 0 || lines.iter().all(|l| l.width() <= width as usize) {
        return lines.len();
    }
    let area = Rect::new(0, 0, width, limit.min(2000) as u16);
    let mut scratch = Buffer::empty(area);
    let mut lines = lines.to_vec();
    lines.push(Line::from("\u{1}end"));
    lines.last_mut().unwrap().spans[0] = Span::styled("x", Style::new().bg(Color::Red));
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .render(area, &mut scratch);
    (0..area.height)
        .rev()
        .find(|y| scratch[(0, *y)].bg == Color::Red)
        .map_or(limit, usize::from)
}

fn draw_command(frame: &mut Frame, app: &App, area: Rect) {
    if !app.pending.is_empty() {
        let hint = Span::styled(app.keys.hint(&app.pending), Style::new().fg(MUTED));
        put(frame.buffer_mut(), area, area.x + 2, area.y, vec![hint]);
    }
}

/// The text being typed, scrolled sideways to keep the cursor in view.
fn draw_field(frame: &mut Frame, field: &Field, area: Rect) {
    if area.is_empty() {
        return;
    }
    let cursor = field.before_cursor().width() as u16;
    let scroll = (cursor + 1).saturating_sub(area.width);
    if !field.text.is_empty() {
        let text = Paragraph::new(field.text.as_str()).scroll((0, scroll));
        frame.render_widget(text, area);
    }
    frame.set_cursor_position((area.x + cursor - scroll, area.y));
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let hints = match (&app.prompt, &app.popup) {
        (Some(prompt), _) => {
            let esc = match &prompt.vim {
                Some(vim) if !vim.normal => "Normal mode",
                _ => "Cancel",
            };
            vec![("enter".into(), "OK"), ("esc".into(), esc)]
        }
        (None, Some(Popup::Move(_))) => vec![("enter".into(), "Move"), ("esc".into(), "Cancel")],
        (None, Some(Popup::Find(_))) => vec![("enter".into(), "Open"), ("esc".into(), "Cancel")],
        (None, Some(Popup::Confirm(_))) => vec![("y".into(), "Yes"), ("n".into(), "No")],
        (None, Some(_)) => vec![("esc".into(), "Close")],
        (None, None) => app.keys.footer(app.selection().is_some()),
    };
    let mut spans = Spans::new();
    for (key, label) in hints {
        spans.push(Span::styled(
            format!(" {key}"),
            Style::new().fg(AMBER).bold(),
        ));
        spans.push(Span::styled(format!(" {label} "), Style::new().fg(MUTED)));
    }
    put(frame.buffer_mut(), area, area.x + 1, area.y, spans);
}

// -- pop-ups ----------------------------------------------------------------------

fn dim(buffer: &mut Buffer, area: Rect) {
    for position in area.positions() {
        let cell = &mut buffer[position];
        cell.fg = style::blend(BG, cell.fg, 70);
        cell.bg = style::blend(BG, cell.bg, 70);
    }
}

/// An empty panel in the middle of the screen; returns the space inside it.
fn panel(frame: &mut Frame, screen: Rect, width: u16, height: u16) -> Rect {
    let area = screen.centered(
        Constraint::Length(width.min(screen.width)),
        Constraint::Length(height.min(screen.height)),
    );
    frame.render_widget(Clear, area);
    let frame_line = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(FAINT))
        .style(Style::new().bg(BG).fg(FG));
    frame.render_widget(frame_line, area);
    area.inner(Margin::new(3, 1))
}

/// A text field below the heading of a panel, with a hint while it is empty.
fn draw_entry(frame: &mut Frame, inner: Rect, field: &Field, hint: &'static str) {
    let entry = Rect {
        y: inner.y + 2,
        height: inner.height.saturating_sub(2).min(1),
        ..inner
    };
    if field.text.is_empty() {
        let hint = Span::styled(hint, Style::new().fg(FAINT));
        put(frame.buffer_mut(), entry, entry.x, entry.y, vec![hint]);
    }
    draw_field(frame, field, entry);
}

fn draw_prompt(frame: &mut Frame, prompt: &Prompt, screen: Rect) {
    let inner = panel(frame, screen, 90, 5);
    let question = Span::styled(prompt.question.clone(), Style::new().fg(MUTED));
    let question = style::truncate(vec![question], inner.width as usize);
    put(frame.buffer_mut(), inner, inner.x, inner.y, question);
    if prompt.vim.as_ref().is_some_and(|v| v.normal) {
        let mode = Span::styled(" NORMAL", Style::new().fg(AMBER).bold());
        let x = inner.right().saturating_sub(mode.width() as u16);
        put(frame.buffer_mut(), inner, x, inner.y, vec![mode]);
    }
    draw_entry(frame, inner, &prompt.field, prompt.placeholder);
}

fn draw_popup(frame: &mut Frame, app: &mut App, screen: Rect) {
    match &mut app.popup {
        Some(Popup::Help) => draw_help(frame, &app.keys, screen),
        Some(Popup::Confirm(confirm)) => {
            let question = match confirm {
                Confirm::LogCompleted => "Move everything done to the Logbook?".into(),
                Confirm::DeleteHeading { heading, todos } => {
                    let keep = match todos {
                        1 => "Its to-do stays".into(),
                        n => format!("Its {n} to-dos stay"),
                    };
                    let title = style::truncate(vec![Span::raw(heading.title.clone())], 30);
                    let title: String = title.iter().map(|s| s.content.as_ref()).collect();
                    format!("Delete heading '{title}'? {keep}.")
                }
            };
            let inner = panel(frame, screen, (question.width() as u16 + 6).max(52), 5);
            let question = vec![Span::raw(question)];
            put(frame.buffer_mut(), inner, inner.x, inner.y, question);
            let answers = vec![
                Span::styled("y", Style::new().fg(AMBER).bold()),
                Span::raw(" Yes   "),
                Span::styled("n", Style::new().fg(AMBER).bold()),
                Span::raw(" No"),
            ];
            put(frame.buffer_mut(), inner, inner.x, inner.y + 2, answers);
        }
        Some(Popup::Details { item, scroll }) => {
            let lines = card(item, &app.snapshot, &app.sources);
            let height = wrapped_height(&lines, 74) as u16 + 2;
            let inner = panel(frame, screen, 80, height.min(screen.height * 4 / 5));
            *scroll = scrolled(frame.buffer_mut(), inner, lines, *scroll);
        }
        Some(Popup::Move(picker)) => draw_move(frame, picker, screen),
        Some(Popup::Find(finder)) => draw_find(frame, finder, screen),
        None => {}
    }
}

fn draw_help(frame: &mut Frame, keymap: &keys::Keymap, screen: Rect) {
    let rows = |column: &[keys::Section]| {
        column.iter().map(|s| s.rows.len() + 1).sum::<usize>() + column.len() - 1
    };
    let height = keys::HELP.iter().map(|c| rows(c)).max().unwrap_or(0) as u16 + 2;
    let keys_width = |column: &[keys::Section]| {
        let rows = column.iter().flat_map(|s| s.rows);
        rows.map(|r| keymap.row_keys(r.0).width())
            .max()
            .unwrap_or(0)
    };
    // Your own keys can be wider than the default ones.
    let second = (keys_width(keys::HELP[0]) + 36).max(44) as u16;
    let inner = panel(frame, screen, second + 52, height);
    let buffer = frame.buffer_mut();
    for (n, column) in keys::HELP.iter().enumerate() {
        let entries = || column.iter().flat_map(|s| s.rows);
        let keys_width = keys_width(column);
        let text_width = entries().map(|r| r.1.width()).max().unwrap_or(0);
        let x = inner.x + 1 + n as u16 * second;
        let text_x = x + keys_width as u16 + 2;
        let mut y = inner.y;
        for (s, section) in column.iter().enumerate() {
            if s > 0 {
                y += 1;
            }
            let title = Span::styled(section.title, Style::new().fg(MUTED).bold());
            put(buffer, inner, text_x, y, vec![title]);
            y += 1;
            for (names, text, things) in section.rows {
                let key = keymap.row_keys(names);
                let key =
                    Span::styled(format!("{key:>keys_width$}"), Style::new().fg(AMBER).bold());
                put(buffer, inner, x, y, vec![key]);
                put(buffer, inner, text_x, y, vec![Span::raw(*text)]);
                let things = Span::styled(*things, Style::new().fg(FAINT));
                put(
                    buffer,
                    inner,
                    text_x + text_width as u16 + 2,
                    y,
                    vec![things],
                );
                y += 1;
            }
        }
    }
}

fn draw_move(frame: &mut Frame, picker: &MovePicker, screen: Rect) {
    let matches = picker.matches();
    let height = (matches.len().min(20) as u16 + 6).min(screen.height * 4 / 5);
    let inner = panel(frame, screen, 60, height);
    let muted = Style::new().fg(MUTED);
    let what = match &picker.items[..] {
        [item] => item.title.clone(),
        items => format!("{} to-dos", items.len()),
    };
    let title = style::truncate(
        vec![Span::styled(what, Style::new().bold())],
        (inner.width as usize).saturating_sub(9),
    );
    let mut heading = vec![Span::styled("Move ", muted)];
    heading.extend(title);
    heading.push(Span::styled(" to…", muted));
    put(frame.buffer_mut(), inner, inner.x, inner.y, heading);
    let rows = matches
        .iter()
        .map(|d| style::destination(&d.key, &d.name, &d.area, d.progress));
    let hint = "Type to filter";
    draw_picker(frame, inner, &picker.filter, hint, picker.selected, rows);
}

fn draw_find(frame: &mut Frame, finder: &Finder, screen: Rect) {
    // Always the same size, so it doesn't jump around while you type.
    let inner = panel(frame, screen, 90, 26.min(screen.height * 4 / 5));
    let heading = Span::styled("Quick Find", Style::new().fg(MUTED));
    put(frame.buffer_mut(), inner, inner.x, inner.y, vec![heading]);
    let rows = finder.found.iter().map(style::found);
    let hint = "To-dos, projects, areas, headings, tags, notes…";
    draw_picker(frame, inner, &finder.query, hint, finder.selected, rows);
}

/// A line to type in, and below it the rows to pick from.
fn draw_picker(
    frame: &mut Frame,
    inner: Rect,
    field: &Field,
    hint: &'static str,
    selected: usize,
    rows: impl ExactSizeIterator<Item = Spans>,
) {
    draw_entry(frame, inner, field, hint);
    let list = Rect {
        y: inner.y + 4,
        height: inner.height.saturating_sub(4),
        ..inner
    };
    let buffer = frame.buffer_mut();
    let scroll = follow(0, selected, list.height as usize, rows.len());
    for (y, (n, row)) in (list.y..list.bottom()).zip(rows.enumerate().skip(scroll)) {
        if n == selected {
            // Reaches into the margin, so the bar isn't on the icon.
            let wide = Rect {
                x: list.x.saturating_sub(2),
                width: list.width + 4,
                ..list
            };
            select(buffer, wide.intersection(buffer.area), y, true);
        }
        let row = style::truncate(row, list.width as usize);
        put(buffer, list, list.x, y, row);
    }
}

fn draw_toast(frame: &mut Frame, toast: &Toast, screen: Rect) {
    let width = screen.width.min(60).min((screen.width / 2).max(30));
    let text = Text::from(toast.text.as_str());
    let lines = wrapped_height(&text.lines, width.saturating_sub(3).max(1)) as u16;
    let height = (lines + 2).min(screen.height);
    let area = Rect {
        x: screen.right().saturating_sub(width + 1),
        y: screen.bottom().saturating_sub(height),
        width,
        height,
    }
    .intersection(screen);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::new().style(Style::new().bg(style::TOAST).fg(FG)),
        area,
    );
    let colour = match toast.level {
        Level::Info => style::GREEN,
        Level::Warning => style::YELLOW,
        Level::Error => RED,
    };
    let bar = Rect {
        width: area.width.min(1),
        ..area
    };
    frame.render_widget(Block::new().style(Style::new().bg(colour)), bar);
    let inner = Rect {
        x: area.x + 2,
        y: area.y + 1,
        width: area.width.saturating_sub(3),
        height: area.height.saturating_sub(2),
    };
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
}
