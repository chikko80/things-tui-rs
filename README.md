# vithings

A fast terminal UI (TUI) for [Things 3](https://culturedcode.com/things) on the Mac, written in Rust with [Ratatui](https://ratatui.rs). It has vim keys, but you don't need to know vim: the arrow keys, `enter` and `space` work too, and `?` shows all keys.

![Moving around, opening a to-do in the list, adding one, completing it, undo, Quick Find, picking a date, moving several to-dos, cut and paste, and the page with all keys](docs/demo.gif)

The to-dos are made up. This look is `theme = terminal` with `icons = nerd` in a see-through terminal, see [Looks](#looks).

**It is fast.** With 5,000 to-dos:

- **14 ms** from start until your list is there
- **about 1 ms** to switch lists
- **under 1 ms** to move the cursor

[How this was measured](#speed)

It reads the Things database on your Mac, read-only, and changes things through the [Things URL scheme](https://culturedcode.com/things/help/url-scheme/) (and AppleScript, for deleting and logging completed items, and its local MCP server, for changing the order). It needs no Things Cloud login.

This is an unofficial project, not affiliated with Cultured Code.

## Install

You need macOS, Things 3 and [Rust](https://rustup.rs).

```bash
cargo install --git https://github.com/chikko80/vithings
vithings
```

To change to-dos, open Things → Settings → General, turn on **Enable Things URLs**, click **Manage**, and generate a token if the box is empty.

To undo, to move items up and down, and to add or delete headings, you need Things 3.26 or newer, with **local MCP** turned on in Things → Settings → Advanced. That lets any AI app on your Mac use Things too, so leave it off if you don't need this.

To run it in a floating window of your terminal, start it with `vithings --popup`: `esc` then quits too, when there is nothing to cancel.

- `THINGSDB`: path to the database, if it isn't in the usual place
- `VITHINGS_ICONS=nerd`: use [Nerd Font](https://www.nerdfonts.com) icons, see [Looks](#looks)

## Keys

After `g`, `s`, `y` or `d` the bottom line lists what can follow; any other key cancels. Press `?` in the app for this list.

| Key | Action |
|---|---|
| `j` / `k` (or arrows) | Down / up |
| `h` / `l` | Focus the sidebar / focus the list, or open the selected project |
| `ctrl+h` / `ctrl+l` | Jump to the sidebar / the list |
| `gg` / `G` | Top / bottom |
| `}` / `{` | Next / previous heading |
| `ctrl+d` / `ctrl+u` | Half a page down / up |
| `/` | Quick Find: type a few letters of any to-do, project, area, heading, tag or note, pick with the arrows or `ctrl+n` / `ctrl+p`, and `enter` takes you there. The last row shows all matches as a list |
| `gi` `gt` `gu` `ga` `gs` `gl` (or `1`–`6`) | Inbox, Today, Upcoming, Anytime, Someday, Logbook |
| `gp` | Go to a list, project or area by name |
| `L` | Show in parent list |
| `ctrl+o` / `left` | Back |
| `gx` | Show the item in the Things app |
| `o` / `n` | New to-do in the current list, or under the heading you are at. On an area in the sidebar: new project in it. `Buy milk #errand` adds a tag, if there is one with that name |
| `O` | New heading at the top of the current project |
| `i` | Rename; `#tag` works here too |
| `e` / `c` | Edit the notes / the checklist in your own editor |
| `enter` | Open a project, or unfold a to-do in the list: notes, checklist, dates and tags. `enter` again, `esc` or moving on closes it |
| `space` or `x` / `X` | Done (again to reopen) / cancel |
| `yy` | Copy, to paste with `p` as often as you like |
| `dd` | Delete: move to the Things Trash. A heading is deleted for good, but its to-dos stay: they go to the heading above; it asks first unless the heading is empty |
| `p` / `P` | Paste the to-do you copied or deleted last below / above the cursor, also in another list. A deleted one comes back out of the Trash with everything in it, once. A copied project goes next to the original |
| `m` | Move: pick a project or area from a list |
| `shift+down` / `shift+up` (or `alt+j` / `alt+k`) | Move the item down / up in its list, in a project also to the next heading; a heading moves with all its to-dos; in the sidebar, an area, or a project within its area |
| `V` | Select several: stretch with `j` / `k`, then move them up, down or with `m`, mark them as done (`space`) or canceled (`X`), add tags (`t`), or cut (`d`) or copy (`y`) them all and paste them with `p`; `esc` stops |
| `.` | Do the last change again, to the item you are on now: done, delete, schedule, tags, move and so on |
| `u` / `ctrl+r` | Undo the last change made here, again for the one before / redo |
| `t` | Edit tags |
| `st` `se` `sa` `ss` | Schedule for Today / This Evening / Anytime / Someday |
| `sd` | Schedule for a day, with a reminder if you add a time: `tmw`, `fri`, `+3`, `2026-11-15`, `tmw@10:00` (24-hour) |
| `]` `[` | Start date +/- 1 day. For a week, give `start-next-week` and `start-previous-week` a key |
| `D` | Deadline: `tmw`, `fri`, `+3`, `2026-11-15` |
| `>` `<` | Deadline +/- 1 day |
| `K` | Details pop-up; it scrolls if the notes are long |
| `b` | Show/hide sidebar |
| `f` | Fold / unfold the heading you are at, otherwise the area you are in (in the sidebar, always the area). The number after a heading is how many open to-dos it has |
| `tab` | Next pane |
| `R` | Refresh |
| `?` / `q` | Key help / quit |

Done to-dos stay where they are, crossed off, until Things moves them to the Logbook. **Log Completed**, at the bottom of the sidebar, moves them all there: press `enter` on it, then `y`.

`u` takes back everything but **Log Completed**, until you quit. It doesn't see changes made in the Things app itself.

The app opens the list you had open last, and folded areas and headings stay folded. This is kept in `~/Library/Application Support/vithings`.

The circle of a project in the sidebar fills up as its to-dos get done: `○ ◔ ◑ ◕ ●`.

An open to-do without a title is shown as a line, to split up a list. To add one, press `o` and then `enter` without typing anything. If it has notes, a checklist, tags or a deadline, it shows as "(untitled)" instead.

### Your own keys

Put the keys you want to change in `~/.config/vithings/keys.conf`; everything else keeps its default. For example:

```
# command = keys, with spaces between them
new = a
fold = za ctrl+f
delete =
```

- A line replaces all default keys of that command. With nothing after the `=`, the command has no key.
- A key can be a character, two characters to press in turn (`za`), one of `space` `enter` `tab` `backspace` `delete` `up` `down` `left` `right` `home` `end` `pageup` `pagedown`, or any single key with `ctrl+` or `alt+` in front. Named keys can have `shift+` too; for letters, write the capital.
- Your keys win: a default that gets in the way of one is dropped. If you use `g` on its own, the default `gg`, `gt` and so on stop working.
- `alt` is the Option key. If your terminal types a symbol instead, turn on its setting to use Option as Alt or Meta.
- `vithings --keys` lists all commands with their default keys.
- Restart the app to use the new keys. `ctrl+c` always quits, and the keys inside pop-ups are fixed.

### Looks

Two more lines for the same file:

```
theme = terminal
icons = nerd
```

- `theme = terminal` keeps the background of your terminal, also a see-through one. It is made for dark terminals. The default, `things`, is dark like Things.
- `icons = nerd` shows nicer icons, like in the demo above. Your terminal needs a [Nerd Font](https://www.nerdfonts.com) for them. The default is `plain`.

### Your editor

`e` and `c` open the notes or the checklist in `$VISUAL`, `$EDITOR` or else nano. To use another one just here, put it in the same file:

```
editor = /opt/homebrew/bin/nvim
```

Save and quit to keep the change. In a checklist, each line is an entry: `- [ ] Milk`, `- [x]` if it is done, `- [-]` if it is canceled. An editor with its own window has to wait until you close the file, like `code --wait`.

### Vim keys while typing

You edit titles, dates and tags like in vim. You start out typing, so you can ignore this: `enter` saves. `esc` goes to normal mode, and `esc` again cancels.

To cancel with one `esc` and have no normal mode, put `vim-typing = off` in the same file.

In normal mode:

| Keys | Action |
|---|---|
| `h` `l` `w` `b` `e` `0` `^` `$` | Move |
| `f` `t` `F` `T` | Jump to a character, or right before it; `;` and `,` do it again forward / back |
| `x` `X` `s` `S` `D` `C` `dd` `cc` | Delete or change |
| `r` `~` | Replace a character / switch between small and capital |
| `d` `c` | Delete or change up to where a movement goes (`dw`, `ct.`), or a word, quotes or brackets (`ciw`, `daw`, `ci"`, `da(`) |
| `i` `a` `I` `A` | Back to typing |
| `u` / `ctrl+r` | Undo / redo |
| `3w` `2dw` `d2w` | A number does it that many times |

Quick Find and the list you move things to don't have this.

## Speed

Compared with the Python TUI it was ported from (a locally modified copy):

| | vithings | Python |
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
- `app.rs` holds the state and what keys do, `keys.rs` the key map, `ui.rs` and `style.rs` the looks, `writes.rs` what is sent to Things, `server.rs` talks to its local MCP server, `finder.rs` is Quick Find, `undo.rs` is how to take changes back, `editor.rs` opens your editor, `edits.rs` changes that Things hasn't saved yet.

Things doesn't confirm changes, so the app shows a change right away and holds on to it for five seconds while it watches the database. After that, the database has the last word.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests use a made-up database and never reach the real app. `cargo run --example dump` prints the item IDs of each list, for comparing with Things.

## Credits

A port of the TUI in [pdavisonreiber/things-mcp](https://github.com/pdavisonreiber/things-mcp), which builds on [hald/things-mcp](https://github.com/hald/things-mcp) and [things.py](https://github.com/thingsapi/things.py). MIT licensed.
