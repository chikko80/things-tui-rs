use std::process::ExitCode;

use things_rs::writes::SystemSender;
use things_rs::{keys, model, runtime, style};

const HELP: &str = "Terminal UI for Things 3.

Usage: things-rs [--popup | --help | --version | --keys]

Press ? in the app for the keys. To change some, put lines like 'new = o n' in
~/.config/things-tui-rs/keys.conf; --keys prints all commands and default keys.

With --popup, esc quits too when there is nothing to cancel, for running it in
a floating window.

Environment:
  THINGSDB               path to the Things database, if it isn't in the usual place
  THINGS_TUI_ICONS=nerd  use Nerd Font icons";

fn main() -> ExitCode {
    let mut popup = false;
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("--popup") => popup = true,
        Some("--version" | "-V") => {
            println!("things-rs {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--keys") => {
            print!("{}", keys::defaults());
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("Unknown argument: {other}\n\n{HELP}");
            return ExitCode::from(2);
        }
    }
    let keymap = match keys::load() {
        Ok(keymap) => keymap,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(on) = keymap.nerd_icons {
        style::use_nerd_icons(on);
    }
    let Some(path) = model::database_path() else {
        eprintln!(
            "Couldn't find the Things 3 database. This runs on the Mac where Things is \
             installed; set THINGSDB if the database lives somewhere unusual."
        );
        return ExitCode::FAILURE;
    };
    match runtime::run(path, keymap, Box::new(SystemSender::default()), popup) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("things-rs: {e}");
            ExitCode::FAILURE
        }
    }
}
