# Shaku: instructions for agents

A 2D CAD program in Rust: AutoCAD's command line, Jw_cad's files (JWW), and an MCP server through which AI does most of
the drawing. People mainly use the window to check. It competes on being light and easy to maintain, so prefer the
smaller change and the fewer words. The design and its reasons are in `docs/DESIGN.md`; read the section on the part you change.

## Rules

- **Write everything from scratch.** Never copy or port code, symbols, icons or texts from other CAD programs, SolidCraft
  included. Formats come from published specifications and from studying real files. If neither says how something works, do not guess.
- **No parametric features**: no feature history, constraints or dimensions that drive the shape. The owner decided this; do not propose them.
- **Never run `cargo fmt`.** The source is laid out by hand, with tables of one entry per line. Match the code around you.
- **AutoCAD's words.** Names of commands, their options, the order of the input and both languages of the interface follow
  AutoCAD: 画層, オブジェクト, 尺度, not レイヤー, 図形, 縮尺. A renamed command keeps its old name as an alias.
- **Everything is a command.** The window, scripts, the CLI and MCP all run the table in `crates/shaku-engine/src/cmd/mod.rs`.
  Nothing that changes a drawing lives only in the window.
- **Dependencies point one way**: `shaku` → `host` → `engine` → `symbols` → `core`. `io` and `render` need only `core`, and `host` uses them.
  Only `shaku` knows egui. New crates need a licence that goes with GPL-3.0.
- **Never lose a drawing.** Broken files give an error, not a panic. What cannot be read or written is counted and shown, not dropped in silence.
- **Keep replies to AI short.** What MCP sends costs every user tokens, so tests limit its size. Shorten something before raising a limit.
- Comments, `README.md` and `docs/DESIGN.md` are in English. Comments and `docs/DESIGN.md` say why, not what.
- **Files before functions.** What comes first when aims collide, and what is left out on purpose, is in `docs/DESIGN.md`, section 1.

## Issues

- One issue is one pull request that can be started now. Decisions are made before, by the owner.
- Title: what is true afterwards, in the words of a user. `bug` needs the steps, what happens and what should happen.
- Sections: Why (who is stuck, and what happens today), What (at most five points), Done when (checks that pass or fail: a command, a file, a number), Not part of this, Notes.
- Repeat a fault with the current version before reporting or mending it. Dependencies are set as "blocked by", not only written.
- P0: drawings can be wrong or lost unnoticed. P1: the next few, no more than about five that can be started. P2: after that. P3 and P4: when there is time. `needs owner`: hardware, money or an account.
- A way to attack the users of Shaku is not written into a public issue: tell the owner.

## Where things are

| Crate | Contents |
|---|---|
| `shaku-core` | geometry, objects, the drawing with its layouts and undo, editing operations, snaps |
| `shaku-io` | DXF, JWW, DWG (reading), `.shaku` |
| `shaku-render` | drawing → lines and areas; SVG, PDF, PNG, the print layout |
| `shaku-symbols` | the symbol library, nets, circuits from text |
| `shaku-engine` | commands, reading of input, scripts, selection, the search in the command line, the check for mistakes, translations (`locales/ja.txt`) |
| `shaku-host` | CLI, MCP server, recovery, printers, settings of AI apps |
| `shaku` | the window |

`examples/` has scripts to try. `drawings/` has a pump station: its room, piping, control circuit and a shaft. The `.txt`
script is the source of the `.shaku`, `.dxf` and `.jww` with the same name: change it and run it again for each, with `--lang ja`.

## Commands

```bash
cargo run --release                                    # the window
./target/release/shaku run IN.txt -o OUT.pdf           # a script, without a window; also render, convert, info, parts
cargo test -p shaku-engine                             # one crate while working
cargo test --workspace --no-fail-fast                  # everything, before saying it is done
CARGO_TARGET_DIR=target/clippy cargo clippy --workspace --all-targets   # must stay without warnings
cargo run --release -p shaku-host --example speed      # how long opening, picking, PDF … take with 100,000 objects
scripts/bundle-macos.sh                                # target/Shaku.app; on Ubuntu scripts/bundle-ubuntu.sh makes a .deb
```

- Clippy has its own target folder so that it can run at the same time as the tests.
- `SHAKU_JWW_SAMPLES=<folder>` adds tests with real JWW files. They may not be redistributed: read them there, never copy them into the repository.
- `shaku` with an unknown first word opens a window. Use the subcommands above when no window is wanted.
- Tests go into the existing file of that area, and check numbers that can be worked out by hand.

## Skills: read the one for your task

They are in `.agents/skills/`; `.claude/skills` is a link to it (on Windows: Developer Mode and `git config core.symlinks true`).

| Skill | When |
|---|---|
| `.agents/skills/add-symbol/SKILL.md` | a symbol or a field of symbols, new or corrected |
| `.agents/skills/add-command/SKILL.md` | a command, an option, a prompt, any text shown to the user, translations |
| `.agents/skills/look-at-window/SKILL.md` | after a change to the window, or for a picture of it |
