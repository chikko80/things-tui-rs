//! Changes, sent through the Things URL scheme, which doesn't report back, so
//! "sent" is all we ever know. What it can't do goes through AppleScript.

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;

use crate::model::{Check, Item, Kind, Link, Snapshot, Start, Status, today};
use crate::server;

/// An item for the server: its type and ID.
pub type Entry = (&'static str, String);

pub fn entry(item: &Item) -> Entry {
    let kind = match item.kind {
        Kind::Todo => "to-do",
        Kind::Project => "project",
        Kind::Heading => "heading",
    };
    (kind, item.uuid.clone())
}

/// Something to tell Things.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Url(String),
    /// Move a to-do or project to the Trash.
    Trash(Kind, String),
    /// Move everything that is done to the Logbook.
    LogCompleted,
    /// Put items, in this order, right before or after another one in a list.
    Reorder {
        items: Vec<Entry>,
        before: bool,
        neighbour: Entry,
        list: ListName,
    },
    /// Put to-dos of a project under one of its headings, or under none.
    Under {
        items: Vec<Entry>,
        heading: Option<String>,
        project: String,
    },
    /// A new heading at the top of a project.
    Heading {
        title: String,
        project: String,
    },
    /// Delete a heading for good; its to-dos go to the heading above.
    DeleteHeading(String),
    /// Bring a deleted heading back to the top of its project, with its to-dos.
    RestoreHeading {
        title: String,
        project: String,
        todos: Vec<Entry>,
    },
    /// Put headings above the others in their project.
    ToTop {
        headings: Vec<Entry>,
        project: String,
    },
    /// Set an item back to what it was, or to what the URL scheme can't.
    Restore {
        item: Entry,
        attributes: Vec<(&'static str, Value)>,
    },
    ToInbox(String),
    /// A new to-do like another one. Until Things gives it an ID it goes by `id`.
    Copy {
        id: String,
        attributes: Vec<(&'static str, Value)>,
    },
}

/// A value for the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Texts(Vec<String>),
    Yes(bool),
    Checklist(Vec<Check>),
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::Text(text)
    }
}

impl From<Vec<String>> for Value {
    fn from(texts: Vec<String>) -> Self {
        Value::Texts(texts)
    }
}

impl From<bool> for Value {
    fn from(yes: bool) -> Self {
        Value::Yes(yes)
    }
}

impl Value {
    fn json(&self) -> String {
        match self {
            Value::Text(text) => json(text),
            Value::Texts(texts) => {
                let texts: Vec<String> = texts.iter().map(|t| json(t)).collect();
                format!("[{}]", texts.join(","))
            }
            Value::Yes(yes) => yes.to_string(),
            Value::Checklist(checks) => {
                let one = |c: &Check| {
                    let canceled = match c.status {
                        Status::Canceled => r#","canceled":true"#,
                        _ => "",
                    };
                    format!(
                        r#"{{"type":"checklist-item","attributes":{{"title":{},"completed":{}{canceled}}}}}"#,
                        json(&c.title),
                        c.status == Status::Completed
                    )
                };
                let checks: Vec<String> = checks.iter().map(one).collect();
                format!("[{}]", checks.join(","))
            }
        }
    }
}

/// A list as the server calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListName {
    Builtin(&'static str),
    Project(String),
    Area(String),
}

impl Write {
    /// Has text from the editor, which mustn't get lost.
    pub fn from_editor(&self) -> bool {
        let typed = |name: &str| matches!(name, NOTES | CHECKLIST);
        matches!(self, Write::Restore { attributes, .. } if attributes.iter().any(|a| typed(a.0)))
    }
}

/// Passes changes to Things. Tests replace it, so they can't reach the real app.
pub trait Sender: Send {
    fn send(&self, write: &Write) -> Result<(), String>;
}

#[derive(Default)]
pub struct SystemSender {
    /// The real IDs of the copies made.
    copies: RefCell<HashMap<String, String>>,
}

impl Sender for SystemSender {
    fn send(&self, write: &Write) -> Result<(), String> {
        let write = &resolve(write, &self.copies.borrow());
        match write {
            Write::Copy { id, attributes } => {
                let answer = server::ask("CreateOrUpdateItems", &copy_of(id, attributes))?;
                let real =
                    server::assigned(&answer, id).ok_or("Things didn't say what it added")?;
                self.copies.borrow_mut().insert(id.clone(), real);
                Ok(())
            }
            Write::Url(url) => Self::open(url),
            Write::Trash(kind, uuid) => Self::trash(*kind, uuid),
            Write::Reorder {
                items,
                before,
                neighbour,
                list,
            } => server::call("ReorderItems", &reorder(items, *before, neighbour, list)),
            Write::Under {
                items,
                heading,
                project,
            } => server::call(
                "CreateOrUpdateItems",
                &put_under(items, heading.as_deref(), project),
            ),
            Write::Heading { title, project } => {
                server::call("CreateOrUpdateItems", &new_heading(title, project))
            }
            Write::DeleteHeading(uuid) => server::call("DeleteItems", &delete_heading(uuid)),
            Write::RestoreHeading {
                title,
                project,
                todos,
            } => server::call(
                "CreateOrUpdateItems",
                &restore_heading(title, project, todos),
            ),
            Write::ToTop { headings, project } => {
                server::call("ReorderItems", &to_top(headings, project))
            }
            Write::Restore { item, attributes } => {
                server::call("CreateOrUpdateItems", &restore(item, attributes))
            }
            Write::ToInbox(uuid) => {
                Self::script("move to do id (item 1 of argv) to list \"Inbox\"", &[uuid])
            }
            Write::LogCompleted => Self::script("log completed now", &[]),
        }
    }
}

/// `write` with the real IDs of copies.
pub fn resolve(write: &Write, copies: &HashMap<String, String>) -> Write {
    let mut write = write.clone();
    let real = |uuid: &mut String| {
        if let Some(real) = copies.get(uuid) {
            *uuid = real.clone();
        }
    };
    match &mut write {
        Write::Reorder {
            items, neighbour, ..
        } => {
            items.iter_mut().for_each(|(_, uuid)| real(uuid));
            real(&mut neighbour.1);
        }
        Write::Trash(_, uuid) => real(uuid),
        Write::Restore { item, .. } => real(&mut item.1),
        // The rest is only done to items that already have their ID.
        _ => {}
    }
    write
}

impl SystemSender {
    fn trash(kind: Kind, uuid: &str) -> Result<(), String> {
        let class = if kind == Kind::Project {
            "project"
        } else {
            "to do"
        };
        // The ID is an argument, never part of the script.
        Self::script(&format!("delete {class} id (item 1 of argv)"), &[uuid])
    }

    fn script(command: &str, args: &[&str]) -> Result<(), String> {
        let tell = format!("tell application \"Things3\" to {command}");
        let result = Command::new("/usr/bin/osascript")
            .args(["-e", "on run argv", "-e", &tell, "-e", "end run"])
            .args(args)
            .output();
        match result {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => {
                let error = String::from_utf8_lossy(&output.stderr);
                Err(format!("Things couldn't do it: {}", error.trim()))
            }
            Err(e) => Err(format!("Couldn't run osascript: {e}")),
        }
    }

    fn open(url: &str) -> Result<(), String> {
        // -g keeps Things in the background. The URL holds the token, so it
        // must not end up in an error message.
        match Command::new("/usr/bin/open").args(["-g", url]).output() {
            Ok(output) if output.status.success() => Ok(()),
            Ok(_) => Err("Things didn't accept the change".into()),
            Err(e) => Err(format!("Couldn't open Things: {e}")),
        }
    }
}

/// The arguments of `CreateOrUpdateItems` for a new heading.
pub fn new_heading(title: &str, project: &str) -> String {
    format!(
        r#"{{"items":[{{"type":"heading","attributes":{{"title":{},"list-id":"{project}"}}}}]}}"#,
        json(title)
    )
}

/// The arguments of `DeleteItems` for a heading.
pub fn delete_heading(uuid: &str) -> String {
    format!(r#"{{"items":[{{"type":"heading","id":"{uuid}"}}]}}"#)
}

/// The arguments of `CreateOrUpdateItems` to set an item back.
pub fn restore(item: &Entry, attributes: &[(&str, Value)]) -> String {
    with_attributes(item, "update", attributes)
}

/// The arguments of `CreateOrUpdateItems` for a copy of a to-do.
pub fn copy_of(id: &str, attributes: &[(&str, Value)]) -> String {
    with_attributes(&("to-do", id.into()), "create", attributes)
}

fn with_attributes((kind, id): &Entry, operation: &str, attributes: &[(&str, Value)]) -> String {
    let attributes: Vec<String> = attributes
        .iter()
        .map(|(name, value)| format!(r#""{name}":{}"#, value.json()))
        .collect();
    let attributes = attributes.join(",");
    format!(
        r#"{{"items":[{{"type":"{kind}","id":"{id}","operation":"{operation}","attributes":{{{attributes}}}}}]}}"#
    )
}

/// Make the to-do `item`, which only we know yet.
pub fn copy(item: &Item) -> Write {
    let mut attributes = vec![
        ("title", item.title.clone().into()),
        notes(&item.notes),
        ("tags", item.tags.clone().into()),
        checklist(&item.checklist),
    ];
    if let Some(day) = item.deadline {
        attributes.push(("deadline", day.to_string().into()));
    }
    // Without these it goes to the Inbox.
    if item.start != Start::Inbox {
        attributes.extend([("when", when(item).into()), parent(item)]);
    }
    Write::Copy {
        id: item.uuid.clone(),
        attributes,
    }
}

const NOTES: &str = "notes";
const CHECKLIST: &str = "checklist-items";

pub fn notes(text: &str) -> (&'static str, Value) {
    (NOTES, Value::Text(text.into()))
}

pub fn checklist(checks: &[Check]) -> (&'static str, Value) {
    (CHECKLIST, Value::Checklist(checks.into()))
}

/// The heading, project or area an item is in, for the server.
pub fn parent(item: &Item) -> (&'static str, Value) {
    match &item.heading {
        Some(heading) => ("heading-id", heading.uuid.clone().into()),
        None => {
            let list = item.project.as_ref().or(item.area.as_ref());
            let uuid = list.map_or(String::new(), |l| l.uuid.clone());
            ("list-id", uuid.into())
        }
    }
}

/// When an item is planned, for the server.
pub fn when(item: &Item) -> String {
    let Some(date) = item.start_date else {
        return match item.start {
            Start::Someday => "someday".into(),
            _ => "anytime".into(),
        };
    };
    let day = match date > today() {
        true => date.to_string(),
        false if item.evening => "evening".into(),
        false => today().to_string(),
    };
    match &item.reminder {
        Some(time) => format!("{day}@{time}"),
        None => day,
    }
}

/// The arguments of `CreateOrUpdateItems` for a heading with to-dos that
/// already exist. `again` stands for its ID, which Things makes up.
pub fn restore_heading(title: &str, project: &str, todos: &[Entry]) -> String {
    let heading = format!(
        r#"{{"type":"heading","id":"again","attributes":{{"title":{},"list-id":"{project}"}}}}"#,
        json(title)
    );
    let todos = todos.iter().map(|(kind, id)| {
        format!(
            r#"{{"type":"{kind}","id":"{id}","operation":"update","attributes":{{"heading-id":"again"}}}}"#
        )
    });
    let items: Vec<String> = std::iter::once(heading).chain(todos).collect();
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

/// The arguments of `ReorderItems` to put headings on top.
pub fn to_top(headings: &[Entry], project: &str) -> String {
    let one = |(kind, id): &Entry| format!(r#"{{"type":"{kind}","id":"{id}"}}"#);
    let headings: Vec<String> = headings.iter().map(one).collect();
    format!(
        r#"{{"items":[{}],"position":"top","list":{{"type":"project","id":"{project}"}}}}"#,
        headings.join(",")
    )
}

/// The arguments of `CreateOrUpdateItems` to put to-dos under a heading.
pub fn put_under(items: &[Entry], heading: Option<&str>, project: &str) -> String {
    let place = match heading {
        Some(heading) => format!(r#""heading-id":"{heading}""#),
        None => format!(r#""list-id":"{project}""#),
    };
    let one = |(kind, id): &Entry| {
        format!(r#"{{"type":"{kind}","id":"{id}","operation":"update","attributes":{{{place}}}}}"#)
    };
    let items: Vec<String> = items.iter().map(one).collect();
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

/// `text` as a JSON string.
fn json(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The arguments of `ReorderItems`. IDs only have letters and digits, so they
/// need no escaping.
pub fn reorder(items: &[Entry], before: bool, neighbour: &Entry, list: &ListName) -> String {
    let typed = |kind: &str, id: &str| format!(r#"{{"type":"{kind}","id":"{id}"}}"#);
    let one = |(kind, id): &Entry| typed(kind, id);
    let side = if before { "before" } else { "after" };
    let list = match list {
        ListName::Builtin(name) => format!(r#""{name}""#),
        ListName::Project(id) => typed("project", id),
        ListName::Area(id) => typed("area", id),
    };
    format!(
        r#"{{"items":[{}],"position":{{"{side}":{}}},"list":{list}}}"#,
        items.iter().map(one).collect::<Vec<_>>().join(","),
        one(neighbour)
    )
}

type Params<'a> = Vec<(&'a str, String)>;

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn url(command: &str, params: &[(&str, String)]) -> String {
    let query: Vec<String> = params
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect();
    format!("things:///{command}?{}", query.join("&"))
}

/// One change to a to-do or project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Title(String),
    When(String),
    Deadline(String),
    Tags(Vec<String>),
    /// These two go out as `Write::Restore`: a link can't be that long.
    Notes(String),
    Checklist(Vec<Check>),
    Completed(bool),
    Canceled,
    MoveTo(String),
    /// Under a heading of a project, or under none. Goes out as `Write::Under`.
    Under {
        heading: Option<Link>,
        project: String,
    },
    Duplicate,
    Trash,
}

impl Change {
    /// `None` if the URL scheme can't do it.
    fn param(&self) -> Option<(&'static str, String)> {
        Some(match self {
            Change::Title(title) => ("title", title.clone()),
            Change::When(when) => ("when", when.clone()),
            Change::Deadline(day) => ("deadline", day.clone()),
            Change::Tags(tags) => ("tags", tags.join(",")),
            Change::Completed(done) => ("completed", done.to_string()),
            Change::Canceled => ("canceled", "true".into()),
            Change::MoveTo(uuid) => ("list-id", uuid.clone()),
            Change::Duplicate => ("duplicate", "true".into()),
            Change::Trash | Change::Under { .. } | Change::Notes(_) | Change::Checklist(_) => {
                return None;
            }
        })
    }

    /// Things ignores these for the template of a repeating item.
    fn needs_occurrence(&self) -> bool {
        matches!(
            self,
            Change::When(_)
                | Change::Deadline(_)
                | Change::Completed(_)
                | Change::Canceled
                | Change::Trash
        )
    }
}

pub fn update(snapshot: &Snapshot, item: &Item, change: &Change) -> Result<Write, String> {
    if item.template && change.needs_occurrence() {
        return Err(format!(
            "'{}' is a repeating item: upcoming repeats can't be completed, canceled, \
             rescheduled or deleted until Things creates them on their start date. Change the repeat in \
             the Things app instead.",
            item.title
        ));
    }
    let command = match item.kind {
        Kind::Todo => "update",
        Kind::Project => "update-project",
        Kind::Heading => return Err("Only to-dos and projects can be changed this way".into()),
    };
    let set = |attribute| {
        Ok(Write::Restore {
            item: entry(item),
            attributes: vec![attribute],
        })
    };
    let param = match (change.param(), change) {
        (Some(param), _) => param,
        (None, Change::Trash) => return Ok(Write::Trash(item.kind, item.uuid.clone())),
        (None, Change::Notes(text)) => return set(notes(text)),
        (None, Change::Checklist(checks)) => return set(checklist(checks)),
        (None, _) => return Err("This can't be sent as a link".into()),
    };
    let token = snapshot.settings.token.clone().ok_or(
        "Things needs a token for changes. In Things → Settings → General, turn on Enable \
         Things URLs, click Manage and generate one.",
    )?;
    let params = [("id", item.uuid.clone()), param, ("auth-token", token)];
    Ok(Write::Url(url(command, &params)))
}

/// Where a new to-do goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Inbox,
    When(&'static str),
    List(String),
    Heading { heading: String, project: String },
}

/// The parameters of a new to-do or project.
fn named<'a>(title: &str, tags: &[String]) -> Params<'a> {
    let mut params: Params = vec![("title", title.into())];
    if !tags.is_empty() {
        params.push(("tags", tags.join(",")));
    }
    params
}

pub fn add_todo(title: &str, tags: &[String], target: &Target) -> String {
    let mut params = named(title, tags);
    match target {
        Target::Inbox => {}
        Target::When(when) => params.push(("when", when.to_string())),
        Target::List(uuid) => params.push(("list-id", uuid.clone())),
        Target::Heading { heading, project } => {
            params.push(("list-id", project.clone()));
            params.push(("heading-id", heading.clone()));
        }
    }
    url("add", &params)
}

pub fn add_project(title: &str, tags: &[String], area: &str) -> String {
    let mut params = named(title, tags);
    params.push(("area-id", area.into()));
    url("add-project", &params)
}

pub fn show(id: &str) -> String {
    url("show", &[("id", id.into())])
}

pub fn search(query: &str) -> String {
    url("search", &[("query", query.into())])
}
