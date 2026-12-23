# things-tui-rs

A fast, vim-like terminal UI for [Things 3](https://culturedcode.com/things) on the Mac, written in Rust with [Ratatui](https://ratatui.rs).

It reads the Things database on your Mac, read-only, and changes things through the [Things URL scheme](https://culturedcode.com/things/help/url-scheme/) (and AppleScript, for deleting). It needs no Things Cloud login.

This is an unofficial project, not affiliated with Cultured Code.

![The Today list, with the sidebar on the left and details below (made-up to-dos)](docs/screenshot.png)

## Install

You need macOS, Things 3 and [Rust](https://rustup.rs).

```bash
cargo install --git https://github.com/chikko80/things-tui-rs
things-rs
```

To change to-dos, open Things → Settings → General, turn on **Enable Things URLs**, click **Manage**, and generate a token if the box is empty.

- `THINGSDB`: path to the database, if it isn't in the usual place
- `THINGS_TUI_ICONS=nerd`: use [Nerd Font](https://www.nerdfonts.com) icons

## Keys

After `g`, `s`, `y` or `d` the bottom line lists what can follow; any other key cancels. Press `?` in the app for this list.

| Key | Action |
|---|---|
| `j` / `k` (or arrows) | Down / up |
| `h` / `l` | Focus the sidebar / focus the list, or open the selected project |
| `gg` / `G` | Top / bottom |
| `ctrl+d` / `ctrl+u` | Half a page down / up |
| `/` | Search |
| `gi` `gt` `gu` `ga` `gs` `gl` (or `1`–`6`) | Inbox, Today, Upcoming, Anytime, Someday, Logbook |
| `gp` | Go to a list, project or area by name |
| `L` | Show in parent list |
| `ctrl+o` / `left` | Back |
| `gx` | Show the item in the Things app |
| `o` / `n` | New to-do in the current list |
| `i` | Rename |
| `enter` | Open a project, or rename a to-do |
| `space` / `X` | Done (again to reopen) / cancel |
| `yy` | Duplicate |
| `dd` | Delete: move to the Things Trash |
| `m` | Move: pick a project or area from a list |
| `T` | Edit tags |
| `st` `se` `sa` `ss` | Schedule for Today / This Evening / Anytime / Someday |
| `sd` | Schedule for a date |
| `]` `[` (`}` `{`) | Start date +/- 1 day (1 week) |
| `D` | Deadline |
| `.` `,` (`>` `<`) | Deadline +/- 1 day (1 week) |
| `K` / `I` | Details pop-up / show or hide the details pane |
| `b` | Show/hide sidebar |
| `f` | Fold / unfold the area you are in |
| `tab` | Next pane |
| `ctrl+r` | Refresh |
| `?` / `q` | Key help / quit |

Folded areas stay folded after a restart. They are kept in `~/Library/Application Support/things-tui-rs/folded-areas`.

## Speed

Compared with the Python TUI it was ported from (a locally modified copy):

| | things-tui-rs | Python |
|---|---|---|
| Start until the list shows | 14 ms | 233 ms |
| `j` / `k` | 0.4 ms | 45 ms |
| Switch to Today | 1.3 ms | 106 ms |
| Switch to Anytime | 0.8 ms | 147 ms |
| Switch to Logbook | 0.6 ms | 169 ms |
| Memory | 16 MB | 55 MB |

Times are medians, from the key press to the last output of the app, so without the time your terminal needs to draw. Measured on an M2 Max that was busy with other work, with a made-up database of about 5,000 items.

## How it works

- `model.rs` loads the whole database into memory; `lists.rs` and `groups.rs` derive every list from that.
- `runtime.rs` has one thread each for the keyboard, the database (it reloads when Things saves) and sending changes. The main thread only draws, and sleeps when nothing happens.
- `app.rs` holds the state and what keys do, `keys.rs` the key map, `ui.rs` and `style.rs` the looks, `writes.rs` what is sent to Things, `edits.rs` changes that Things hasn't saved yet.

Things doesn't confirm changes, so the app shows a change right away and holds on to it for five seconds while it watches the database. After that, the database has the last word.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests use a made-up database and never reach the real app. `cargo run --example dump` prints the item IDs of each list, for comparing with Things.

## Credits

A port of the TUI in [pdavisonreiber/things-mcp](https://github.com/pdavisonreiber/things-mcp), which builds on [hald/things-mcp](https://github.com/hald/things-mcp) and [things.py](https://github.com/thingsapi/things.py). MIT licensed.
