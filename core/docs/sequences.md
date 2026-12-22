# Escape sequences

What a program in a nerdr terminal can ask for, and how far it gets. libghostty-vt
parses all of it. A sequence only does something when the core hooks up its callback or
sends what it holds, and the client acts on it. Keep this table in step with
`core/crates/nerdr-core/src/terminal/vt.rs` and the app.

**Core**: answered, or sent to clients. **App**: what nerdr-app does with it.
The TUI is left out, as it only gets maintenance.

## Works

| Sequence | What | Core | App |
|---|---|---|---|
| SGR colors, bold, italic, faint, inverse, invisible, strikethrough | Text style | In the screen | Drawn |
| SGR 4, 4:3 | Single and curly underline | In the screen | Drawn |
| OSC 0, OSC 2 | Title | `events.title` | Tab and card |
| OSC 7 | Current directory | `events.cwd` | Repo and branch on the card |
| OSC 8 | Hyperlinks | `Style.link` | Cmd+click, menu |
| OSC 4, 10, 11, 12 and resets | Ask for and set colors | Answered from the display | Gives the theme |
| OSC 52, OSC 1337 Copy | Write to the clipboard | `events.clipboard`, text only, no clearing | Written when the terminal is on screen |
| OSC 7501 | Claude's status | `events.status` | Card state |
| DA, DSR, DECRQM, CSI t | Queries | Answered, also with no client | — |
| DECSET 1000–1006 | Mouse reporting | Encoded | Sent unless Shift is held |
| DECSET 1004 | Focus events | Encoded | Sent |
| DECSET 2004 | Bracketed paste | Encoded | Used for paste and dropped files |
| DECSET 2026 | Synchronized output | Holds the frame | — |
| DECSET 2031, CSI ? 996 n | Light or dark | Answered when a client gave a theme | Sends the theme |
| CSI ? u | Kitty keyboard | Encoded | Sent |
| DECSCUSR | Cursor shape | In the screen | Drawn |

## Not hooked up

| Sequence | What | Where it stops | Worth it |
|---|---|---|---|
| OSC 9;4 | Progress: percent, busy, error | No callback in the core | Yes: Claude Code sends it while it works |
| XTVERSION, `TERM_PROGRAM` | Who the terminal is | Nothing of ours: the core removes the inherited `TERM_PROGRAM` and leaves XTVERSION to libghostty's default | Yes: programs choose features by name |
| BEL | Bell | `events.bell` is sent, the app ignores it | Maybe |
| OSC 9, OSC 777, Kitty OSC 99 | Desktop notification | No callback | Little: OSC 7501 says the same for Claude |
| OSC 133 | Prompt, command and output marks | No callback | For shells: jump between commands |
| OSC 22 | Mouse pointer shape | Not read from the terminal | Little |
| OSC 52 `?` | Read the clipboard | No callback, on purpose | No: any program could read what the user copied |
| SGR 5 and blinking cursor | Blink | In the screen | Drawn without blinking |
| SGR 4:2, 4:4, 4:5 | Double, dotted, dashed underline | In the screen | Drawn as single |
| SGR 53 | Overline | In the screen | Not drawn |
| Kitty graphics | Images | Answers that it can | Not drawn, so programs think the image shows |
| OSC 5522 | Kitty clipboard | Same callback as OSC 52, not tried | — |
| OSC 66 | Kitty text sizing | Not hooked up | No |
| OSC 1, ConEmu OSC 9;x | Icon, ConEmu extras | Not hooked up | No |
