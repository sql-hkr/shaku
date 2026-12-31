---
name: add-command
description: Use when adding, renaming or changing a command of Shaku, its options, prompts or messages, or any text shown to the user, including Japanese translations and what the MCP server tells AI about commands.
---

# Adding or changing a command

A command is one function and one line in the table `COMMANDS` in `crates/shaku-engine/src/cmd/mod.rs`. The window, scripts,
the CLI and MCP get it from there.

## Steps

1. **Name it as AutoCAD does**: the English command name, its usual short form, and its official Japanese name as aliases. Take the
   order of the input from AutoCAD's command line form (the one with `-` in front, where there is one). Look it up in
   Autodesk's own help instead of remembering it. If AutoCAD has no such command, choose a plain word. When renaming, the old name stays as an alias.
2. **Write the function** `fn(&mut Io) -> Res` in the file of its area in `src/cmd/`. It asks from top to bottom:

   ```rust
   let a = io.point(m!("Specify first corner"))?;
   let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
   ```

   It runs again from the start with every input and for every preview. It must therefore depend only on `io`: no files,
   no clocks, nothing kept outside. What belongs to the window goes through `io.request(…)`. Geometry belongs in `shaku-core`.
3. **Add the line to the table**. `usage` is what AI reads to use it, so give the order of the answers briefly:
   `c("WALLJOIN", &["HOURAKU", "包絡処理"], Modify, "Join walls", "corner corner", arrange::join_walls)`.
4. **Translate**: `m!("…")`, labels and options (`.key("X", "Label")`, on one line) are written in English, and that text is the key.
   Add `English = 日本語` to `crates/shaku-engine/locales/ja.txt`, with as many `{}` as the English. A key has one translation only, and tests find missing and double ones.
   If a Japanese name has a word that `locales/ja-yomi.txt` does not know, a test asks for its reading; it lets people type the name in Roman letters.
   Words: 画層, オブジェクト, 尺度, 作成, ポリゴン, 1点目を指定, もう一方のコーナーを指定, 目的点を指定. No spaces inside katakana compounds.
5. **Window**: to put it on the ribbon, add it to the tab in `crates/shaku/src/ui.rs` and draw an icon of your own in `icons.rs`.
6. **MCP**: `help` lists it by itself unless `usable` in `crates/shaku-host/src/mcp.rs` leaves out its group. Mention it in the
   text `DRAW` only if AI needs it in most drawings: every user pays for that text all the time, and a test limits it.
7. **Test** in `crates/shaku-engine/tests/engine.rs`: run a script and compare with numbers worked out by hand. Test a wrong input too,
   and Japanese names in `tests/japanese.rs`.
8. If people should know about it, add it to `README.md`. If it changes how things work inside, to `docs/DESIGN.md`.

## Check

```bash
cargo test -p shaku-engine -p shaku-host
printf 'RECTANG 0,0 100,50\nYOURCOMMAND …\n' > IN.txt && ./target/release/shaku run IN.txt -o OUT.png
```

Look at the picture. If the window changed, or a text got longer, also follow `look-at-window`.
