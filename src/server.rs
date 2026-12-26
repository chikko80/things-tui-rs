//! Talks to the local MCP server in Things 3.26 and newer. It can do what the
//! URL scheme and AppleScript can't, such as changing the order of a list.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

/// Part of the app. It connects its input and output to the server.
const CLIENT: &str = "/Applications/Things3.app/Contents/MacOS/thingscli";
const PATIENCE: Duration = Duration::from_secs(10);
const SETUP: &str = "This needs Things 3.26 or newer, with local MCP turned on in Things → \
                     Settings → Advanced";

/// Call a tool of the server. `arguments` is JSON.
pub fn call(tool: &str, arguments: &str) -> Result<(), String> {
    ask(tool, arguments).map(drop)
}

/// Call a tool of the server and get its answer, as JSON without spaces.
pub fn ask(tool: &str, arguments: &str) -> Result<String, String> {
    let mut client = Command::new(CLIENT)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| SETUP)?;
    let (Some(mut input), Some(output)) = (client.stdin.take(), client.stdout.take()) else {
        return Err(SETUP.into());
    };
    let request = format!(
        concat!(
            r#"{{"jsonrpc":"2.0","id":0,"method":"initialize","params":{{"#,
            r#""protocolVersion":"2025-06-18","capabilities":{{}},"#,
            r#""clientInfo":{{"name":"things-rs","version":"{}"}}}}}}"#,
            "\n",
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#,
            "\n",
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{}","arguments":{}}}}}"#,
            "\n"
        ),
        env!("CARGO_PKG_VERSION"),
        tool,
        arguments
    );
    let sent = input.write_all(request.as_bytes());
    // Reading has no time limit of its own, so it gets a thread.
    let (out, answers) = channel();
    thread::spawn(move || {
        let lines = BufReader::new(output).lines().map_while(Result::ok);
        let _ = out.send(lines.take(2).last());
    });
    let answer = answers.recv_timeout(PATIENCE).ok().flatten();
    let _ = client.kill();
    let _ = client.wait();
    match answer {
        Some(line) if sent.is_ok() => result(&line),
        _ => Err(SETUP.into()),
    }
}

/// Quotes inside texts are escaped in JSON, so these can't be part of a title.
fn result(answer: &str) -> Result<String, String> {
    let compact: String = answer.split_whitespace().collect();
    if !compact.contains(r#""id":1"#) {
        Err(SETUP.into())
    } else if compact.contains(r#""isError":true"#) || compact.contains(r#""error":{"#) {
        Err("Things didn't accept the change".into())
    } else {
        Ok(compact)
    }
}

/// The ID that Things gave to what was added as `id`.
pub fn assigned(answer: &str, id: &str) -> Option<String> {
    let (_, rest) = answer.split_once(&format!(r#""{id}":""#))?;
    rest.split('"').next().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::{assigned, result};

    #[test]
    fn answers_are_understood() {
        assert!(result(r#"{"id": 1, "result": {"content": []}}"#).is_ok());
        assert!(result(r#"{"id":1,"result":{"title":"\"isError\":true"}}"#).is_ok());
        assert!(result(r#"{"id":1,"result":{"isError": true}}"#).is_err());
        assert!(result(r#"{"id":1,"error":{"code":-1}}"#).is_err());
        assert!(result(r#"{"id":0,"result":{}}"#).is_err());
    }

    #[test]
    fn the_id_of_a_copy_is_found() {
        let text = r#"{\"assignedIDs\":{\"copy:1\":\"No\"}}"#;
        let answer = format!(
            r#"{{"id": 1, "result": {{"text": "{text}", "structuredContent": {{"assignedIDs": {{"copy:1": "Yes"}}}}}}}}"#
        );
        let answer = result(&answer).unwrap();
        assert_eq!(assigned(&answer, "copy:1").as_deref(), Some("Yes"));
        assert_eq!(assigned(&answer, "copy:2"), None);
    }
}
