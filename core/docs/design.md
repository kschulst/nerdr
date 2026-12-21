# nerdr-core design

nerdr-core runs terminals for coding agents and keeps them alive while no client
is connected. It draws nothing. Clients connect over a Unix socket: first the
nerdr TUI, later a GPUI desktop app. Both live in the nerdr repo with the
core. It replaces tmux as nerdr's backend.

This document is the agreed design for the first version. Change it when a
decision changes, and say why in the commit.

## Principles

- **A runtime, not a multiplexer.** The core knows terminals with labels,
  grouped in named sessions. A session is a group and a name, not a layout: the
  core has no windows, tabs, splits, order or sizes for it. Clients own all of
  that and every view that is not a terminal (chat, diff, PR lists).
- **The core takes what is hard and what must outlive clients:** processes,
  PTYs, terminal emulation, status, events. Clients control the rest.
- **Start with what we know we need.** Something moves into the core only when
  one of these holds: it must run while no client is connected; two clients
  must agree on it and computing it twice diverges or costs twice; a remote
  client needs it. Domain logic (git, diff, GitHub, conversations) stays in
  client-side crates until then.
- **One terminal emulator, in the core.** Clients never parse VT. They get
  screen state as cells and send input as events.
- **Lean.** Fewer lines, files and dependencies. No abstraction before a second
  real caller. No configuration nobody asked for.
- **The API only grows.** Fields and methods are added, never changed or removed
  without a new protocol version.

## Architecture

```
terminal thread (one per terminal)    hub (one thread)               reader thread (one per connection)
 · owns the PTY and its libghostty     · terminals, labels, status     · reads JSON lines → hub
   terminal                            · sessions and their names      writer thread (one per connection)
 · poll() on the PTY fd and a          · routes requests               · writes replies and events
   command channel                     · fans events out to            · holds a "latest screen" slot per
 · parses output, answers queries        subscribers                     attached terminal, not a queue
 · produces changed rows per tick
```

- A connection has a reader and a writer because one thread cannot wait for a
  request and write events at the same time. The hub never writes to a socket;
  it sends to the writer's channel, so a slow client cannot stall it. A reply
  can come later and from another thread (`terminal.wait`, `terminal.read`).

- Plain threads and channels, no async runtime. `libc` gives `openpty`, `poll`,
  `waitpid`.
- Each libghostty terminal has exactly one owner thread, so it needs no locks.
- The terminal thread is the bounded unit of PTY ownership. It is written so it
  can later become a separate holder process (see Later), with the
  thread/hub boundary becoming the process boundary.
- One terminal flooding output does not delay the others.

## Terminals

### Starting

`terminal.start` takes command, cwd, cols, rows and labels, and optionally a
session (see Sessions) and `env` (see Environment). `cwd` is required: the
core runs in `/`, so a default would never be the directory the caller means. The PTY is created
with `openpty`; the child gets `setsid`, the PTY as controlling terminal
(`TIOCSCTTY`) and stdin/stdout/stderr on it, through `Command::pre_exec`. The
start size comes from the client, so the program does not redraw at once. A
terminal started without a client (CLI, agents) uses the last size any terminal
was given, at start or by a resize, else 80×24.

### Sessions

Every terminal is in one session from start until it is removed, and
`Terminal.session` never changes. A session has an id, `s1`, `s2` and so on,
never reused within one core, and a name to show. It exists while it has a
terminal, exited ones included, and is gone with its last terminal. Clients keep
the id; the name can change.

It is in the core because two clients must agree on it. A client that picked the
name from `terminal.list` raced another one: two starts at once got the same
name and ended up in one session. The hub picks the name in the same step as it
makes the session, so no other call comes between.

- `terminal.start {session}` joins a session that exists; an unknown id is
  `not_found`. `{session_name}` makes a new one with that name, or with `-2`,
  `-3` and so on after it, the first that no session has (`api`, `api-2`).
  With neither, the name is the last part of `cwd` (`/` for `/`), made unique
  the same way. Both together are `invalid`. A start that fails makes no session
  and uses no id.
- A name is not blank and has no control characters, because clients show it on
  one line. Names are unique among the sessions that exist.
- `session.rename {id, name}` refuses a name another session has with
  `name_taken`, rather than adding a number: the user chose that name. Its own
  name is not an error and gives no event.
- `events.session` has the whole session when it is made, before the `started`
  of its first terminal, and when it gets a new name. `events.session_removed
  {id}` follows the `removed` of its last terminal.
- `terminal.list` and the reply to `events.subscribe` carry `sessions` next to
  `terminals`, so a client gets the names in the same step as the terminals.

A session holds no layout: no splits, windows, order of terminals, active
terminal or size. A client that wants one keeps it itself, keyed by session id.

A session here is not the core's own session, `NERDR_CORE_SESSION` (see Paths),
which picks the socket and so which core a client reaches.

### Environment

The core inherits the environment of whoever started it, and every terminal
inherits the core's unless the client gives one. So on start the core removes
variables that describe the place it was started from:

- `CLAUDECODE`, `CLAUDE_CODE_*`. Inherited `CLAUDE_CODE_CHILD_SESSION` makes
  every later Claude a sub-session that saves no transcript, so `--continue`
  finds nothing.
- `TMUX`, `TMUX_PANE`
- `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `KITTY_*`, `ITERM_*`, `WEZTERM_*`,
  `GHOSTTY_*`
- `COLORFGBG` (programs pick a light or dark theme from it, and it would
  contradict the answer to OSC 11), `LC_TERMINAL`, `LC_TERMINAL_VERSION`,
  `TERM_SESSION_ID`, `TERM_FEATURES`, `TERMINFO_DIRS`, `__CFBundleIdentifier`
- `CLAUDE_PID`, `AI_AGENT`
- `NERDR_CORE` and `NERDR_CORE_*`

`CLAUDE_EFFORT` and `CLAUDE_TEAM_*` may be the user's own, so they stay.

Everything else is kept, `PATH` above all. It is a deny list on purpose: an
allow list drops things people need without telling them.

`terminal.start {env}` is the environment the terminal starts from instead of
the core's. The core's environment is the one it had when it was started, and it
grows stale: a `PATH` or token changed in the user's shell since then never
reaches it. A client can give the environment the user has now. The deny list
applies to it too, because those variables describe the terminal the client runs
in, not a terminal in the core. A name that is empty or has `=` or NUL, or a
value with NUL, is `invalid`. The program is looked up in that environment's
`PATH`. Without `env` the terminal gets the core's.

Each terminal gets `TERM=xterm-256color`, `COLORTERM=truecolor`,
`NERDR_CORE_TERMINAL=<id>` and `NERDR_CORE_SOCKET=<path>` on top of either, so a
program inside knows which terminal it is and reaches its own core.

### Emulation: libghostty-vt

Ghostty's terminal core as a C library (`include/ghostty/vt/`, C ABI stable from
1.0; the snapshot format is outside that promise). What we use:

| Need | libghostty-vt |
|---|---|
| Parse output into grid, scrollback, cursor, styles, modes, title, cwd (OSC 7) | terminal |
| Answer the program's queries (DA, DSR, DECRQM, OSC 10/11/4, size reports) | effects callback writing PTY replies |
| Bell, title change, OSC 52 clipboard writes (no reads), unknown sequences | effects callbacks |
| Encode keys (legacy and Kitty), mouse, focus, paste (bracketed, safety) | `key/encoder.h`, `mouse.h`, `focus.h`, `paste.h` |
| Changed rows, cells, cursor for screen updates | `render.h` |
| Text for `terminal.read` | `formatter.h` |
| Later: save and restore whole terminals | `snapshot.h` |

Query replies come only from the core, also when no client is connected, so a
program waiting for DA never hangs.

Which sequences reach a client, and which stop in the library, is in
[sequences.md](sequences.md).

### Status

From OSC 7501 (`state=idle|working|done|blocked|error|clear`, `kind=permission|
question|auth`, base64 `msg` and `title`; spec in Rex's docs,
`build/program-status.md`). Claude Code sends it with no
setup, but only after the terminal has answered the feature query `OSC 7501 ; ? ST`
before it answers `CSI c`; without the answer it treats the protocol as unsupported. The
core sets libghostty's `program_status` callback, and libghostty then answers the query.
No screen scraping, no per-agent logic in version 1.

`Terminal.status` is the root record, a report without `id`; records with an `id` are
ignored, because the status is one value. `app` (`claude-code`) is kept so a client can
recognise the program. A program that exits loses `working`, `blocked` and `idle`;
`done` and `error` stay, since the program sends them just before it exits. A `status`
event without a status is a `clear` or such a loss.

`changed` is the unix-ms time the terminal thread read the report. A repeat of the same status keeps the earlier `changed` and sends no event, so it says when the status last changed, and stays equal across clients and restarts of them.

`terminal.wait {id, status, timeout_ms, since_input}` takes a list of states. It replies
with the `Terminal` at once if the status is one of them, also for an exited terminal that
kept `done` or `error`. Otherwise it waits: `exited` if the program ends first, `timeout`
when `timeout_ms` runs out. With `since_input` only a status the program reported after the
latest `terminal.input` counts, so `send` followed by `wait` does not see the state from
before the program read the input. The terminal thread counts the inputs it takes and tags
each status with the count; the hub counts the inputs it sends. An input that writes
nothing to the program (a refused paste, an empty call) is not counted. The count is set when
the thread reads the report from the PTY, not when the program wrote it, so a report written
just before the program read the input can count as after it. On a terminal that has never
had input, `since_input` answers on the current status.

Claude Code 2.1 reports `idle` when it starts, `working` during a turn, `blocked` with
`kind=permission` while it asks, and `done` when the turn ends. It stays `done` until the
next input, and sends `clear` when it exits. So a wait for a turn to end is
`--status idle,done --since-input`; `--status idle` alone fits a Claude that just started.

### Exit

A waiter thread per terminal calls `waitid(WEXITED | WNOWAIT)` and leaves the
leader unreaped, so its pid, and with it the process group id, stays reserved and a
signal to the group never reaches a reused one. The terminal thread then reads what is
left on the PTY, and the terminal stays in the list as exited, with the exit code or
signal, until stopped or cleaned up, with an `exited` event. EOF or EIO on the PTY only
stops reading: a background process that holds the PTY open must not keep a finished
program looking alive. An exited terminal is a zombie until it is stopped.

`terminal.stop` sends `SIGHUP` to the process group, also when the leader has exited.
It sends `SIGKILL` to the group 2 s later if a member is still alive, and removes the
terminal when the leader is gone and `kill(-pgid, 0)` finds no member. The leader is
reaped last, on the terminal thread. A process that has left the group (`setsid`, job
control in an interactive shell) is not reached, as in tmux.

## Screen model

The core sends screen state, not bytes.

- **Cells carry content and style, never resolved colors.** A color is the
  default foreground/background, a palette index, or RGB the program chose
  itself. Program overrides of the palette and defaults (OSC 4/10/11) are sent as
  overrides. So the client owns the theme.
- **Rows as style runs**, not per-cell objects: a row is a list of
  `(text, style)` runs plus wide-character and wrap information. Hyperlinks
  (OSC 8) are part of the style, so they survive reconnects.
- **Attach** replies with the `Terminal`, and the first `terminal.screen` after the
  reply is a full one, also when the terminal is quiet. It sends the full visible
  screen, cursor and the modes a client needs
  (alternate screen, mouse reporting on/off, bracketed paste, cursor shape and
  blink, focus reporting). Then `terminal.screen` notifications with changed rows
  only. Both are the same `ScreenParams`: `full` starts from an empty screen, and
  `cursor`, `modes` and `colors` are there when they changed. `Screen::apply` in
  `nerdr-core-protocol` is how a client reads them.
- **Ticks.** Changes are collected and sent at most once per frame (~16 ms). The
  terminal thread makes frames only while someone is attached. The frame counts from
  when the last screen was done, not begun. A read from a macOS PTY gives about 1 KB,
  so a screen that took longer than a frame to make would otherwise leave one read of
  output between screens, and a program that writes a lot would wait on its writes.
- **Backpressure without credits.** Each client connection has a slot per attached
  terminal that holds the latest screen state, and the connection's writer thread
  diffs it against what it sent last. A slow client skips intermediate states
  and gets the newest one. What it gets is the difference between the frame it
  last received and the newest, so a client far behind needs no special case: at
  most it is every row.
- **Synchronized output (mode 2026).** A program like Claude Code draws in steps
  between `CSI ? 2026 h` and `l`. A frame taken in the middle is half a drawing, so the
  core keeps the frame from when the hold started, and uses libghostty's render hold
  callback to take it at that moment. After 1 s without `l` the core ends the hold
  itself, so a program that dies mid-draw cannot freeze the screen.
- **Cells and clusters.** A run holds cells of one width and one character each; a
  cell with several characters (a combining mark, or an emoji sequence once the program
  has asked for grapheme clusters, mode 2027) is a run of its own with `cluster` set.
  Clients never measure text. Colors a program sets with OSC 4/10/11/12 are
  `colors`; the client's own theme is not repeated.
- **Scrollback** is fetched on demand with `terminal.scrollback {id, from,
  count}` when the user scrolls. Rows are in the screen's format, links included.
  A row's number is the order it entered history, from 0, and never changes or is
  reused, so a client can stay on a number while output scrolls and old rows are
  dropped. A `terminal.screen` carries `top`, the number screen row 0 gets when it
  scrolls off, so history and screen join without a gap or overlap. The reply has
  `start` (oldest kept) and `end` (one past the newest); a `from` below `start` begins
  at `start`. At most 1000 rows per call, `count` 0 gives only the range. A resize
  reflows the history and gives it new numbers, after the old `end`. `CSI 3J` empties
  it, and numbering goes on. The alternate screen has none: the range stands still and
  `rows` is empty. The viewport is never moved, because the render state reads it.
- **Reflow happens only in the core**, so client and core never disagree on
  wrapped lines.
- **Display facts.** A client sends `display.set {colors, cell_px}` on connect
  and whenever they change. The core uses them to answer OSC 10/11/4, `CSI ? 996 n`
  and size reports. Claude Code asks for the background color to pick light or dark,
  so a wrong answer gives the wrong theme. A terminal has one answer, so the core
  holds one display: the latest `display.set` from any connection, kept after that
  connection closes, and applied to every terminal, running or new. Without any, the
  core does not answer OSC 10/11. A terminal with a leading control viewer (see Size)
  uses that viewer's display instead, and a `display.set` from another connection
  does not reach it. A new leader without a display leaves the terminal's display as
  it is. A program's own OSC overrides win over the display.
  Colors are `#rrggbb`; each call replaces the previous colors as a whole.

## Input

Clients send events; the core encodes them with libghostty, which knows the
modes the program asked for.

- `key {key, mods, action, text, unshifted}` for keys that are not plain text. `key`
  is a W3C `KeyboardEvent.code` name (`Enter`, `KeyC`, `ArrowUp`), which clients
  already have. `text` is what the key types on the user's layout, and `unshifted` the
  character without modifiers (US layout by default).
- `text` for typed or IME-committed text, written as UTF-8 and never bracketed
- `paste` (bracketed when the program asked, newlines as the terminal does it). A
  paste that could run commands is refused with `unsafe_paste`; the client asks the
  user and sends it again with `allow_unsafe`.
- `mouse` (press, release, motion, with cell position). A drag is `motion` with the
  button held, a wheel step is `press` of a `wheel_*` button. Without mouse tracking
  nothing is sent, so the wheel does not become arrow keys; it is scrollback in the
  client.
- `focus` (gained, lost), sent only when the program asked for focus reports

A `terminal.input` call is all or nothing: if one event is refused, none is written.
The reply means the events are queued for the PTY, not that the program read them.

A message a client sends and then submits with a key is a `paste`, not `text`. A program
takes what it reads at once, and Claude Code takes a long unbracketed read as a paste, Enter
included. The brackets mark where the text ends however the program reads it.

Images reach Claude Code without anything new: Ctrl+V makes Claude read the
clipboard itself, and a dropped or pasted file path is a `paste`. That requires
the core, and so its children, to run in the user's login session on macOS.

## Size

A PTY has one size. Viewers attach with a role:

- `control`: may resize. The control viewer that most recently typed, clicked or got
  focus leads the size. Moving the pointer and losing focus do not count. A control
  viewer that attaches leads only while no other control viewer exists. A resize
  from a control viewer that does not lead is kept and applies when it leads. The
  reply to `terminal.resize` has the size the terminal has.
- `observe`: never affects the size (previews on agent cards, thumbnails).
- `terminal.resize` from a connection that is not attached as `control` is refused
  with `not_control`.
- `terminal.input` is accepted from every connection, attached or not, because
  `send` types without attaching. Only a control viewer's input can take the lead.

With no viewer, a terminal keeps its last size, because a jump to another size
makes programs redraw. A viewer whose pane differs from the terminal size
shows it at the terminal's size: padding if larger, the part around the cursor
if smaller. The `view` test client keeps the rows that end at the cursor and clips
columns on the right; a `--control` view follows the host size while the terminal is quiet.

## Protocol

JSON-RPC 2.0, one message per line, over a Unix socket. No binary frames,
because screen state needs no byte streams or credit-based flow control.

- `hello {version}` first; the reply has the protocol version and the core's
  version. A mismatch is a clear error (`version`). Every other method except
  `rpc.discover` is refused until a `hello` has succeeded (`invalid_request`).
- Errors: JSON-RPC error with `data.kind` (stable string, such as `not_found`,
  `invalid`, `exited`, `unsafe_paste`, `name_taken`) and `data.hint`.
- An OpenRPC document is generated from the Rust types in
  `nerdr-core-protocol`, served by `rpc.discover`, and checked in under
  `schema/`. A test with `schemars` as a dev-dependency generates it and fails
  when the checked-in file is stale, so the protocol crate still depends only on
  `serde` and `serde_json`. `schema/released.openrpc.json` is the last release;
  a test fails on any change that would break a client of it. It starts empty
  and is first filled at the first release, so the API can still change shape
  until then.
- Later, `hello` can negotiate binary encoding for screen updates or frames for
  byte streams, if measurement shows JSON is too slow. Then the wire format gets
  documented next to the schema.
- Later, `nerdr-core connect` speaks the protocol over stdin/stdout, so
  `ssh host nerdr-core connect` is a remote core.

### Version 1 methods

| Method | Purpose |
|---|---|
| `hello {version}` | handshake |
| `display.set {colors, cell_px}` | theme and cell size, applied to every terminal |
| `terminal.start {command, cwd, cols, rows, labels, session, session_name, env, replay}` → `Terminal` | start, in a new session or `session`; see Sessions, Environment and Restart |
| `terminal.list` → `{terminals, sessions}`, `terminal.get {id}` | `Terminal`: id, session, title, cwd, start_cwd, pid, foreground process, status, labels, size, started, exit. `title` is the last OSC 0/2 the program sent. `cwd` is where the program is now, from OSC 7 (also OSC 9 and 1337) once the program has sent one, otherwise from the OS for the foreground process group, checked once a second; `start_cwd` is where it started and never changes |
| `terminal.stop {id}` | stop |
| `terminal.label {id, set, remove}` → `Terminal` | labels. A key is not empty and has no `=`, and is not in both `set` and `remove` (`invalid`, nothing changes). Removing a key the terminal lacks is not an error. Allowed on an exited terminal |
| `terminal.attach {id, role}`, `terminal.detach {id}` | the `Terminal`, then a full `terminal.screen`, then changes. Attaching again changes the role |
| `terminal.input {id, events}` | key, text, paste, mouse, focus |
| `terminal.resize {id, cols, rows}` | `control` role only (`not_control`); 1 to 1000 each; `exited` for an exited terminal |
| `terminal.scrollback {id, from, count}` → `{from, rows, start, end}` | history rows by number |
| `terminal.read {id, lines}` | screen and history as text, for CLI and agents; wrapped lines come back as one line |
| `terminal.wait {id, status, timeout_ms, since_input}` → `Terminal` | wait for one of the states in `status`, so agents stop polling |
| `session.list` → `{sessions}` | `Session`: id, name |
| `session.rename {id, name}` → `Session` | new name; a terminal id renames its session; `name_taken` if another session has it |
| `restore.take` → `{previous}` | what the previous core ran, once; see Restart |
| `core.get` → `CoreInfo`, `core.rename {name}` → `CoreInfo` | the core itself: `id` (its `NERDR_CORE_SESSION`), `version`, and `name`, the one people see, which is absent until one is given. A name is not blank, has no control characters and is at most 64 characters (`invalid`). The id never changes, since every terminal has the socket it names; see Several cores |
| `events.subscribe` → `{terminals, sessions}` | notifications for every terminal and session from now on, one name per event: `events.started` (the whole `Terminal`), `exited`, `removed`, `title`, `cwd`, `foreground`, `bell`, `status`, `labels` (all labels after the change), `size`, `session` (the whole `Session`, made or renamed) and `session_removed`. The others carry the id and what changed. The reply lists the terminals and sessions as they are, so none falls between a list and the subscription, and a terminal in it gets no `started`. `removed` follows `exited` when the terminal is stopped. Events arrive in the order they happened, between replies in the order they were queued. A call that changes nothing (a label set to its value, a resize to the same size) gives no event. One name per event, not one tagged `event`: a new event is then a new name, where a new value in a reply enum would break the released API |

### CLI

`nerdr-core server | ls | start | read | send | stop | label | wait | sessions | rename | list | name | forget`.
`ls` shows each terminal's session by name, `sessions` the ids and names, and
`rename <session or terminal id> <name>` gives a session a new name. `start [--session ID |
--session-name NAME] [--env]` joins or names a session, and `--env` gives the
core the environment of the shell it runs in. `wait <id> --status
idle[,done...] [--timeout SECONDS] [--since-input]` prints the status it reached; use
`--since-input` after `send`. `label <id> [key=value]... [--remove key]...` prints the labels after the change, and `ls` shows them, and the title. `send`
is a `paste` and optionally Enter through `terminal.input`. Run in one of the core's
terminals, it puts `[nerdr from t3]` before the text, so a hook in the receiver can tell
the user did not type it. A slash command is marked too, so another Claude picks the model with `nerdr ny --modell`. The CLI does that and not the core, so it supports hooks and is no
security boundary: anything that calls `terminal.input` itself sends without the mark. Every command is one API
call, and `--json` prints the result.

`name [<new name>]` prints the core's id and name, or gives it a new name. `list [--all]` is
the one command that is not an API call: it reads the state directories beside this core's and
asks each core that listens on `<id>.sock` beside this socket for its version and terminals.
A core in it is one that runs or has a name, so the state left by cores started for a test
stays out; `--all` shows them too. It never starts a core. `forget <id>` removes the state directory of a core
that does not run, name and all, so it leaves the list.

`nerdr-core events` is a hidden test client too: it subscribes and prints every `events.*` notification as a JSON line.

`nerdr-core view <id> [--control]` is a hidden test client, not the `attach` from "Later": it
draws a terminal's screen on the terminal it runs in, and takes no input.

## Paths

- Socket: `NERDR_CORE_SOCKET` if set; else `$XDG_RUNTIME_DIR/nerdr-core/<session>.sock`;
  else `/tmp/nerdr-core-<uid>/<session>.sock` in a `0700` directory.
- Session: `NERDR_CORE_SESSION`, default `default`.
- State and logs: `$XDG_STATE_HOME/nerdr-core/<session>/` when `XDG_STATE_HOME`
  is absolute, else `~/.local/state/nerdr-core/<session>/`, with the files for a restart
  (see Restart). The log is `core.log`;
  the previous one is kept as `core.log.old`. The core's stdout and stderr go
  there, so panics are logged too.
- Name: `name` in the state directory, written through `name.new` and a rename. See Several
  cores.
- Lock: `<socket>.lock`, held for the life of the core. A second core on the
  same socket exits with code 1; with the lock held, an existing socket file is
  stale and is replaced. The socket's directory must be ours with mode `0700`,
  or the core refuses to start.
- Keep socket paths short: macOS allows 104 bytes.
- `socket_path()` lives in `nerdr-core-protocol`, so every client finds the
  socket by the same rule.

## Several cores

A user can run several cores side by side, each with its own `NERDR_CORE_SESSION`. The
session is the core's id: it names the socket and the state directory and never changes. The
name people see is set with `core.rename` and kept in the state directory, so `list` shows it
for a core that does not run. Clients pick which core they mean; the core knows only itself.

## Lifecycle

- Version 1: a client (nerdr, or any `nerdr-core` CLI command) starts the core in
  the background when it is not running, with the cleaned environment. It runs
  `nerdr-core server` in its own session (`setsid`) so closing the client's
  terminal does not kill it, with `/` as working directory so it does not hold
  a directory that is later deleted. The core cleans its own environment, so
  one started by hand is clean too.
- Later: a LaunchAgent, once terminals live in the core day to day.
- Restarting the core ends its terminals. What they were is kept, so a client can start them
  again (see Restart).
- `SIGTERM`, `SIGINT` and `SIGHUP` to the core stop every terminal as `terminal.stop`
  does, log it, refuse `terminal.start` meanwhile, remove the socket file and exit 0.
  The signals are blocked in every thread and read with `sigwait` on one. Children get an
  empty signal mask, because std leaves the parent's in place.

## Upgrade in place

`core.upgrade` replaces the core with another binary in the same process, and no program
notices. `execve` keeps the pid, so the programs are still children and their exits can be
waited for, and it keeps every descriptor without `FD_CLOEXEC`. The core clears it on the
PTY masters, the listening socket and the lock, and sets it again once the new core owns
them, so the programs it starts later do not inherit them.

- Before anything stops, the core runs `<binary> can-take-over <format>`. A binary that
  cannot read the handover is never run, and the core goes on.
- Each terminal thread writes out what it owes the program, gives up its master, its
  screen as VT with the modes, and what is still unwritten, and ends without signalling
  the program. The screen leaves out the palette, which a client sets again.
- `handover.json` in the state directory has the descriptors, the terminals and the
  sessions, and `handover/` the screens. The new core reads and removes them before it
  closes the descriptors it did not get. It takes a pid only if it is its child, and a
  descriptor only if it is a terminal.
- `NERDR_CORE_SESSION` and `NERDR_CORE_SOCKET` are set again for the new core, since the
  core removed them from its own environment.
- A failed `exec` gives the terminals back to new threads in the old core.
- Clients lose their connection and connect again. One that connects during the exec waits
  in the socket's queue.

The environment of a running program does not change: what a client sets at start, like
`FORCE_HYPERLINK`, reaches a program the next time it starts.

## Restart

A reboot or a crash ends every terminal with the core. The core keeps a
list of what ran, so the next core can hand it to a client, and the client decides what to
start again. The core knows no programs: a client that wants to resume one puts what it
needs in a label.

- `terminals.json` in the state directory has the `Terminal` and the `Session` of every
  terminal whose program runs. It is written after any round of messages that started or
  removed a terminal, ended a program, changed a `cwd` or labels, or renamed a session. It
  is not written for titles, status or size, which change all the time and do not matter
  for a restart. The environment is never written: it holds tokens, and the client gives
  the one the user has then. The files are `0600`.
- A program that ended stays in the list for 5 seconds, also when its terminal is removed in
  that time. At shutdown the system signals the programs and the core at about the same moment,
  so a program that ended just before the core's own signal was ended by the shutdown, and
  a client that cleans up exited terminals at once would otherwise take it out of the list.
  Its screen is written when it ends, before clients hear of it, for the same reason.
- On a stop signal the core writes the list once more and then never again, because
  stopping the terminals ends their programs. Before each terminal stops, its thread writes
  history and screen as VT, without extras, unwrapped, the last 4 MB, to
  `screens/<id>.vt`.
- A new core, after it holds the lock, renames `terminals.json` and `screens/` to
  `previous.json` and `previous-screens/`. A core that wrote no list leaves the previous
  ones in place, so a list not yet taken survives a core that ran nothing.
- `restore.take` gives the previous list to the first call and deletes `previous.json`, so two
  clients cannot both start the terminals again. An empty list is `None`. So is the list
  once this core has started a terminal: a client that did not restore at once has started
  over, and a list taken later would bring back what it has already started again.
- `terminal.start {replay: id}` writes the saved screen of `id` from that list into the new
  terminal before the program's output, followed by a reset and a new line. Without a saved
  screen it starts as it would without `replay`. A program that redraws its own history,
  such as `claude --resume`, is started without it.

## Building

- **Ghostty without a submodule.** Cargo fetches submodules of git dependencies,
  which would pull Ghostty into every build of a client elsewhere. `fetch-ghostty.sh` fetches a
  pinned commit instead.
- **An explicit Zig target.** Without one Zig builds for the build machine's newest CPU
  instructions, which crash older CPUs.

## Later

- `stream` processes for the chat client: `claude -p` with stream-json both
  ways, `--include-partial-messages`, `--permission-prompts host`, `--resume`.
  The core keeps the event log and open permission requests, so a request
  waits while no client is connected and the first answer wins. A Claude module
  in the core derives status from the stream. The agent is the conversation
  (`sessionId`): the same one can run as a terminal now and as a chat later, not
  both at once. Every process then has a kind, and the API splits into general
  methods for all processes (list, get, labels, status, stop, events) and
  `terminal.*` for terminal-only ones.
- Holder process per terminal, so terminals survive a crash of the core too.
- `exec` and `files` for remote clients; uploads for images.
- An opaque document store with change events, if clients need to share layout.
- Measure `terminal.scrollback` with 1000 rows near the history limit, in a release
  build. Each cell is looked up through the page list, which grows with the history;
  with a few thousand rows it is flat (~28 ms in debug).
- `connect` over stdio for SSH. LaunchAgent. Kitty graphics. OSC 133 selections.
  `nerdr-core attach` from a plain terminal.

## References

- herdr-core: https://github.com/herdrdev/herdr-core (`schema/README.md` for the
  protocol, `AGENTS.md` for its rules)
- herdr-app: https://github.com/herdrdev/herdr-app (`crates/ghostty-sys/build.rs`)
- nerdr-app, a GPUI client of herdr-core: https://github.com/akemkers/nerdr-app
  (`docs/spike.md`, `docs/wiki/hc.md`, `agent.md`, `input.md`, `kitty.md`)
- Ghostty: https://github.com/ghostty-org/ghostty (`include/ghostty/vt.h` and
  `include/ghostty/vt/`)
- Rex program status protocol:
  https://www.superlogical.com/rex/docs/build/program-status.md
