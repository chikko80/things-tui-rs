//! Threads and the main loop. Reading the keyboard, reading the database and
//! sending changes each have their own thread; the main one only draws and
//! sleeps until one of them has something to say.

use std::io::{self, BufWriter, Stdout, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event,
};
use ratatui::crossterm::terminal::{
    BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};
use ratatui::crossterm::{cursor, execute, queue};

use crate::app::{App, Level};
use crate::editor;
use crate::edits::HOLD;
use crate::keys::Keymap;
use crate::model::{self, Snapshot};
use crate::state;
use crate::ui;
use crate::writes::{self, Write as Change};

const POLL: Duration = Duration::from_secs(1);
/// How often to look while waiting for Things to save a change.
const WATCH_POLL: Duration = Duration::from_millis(50);

pub enum Message {
    /// All that was typed since the last time.
    Input(Vec<Event>),
    InputClosed,
    Loaded(Arc<Snapshot>),
    Failed(String),
    WriteFailed(String),
}

enum Request {
    Reload,
    /// A change was sent: look often for a while, then read once more.
    Watch,
}

/// Changes whenever Things saves, or the day does (that moves items between lists).
type Stamp = ([Option<SystemTime>; 2], chrono::NaiveDate);

fn stamp(files: &[PathBuf; 2]) -> Stamp {
    let modified = |path: &PathBuf| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    ([modified(&files[0]), modified(&files[1])], model::today())
}

/// Load the database now, on request, and whenever it changes. Keeps one
/// read-only connection open.
fn loader(path: &Path, requests: Receiver<Request>, out: Sender<Message>) {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    let files = [path.to_path_buf(), PathBuf::from(wal)];
    let mut connection = None;
    let mut seen = None;
    let mut asked = false;
    let mut watch_until: Option<Instant> = None;
    loop {
        let now = stamp(&files);
        if watch_until.is_some_and(|until| until <= Instant::now()) {
            watch_until = None;
            asked = true;
        }
        if std::mem::take(&mut asked) || seen != Some(now) {
            seen = Some(now);
            let result = match connection.take() {
                Some(open) => Ok(open),
                None => model::open(path),
            }
            .and_then(|open| {
                let snapshot = Snapshot::load(&open)?;
                connection = Some(open);
                Ok(snapshot)
            });
            let message = match result {
                Ok(snapshot) => Message::Loaded(Arc::new(snapshot)),
                Err(e) => Message::Failed(format!("Couldn't read Things: {e}")),
            };
            if out.send(message).is_err() {
                return;
            }
        }
        let wait = if watch_until.is_some() {
            WATCH_POLL
        } else {
            POLL
        };
        match requests.recv_timeout(wait) {
            Ok(Request::Reload) => asked = true,
            Ok(Request::Watch) => watch_until = Some(Instant::now() + HOLD),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Send changes one at a time, in order.
fn writer(
    things: &dyn writes::Sender,
    changes: Receiver<Change>,
    requests: Sender<Request>,
    out: Sender<Message>,
) {
    for change in changes {
        let text = Some(editor::path()).filter(|p| change.from_editor() && p.exists());
        match (things.send(&change), text) {
            (Ok(()), None) => {}
            (Ok(()), Some(path)) => {
                let _ = std::fs::remove_file(path);
            }
            (Err(e), text) => {
                let text = text.map(|p| format!(". Your text is in {}", p.display()));
                let error = e + &text.unwrap_or_default();
                let _ = out.send(Message::WriteFailed(error));
            }
        }
        let _ = requests.send(Request::Watch);
    }
}

/// Reads on only once the main thread is `ready`: what is typed in the user's
/// editor isn't for us.
fn keyboard(out: Sender<Message>, ready: Receiver<()>) {
    while let Ok(events) = typed() {
        if out.send(Message::Input(events)).is_err() || ready.recv().is_err() {
            return;
        }
    }
    let _ = out.send(Message::InputClosed);
}

/// Wait for a key, and take all others that are there already.
fn typed() -> io::Result<Vec<Event>> {
    let mut events = vec![event::read()?];
    while event::poll(Duration::ZERO)? {
        events.push(event::read()?);
    }
    Ok(events)
}

type Screen = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

fn enter() -> io::Result<Screen> {
    enable_raw_mode()?;
    let mut out = BufWriter::with_capacity(1 << 16, io::stdout());
    execute!(
        out,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    Terminal::new(CrosstermBackend::new(out))
}

pub fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        cursor::SetCursorStyle::DefaultUserShape,
        cursor::Show
    );
}

/// Puts the terminal back however `run` ends.
struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        restore();
    }
}

pub fn run(
    path: PathBuf,
    keys: Keymap,
    things: Box<dyn writes::Sender>,
    esc_quits: bool,
) -> io::Result<()> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Whichever thread it was, don't carry on half alive.
        restore();
        hook(info);
        std::process::exit(101);
    }));

    let (out, messages) = channel();
    let (reload, requests) = channel();
    let (changes, queue) = channel();
    let (handled, ready) = channel();
    let (loaded, failed) = (out.clone(), out.clone());
    thread::spawn(move || loader(&path, requests, loaded));
    let after_write = reload.clone();
    thread::spawn(move || writer(&*things, queue, after_write, failed));

    let _guard = Guard;
    let mut screen = enter()?;
    thread::spawn(move || keyboard(out, ready));

    let mut app = App::new(Arc::default());
    app.loading = true;
    app.keys = keys;
    app.esc_quits = esc_quits;
    let folds_file = state::path("folded-areas");
    if let Some(file) = &folds_file {
        app.folded = state::load_folds(file);
    }
    let page_file = state::path("last-page");
    if let Some(page) = page_file.as_deref().and_then(state::load_page) {
        app.start_at(page);
    }
    let mut page = app.current.clone();
    let mut dirty = true;
    while !app.quit {
        if dirty {
            render(&mut screen, &mut app)?;
            dirty = false;
        }
        let message = match &app.toast {
            Some(toast) => {
                let wait = toast.until.saturating_duration_since(Instant::now());
                messages.recv_timeout(wait)
            }
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut typed = false;
        match message {
            // Take everything that is waiting before drawing once, so a held
            // key can't fall behind.
            Ok(message) => {
                for message in std::iter::once(message).chain(messages.try_iter()) {
                    typed |= matches!(message, Message::Input(_));
                    dirty |= receive(&mut app, message);
                    if app.quit {
                        break;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if let Some(edit) = app.wants_edit.take() {
            let command = editor::command(app.keys.editor.as_deref());
            restore();
            let path = editor::path();
            let result = editor::edit(&command, &path, &edit.text);
            screen = enter()?;
            // What Things saved in the meantime.
            for message in messages.try_iter() {
                receive(&mut app, message);
            }
            let needed = match result {
                Ok(text) => app.edited(edit, text),
                Err(e) => {
                    app.notify(Level::Error, e);
                    false
                }
            };
            if !needed {
                let _ = std::fs::remove_file(path);
            }
            dirty = true;
        }
        if typed {
            let _ = handled.send(());
        }
        dirty |= app.expire_toast();
        for change in app.outbox.drain(..) {
            let _ = changes.send(change);
        }
        if std::mem::take(&mut app.folds_changed)
            && let Some(file) = &folds_file
            && let Err(e) = state::save_folds(file, &app.folded)
        {
            app.notify(Level::Error, format!("Couldn't remember the folds: {e}"));
            dirty = true;
        }
        // Right away and not when quitting: closing the window kills the app.
        if app.current != page {
            page = app.current.clone();
            if let Some(file) = &page_file
                && let Err(e) = state::save_page(file, &page)
            {
                app.notify(Level::Error, format!("Couldn't remember the list: {e}"));
                dirty = true;
            }
        }
        if std::mem::take(&mut app.wants_reload) {
            let _ = reload.send(Request::Reload);
        }
    }
    Ok(())
}

fn receive(app: &mut App, message: Message) -> bool {
    match message {
        Message::Input(events) => {
            let mut dirty = false;
            for event in events {
                dirty |= app.handle(event);
                if app.quit || app.wants_edit.is_some() {
                    break;
                }
            }
            return dirty;
        }
        Message::InputClosed => app.quit = true,
        Message::Loaded(snapshot) => app.set_snapshot(snapshot),
        Message::Failed(text) => app.notify(Level::Error, text),
        Message::WriteFailed(text) => app.write_failed(text),
    }
    true
}

fn render(screen: &mut Screen, app: &mut App) -> io::Result<()> {
    let vim = app.prompt.as_ref().and_then(|p| p.vim.as_ref());
    let shape = match vim {
        None => cursor::SetCursorStyle::DefaultUserShape,
        Some(vim) if vim.normal => cursor::SetCursorStyle::SteadyBlock,
        Some(_) => cursor::SetCursorStyle::SteadyBar,
    };
    queue!(screen.backend_mut(), BeginSynchronizedUpdate, shape)?;
    screen.draw(|frame| ui::draw(frame, app))?;
    queue!(screen.backend_mut(), EndSynchronizedUpdate)?;
    screen.backend_mut().flush()
}
