use std::process::ExitCode;

use things_rs::writes::SystemSender;
use things_rs::{model, runtime};

const HELP: &str = "Terminal UI for Things 3.

Usage: things-rs [--help | --version]

Press ? in the app for the keys.

Environment:
  THINGSDB               path to the Things database, if it isn't in the usual place
  THINGS_TUI_ICONS=nerd  use Nerd Font icons";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("--version" | "-V") => {
            println!("things-rs {}", env!("CARGO_PKG_VERSION"));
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
    let Some(path) = model::database_path() else {
        eprintln!(
            "Couldn't find the Things 3 database. This runs on the Mac where Things is \
             installed; set THINGSDB if the database lives somewhere unusual."
        );
        return ExitCode::FAILURE;
    };
    match runtime::run(path, Box::new(SystemSender)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("things-rs: {e}");
            ExitCode::FAILURE
        }
    }
}
