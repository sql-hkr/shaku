---
name: look-at-window
description: Use after changing Shaku's window (ribbon, panels, dialogs, status bar, themes, icons, canvas) or the length of a text in it, and whenever a picture of the running window is needed, to see it in both languages without disturbing the user's own window.
---

# Looking at the window

Tests do not see texts that overlap or are cut off. Take pictures and read them.

```bash
cargo build --release
mkdir -p "$TMP_DIR/home"      # a folder in your scratch space
HOME="$TMP_DIR/home" ./target/release/shaku --shot "$TMP_DIR/ja.png" --lang ja --size 1440x900 --do "LINE 0,0 1000,0;MLINE..." drawings/pump-room.shaku
```

- `--do` runs commands separated by `;`. A name alone with `...` behind it, such as `MLINE...`, starts the command and leaves it waiting, which shows its prompt.
- `--keys` then moves the mouse and presses keys, one after another: `400,300` goes to that place of the picture, `click`, `Down`, `Shift+Space`, and `'LI` types.
  Use it for what only shows under the mouse.
- The window opens drawings (`.shaku`, `.jww`, `.dxf`), not scripts. Turn a script into a drawing with `shaku run IN.txt -o IN.shaku` first.
- A `HOME` of its own keeps the user's settings, recent files and recovery copies out of it.
- Each picture opens a window for a moment and **takes the keyboard from the user**. Plan them, take few, never in a loop.
- To see a drawing and not the window, use `shaku render IN OUT.png`, which opens nothing.

## What to look at

- Both languages. Japanese names are often longer than their place: shorten the label and keep the full name in the tooltip.
- The smallest size, 760x480, if something was added to a bar.
- Another theme (`--do "THEME Light"`) if colors changed. Colors come from the roles in `theme.rs`, never from numbers in the code.

## The user's own window

- Never stop a `shaku` process that you did not start. Replacing the program with `scripts/bundle-macos.sh` is safe while it runs,
  but the user sees the change only after starting it again, so say so.
- Do not delete anything in `~/Library/Application Support/shaku/recovery`. Those are unsaved drawings.
