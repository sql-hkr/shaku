# Shaku

<img src="docs/banner.svg" width="880" alt="The icon of Shaku turning, and below it the commands with which AI draws a motor starter">

A light and fast 2D CAD program written in Rust, with a command line and an MCP server through which AI can draw.
It reads and writes the JWW files of Jw_cad, the most widely used free CAD in Japan. The interface is in English and Japanese.

> Shaku is at an early stage. It is mostly used on macOS. On Windows 11 and Ubuntu 24.04 it has been tried only briefly.
> Keep a copy of drawings that matter before you open them.

![The window of Shaku with the plan and section of a pump room](docs/window.png)

- **Drafting**: lines, polylines, circles, arcs, ellipses, splines, multilines, hatches, dimensions, leaders, tables, trim,
  extend, fillet, arrays, polyline editing and more, with object snaps, grips, polar tracking, object snap tracking, layers,
  groups, blocks, external references and images.
- **Editing**: quick select, find and replace, changing many objects at once, aligning, even spacing and joining walls.
  The last command can be run again with other values.
- **Symbols**: more than 550, for relay control, power distribution, ladder diagrams, electronics, logic, piping, HVAC and
  plumbing, instruments, house wiring, fluid power, architecture, furniture, and mechanical drawings with welds.
  Furniture and fixtures keep their real size at any drawing scale.
- **Schematics and piping**: Placing a symbol cuts the wire; wire numbers, coil and contact cross references and parts
  lists are made for you.
- **Themes**: dark and light.
- **MCP**: AI agents such as Claude draw in few steps and find their own mistakes. An open window shows the drawing as it is made.

The picture shows one of the finished drawings in [`drawings/`](drawings): a pump station with its room, piping, control circuit and a shaft.
Each comes with the script it was made from.

## Installing

Take the file for your system from the newest of the [releases](https://github.com/sql-hkr/shaku/releases):

| System | File | |
|---|---|---|
| macOS 11 or later, Apple silicon | `.dmg` | Open it and drag Shaku onto Applications |
| Windows 10 or later, 64-bit | `.zip` | Unpack it and open Shaku in the folder |
| Ubuntu 22.04 or later, 64-bit (x86) | `.deb` | Run `sudo apt install ./shaku-*.deb` in the folder of the file |

On macOS, [Homebrew](https://brew.sh) can install it instead, together with the command `shaku`. New versions then come with
`brew upgrade --cask shaku`.

```bash
brew install --cask sql-hkr/tap/shaku
```

Shaku is not signed yet, so macOS and Windows stop it the first time:

- **macOS**: try to open it, then go to System Settings → Privacy & Security and choose Open Anyway
- **Windows**: choose More info → Run anyway

Once a day, the window asks GitHub whether there is a new version and says so in the status bar. It sends nothing about you or your
drawings and downloads nothing. To turn it off, open Options.
To change to a new version, quit Shaku and install it in the same way over the old one. Settings and drawings stay.

## Building

Needs Rust 1.96 or later.

```bash
cargo run --release
cargo run --release drawings/pump-room.shaku     # with a drawing
```

To build an app for macOS (`target/Shaku.app`), which also needs Python 3:

```bash
scripts/bundle-macos.sh
```

To build a package for Ubuntu (`target/shaku-….deb`), on Ubuntu with Python 3, and install it:

```bash
scripts/bundle-ubuntu.sh
sudo apt install ./target/shaku-*.deb
```

## Formats

| Format | Read | Write | |
|---|:-:|:-:|---|
| `.shaku` | ✓ | ✓ | Own format, keeps everything |
| `.jww` | ✓ | ✓ | Jw_cad. Dimensions and hatches are written as plain lines and texts. Pictures are shown and written with their data. Those cut to a part show as a frame with their name |
| `.dxf` | ✓ | ✓ | Writes 2007 and R12. Only 2007 keeps layouts and groups. Pictures are read if they lie in the same folder; only their frames are written |
| `.dwg` | ✓ | | The formats of AutoCAD 2000 to 2006 and from 2010 on. Those from 2013 on were checked with real files. Drawings are saved in another format |
| `.pdf` `.svg` `.png` | | ✓ | With layouts, a PDF has a page for each |
| `.csv` | | ✓ | Parts list |

JWC (Jw_cad for DOS) and DWG of AutoCAD 2007 to 2009 are not supported. Convert JWC to JWW with Jw_cad, and DWG to DXF or a newer DWG.
Objects that cannot be read are reported by kind and number. They stay in the file until you save over it, so Shaku names them again and asks first.
JWW files of version 6.00 and 7.00 were tried with Jw_cad. Shaku opens others too, and says that they have not been tried.
JWW files are written for Jw_cad 6 and later. If a text has characters such as `é` or emoji, they are written the way Jw_cad 10 does, and Shaku says so.

## Autosave

Every minute, Shaku keeps a copy of drawings that are not saved. It never touches your own file.
After a crash, the next start offers to restore them. Change the interval in the settings (`OPTIONS`).

When a drawing is saved over, by you, an AI or `shaku convert`, Shaku keeps what the file held before: the last 20 versions of each drawing, or as many as you choose.
`DWGHISTORY` (File > Drawing history…) lists them with date and size and opens one as a new drawing. They lie with the settings of Shaku, not beside the drawing,
and together take at most 1 GB. `shaku history plan.jww` lists the files.

## Printing

`PLOT` (⌘P, or Ctrl+P on Windows and Linux) shows a preview and lets you choose the area, the paper (A0 to A5, JIS B2 to B5),
the orientation and the scale. On the paper of the drawing, the print is true to the scale of the drawing. `PLOTWINDOW` prints a part of it.
Each color can have a lineweight (`PENWIDTH`). The printing widths of JWW files are read and written.

On macOS and Linux, sheets go straight to the printer. On Windows, or when no printer is found, choose
"Open as PDF" and print from the viewer at 100 %.

## Layouts

A layout is a sheet with views of the one model, each at a scale of its own. The `+` below the drawing area makes one that shows the whole model.
Switch with the tabs; a right click renames, copies or deletes.

| Command | |
|---|---|
| `LAYOUT` | `N` makes a layout, `S` goes there, `C` copies, `R` renames, `D` deletes, `?` lists |
| `MVIEW` | Places a viewport. Two corners, or `F` for the whole sheet, show all of the model. `NE` takes a part of the model, a scale and a place |
| `VPLAYER` | Freezes or thaws layers in the selected viewports only |
| `MODEL` | Goes back to the model |

On a clean screen, the row with the layouts is shown only for drawings that have some. `LAYOUT N name` makes the first.

Each layout has its own sheet size (`PAPER`). The sheet itself is always 1:1; select a viewport to change its scale in the status bar or the side panel.
The frames of viewports are on the layer `VIEWPORT`, which does not print. JWW and DXF R12 files get the model only, and Shaku says so.

## Use

Shaku starts with a clean screen that leaves nearly all the room to the drawing. Click Home or another heading in the top row, and its buttons open over the drawing.
Move on to the next heading to see its buttons. Symbols has all fields, from circuits and piping to architecture.
If the tabs of the drawings do not fit, there is one like `2/3 name` that opens a list.

`CLEANSCREENOFF` (⌘0, or Ctrl+0 on Windows and Linux) changes to the screen with all panels, and `CLEANSCREENON` or the same key goes back.
`PROPERTIES` (⌘1, Ctrl+1) opens and closes the side panel with properties and layers.

Type a command or its short name, then Enter or the space bar. A part of the name is enough: the command marked in the list runs, so `OFFS` and Enter is `OFFSET`.
Letters may be left out (`LMC` is `LAYMCUR`), and of commands that fit equally well the one used last comes first. The list also shows the short names, to be learned in passing.
With the Japanese interface, the Japanese names can be typed in Roman letters, such as `IDO` for 移動.

`100,50` is a point, `@100,0` is relative to the last one, `@100<45` is a length and an angle, and a single number is a distance towards the pointer.
Numbers can be calculations, such as `1820/2+45` or `sqrt(2)*100`; angles are in degrees.

The wheel zooms (on a trackpad two fingers pan and a pinch zooms), the middle button pans, and a right click confirms.
The status bar tells what the mouse buttons and keys do at the moment. Its icons switch the drawing aids; those that are on are bright and underlined.
With no command running, a right click on an object opens a menu that suits its kind: other commands for a text than for a symbol or a line.
Dragging from left to right selects what is enclosed, from right to left also what is touched.
F3, F7, F8, F9, F10 and F11 switch object snap, grid, ortho mode, snap mode, polar tracking and object snap tracking.

### The same again

Select other objects and press `.` to do the last change to them, with the same answers. The command is called `AGAIN`. If nothing is selected, it asks for the objects.

- **Move, rotate, mirror and the like**: a base point on the first objects goes to the same place of the new ones. One elsewhere, such as the center of a gear or the axis of a building, stays where it is.
- **Lines, rectangles, text and so on**: only the new place of the first point is asked for.
- **Offset, fillet and others that ask for one object at a time**: the distance or radius is kept, and you point at the objects.

Zooming or measuring in between makes no difference: it is the last change to the drawing that counts.

### Checking mistakes and changes

After every change the drawing is checked in the background, and the status bar shows the number of problems, or a check mark. Click it or type `CHECK` for the list.
What `FIND` has found and what an AI has changed are shown in the same list. `]` goes to the next place and `[` to the one before; each is zoomed to and marked.

- Checked are pins that are not connected, contacts without a coil, dimensions whose text differs from what they measure or that do not add up, a title block with another scale than the drawing, lines drawn twice, line ends that just miss, overlapping text, text too small to read, anything beyond the sheet, and more.
- "Take back" undoes one change of an AI and leaves the others, and "Bring back" returns it. While you look at a change, what was there before is shown with it. The AI is told.
- Problems a file already had when it was opened are shown in a quieter color. Those that came later are counted as in `(+1)`.
- If the check of a large drawing takes more than a second, it runs by itself only while the list is open.

### Comparing drawings

`COMPARE` (File > Compare drawings…) shows what differs from another file, which counts as the older one: red is what only that file has, green what only the drawing has, gray what both have.
`]` and `[` go through the places, and "CSV…" saves them as a table. `DWGHISTORY` compares with an earlier version of the same drawing. Close the list to see the drawing as usual.
A drawing and its own JWW or DXF file have no differences, so what somebody else has changed in the file stands out. `shaku compare old.jww new.jww` does it without a window.

### Editing

The commands are under the heading Edit.

| | |
|---|---|
| Adjust the last command | When a command ends, the side panel shows the values you gave. Change one and the command runs again with it |
| Change many objects | With several objects selected, the side panel shows what they share. `*` marks values that differ |
| `SELECTSIMILAR` (`SIM`) | Selects objects of the same kind, layer, color and so on. `SIM` and `INV` (invert) also work while a command asks for objects |
| `QSELECT` (`QS`) | Selects by kind, layer, color, linetype, weight, text height and block |
| `FIND` (⌘F) | Finds and replaces text, dimension text and tags. Text on locked or hidden layers is left alone and counted. Scripts and MCP tell capital from small letters |
| `LAYISO`, `LAYUNISO` | Shows only the layers of the selected objects, and brings the others back |
| `ARRANGE`, `DISTRIBUTE` | Lines up edges or centers, and spaces objects evenly |
| `ALIGN` | Moves objects by one pair of points, or moves and turns them by two. It can also fit the length |
| `OVERKILL` | Leaves one of identical objects, and makes one line of those that overlap or continue each other. Objects on another layer or in another color stay |
| `DRAWORDER` | Moves objects to the front, to the back, or above or under others. Every file format keeps the order |
| Objects on one another | Where several lie, the cursor shows `1/3 Line`. Shift+Space goes on to the next, and a click takes it |
| `ISOLATEOBJECTS`, `HIDEOBJECTS` | Shows only the selected objects, or hides them. The status bar shows how many are hidden; click there or type `UNISOLATEOBJECTS` to bring them back. Files always contain everything |
| `M2P` | Typed where a point is asked for, it takes the middle between the next two points |
| `DIVIDE`, `MEASURE` | Puts points or blocks along an object, in equal parts or at a fixed distance |
| `WALLJOIN` | Joins the lines of walls that meet inside a box |
| Object snap tracking | Stop for a moment on a snap point while a command asks for a point, and the cursor follows lines through it. A number is the distance along that line |

### More for drafting and dimensions

| | Commands |
|---|---|
| Draw | `XLINE`, `RAY`, `DONUT`, `REVCLOUD`, `WIPEOUT`, `BOUNDARY`, `BREAKLINE`, and `ROOMTAG` for the name and area of a room |
| Modify | `PEDIT`, `LENGTHEN`, `REVERSE`, `BLEND`, `ARRAYPATH`, `EXTRIM`, `NCOPY`, `HATCHEDIT`, `SETBYLAYER`, `CHSPACE`, `OOPS` |
| Dimensions | `DIMBASELINE`, `DIMORDINATE`, `DIMARC`, `QDIM`, `DIMSPACE`, `DIMEDIT`, `DIMTEDIT`, `CENTERMARK`, `CENTERLINE`, `TOLERANCE` |
| Text | `SCALETEXT`, `JUSTIFYTEXT`, `TCASE`, `TCOUNT`, `TORIENT`, `TEXTFIT`, `TXT2MTXT` |
| Layers | `LAYOFF`, `LAYON`, `LAYFRZ`, `LAYTHW`, `LAYMCH`, `LAYCUR`, `COPYTOLAYER`, `LAYMRG`, `LAYDEL`, `LAYERP`, `LAYERSTATE` |
| Groups and blocks | `GROUP`, `UNGROUP`, `ATTDEF`, `BLOCKREPLACE` (`*` for selected ones only), `COUNT`, `RENAME` |
| Files | `WBLOCK`, `XATTACH`, `IMAGEATTACH` (PNG, JPEG, BMP) |
| Measure and view | `MEASUREGEOM`, `MASSPROP`, `VIEW` |

- An external reference is read again from its file whenever the drawing is opened. If the file is missing or on another server than the drawing, what was there last is shown, and Shaku says so.
- Images are kept in the drawing. The file they came from is not needed.
- Attributes made with `ATTDEF` get their values with `TEXTEDIT` once the block is inserted.
- A DXF in metres, inches or another unit is shown in millimetres and written in its own unit again. As in AutoCAD, `INSUNITS` changes the unit and leaves the numbers in the file as they are.
- JWW has no frozen layers. They are hidden in the file, and Shaku says so.
- JWW and DXF R12 get construction lines and rays as lines as long as the drawing, and no wipeouts. Shaku says so when it writes them.

## Without a window

```bash
shaku convert plan.jww plan.dxf
shaku render plan.jww plan.pdf
shaku print plan.jww --paper A3 --scale 100
shaku run examples/motor-starter.txt -o motor.shaku
shaku parts motor.shaku -o parts.csv
shaku compare old.jww new.jww -o changes.csv
```

After `cargo build --release` the program is `target/release/shaku`. `shaku --help` lists everything.

## MCP server

Connect the AI apps you use, once:

1. Open File > Connect AI apps… (also in the settings, under "AI apps").
2. Choose the folder the AI may read and write. It has no access to anything outside.
3. Tick the apps, press "Connect the chosen apps", and restart them.

The list shows which of these are installed: Claude Code, Claude Desktop, Codex, Gemini CLI, Antigravity, GitHub Copilot CLI,
Visual Studio Code, Cursor, Windsurf and Zed. The places where macOS, Windows and Linux keep their settings are known. Only the `shaku` entry
in the settings of each app is written, and "Disconnect" removes it.

For any other app, "Copy the settings for another app" copies this, ready to paste into its MCP settings:

```json
{ "mcpServers": { "shaku": { "command": "/path/to/shaku", "args": ["mcp", "--show", "--root", "/path/to/drawings"] } } }
```

When the AI begins to draw, the drawing appears, and is kept up to date, in a tab with the name of the AI app, such as Claude or Codex. `--show` opens a window for the first drawing if there is none.

- Select objects in the window and the AI is told which: "move this 500 to the right" works.
- Edit that tab and that drawing stays yours; the AI goes on in another tab.
- After each step the AI is told what has changed and what is wrong: loose wires, overlapping texts, objects off the sheet and more.

The commands made for this are useful by hand too.

| Example | |
|---|---|
| `CIRCUIT 40,270 200 1 "PB_B:PB2 (PB_A:PB1 \| A:MC1) COIL:MC1"` | A sequence circuit from text: in series, brackets for parallel branches, the load last |
| `DOOR 15460,12000 800 E S` | Cuts a wall and draws a door (place, width, opens towards, hinge end) |
| `WINDOW 12700,10000 1600` | A window in a wall |
| `LINE MC1.2 #12.mid` | Pins and points of objects instead of coordinates |

Drawings saved elsewhere are reloaded too, unless they have unsaved changes.

### The AI cursor

An AI can put a cursor of its own into the drawing, apart from the mouse. The window shows it as an arrow with the name of the AI app, such as Claude. What the AI has added is highlighted for a moment.

| Example | |
|---|---|
| `CURSOR 2000,1500 H 90` | Sets place and heading. The answer names what it touches and how far the next objects are on all four sides |
| `LINE ^ ^F` | A line from the cursor to the next object ahead. `^L` `^B` `^R` are left, behind and right |
| `CIRCLE ^500,-200 100` | A circle 500 ahead and 200 to the right |
| `CURSOR ^1000,0 T 90` | Goes 1000 ahead and turns left |

Drawing does not move it. Move it and write the same lines again, and the same shape appears there, turned.

### Different from AutoCAD

Names and the order of the input follow the AutoCAD command line (`LAYER`, `HATCH` and `ARRAY` as with a `-` in front). What differs:

- `DWGSCALE`, `ARRANGE`, `DISTRIBUTE`, `WALLJOIN`, `DOOR`, `WINDOW`, `SYMBOL` and a few others are commands of Shaku that AutoCAD does not have.
- Some other names work too, such as `DLINE` for `MLINE` or `PRINT` for `PLOT`.
- `DWGSCALE` also changes the default height of texts, the default scale of hatches and `LTSCALE`, so that they look the same on paper. All three are in drawing units: at 1:100 a text height of 250 is 2.5 mm.
- The width of `MLINE` (`S`) is the distance of the lines itself, not a factor of a multiline style.
- `_` in scripts is Enter. In front of a command name, as in `_LINE`, it is accepted too.
- `ARRAY` makes separate objects. Their number cannot be changed afterwards.
- There is no AutoLISP. Values and loops, below, take its place.

### Values and loops

The tools for AI programs, `shaku run` and scripts can calculate and repeat, so nobody has to write the same thing out many times.

```text
w = 3640
FOR i IN 0..5: LINE {i*w},0 {i*w},9000
FOR x,name IN 0,LDK {w},"Bed room":
  TEXT MC {x+w/2},4500 250 0 "{name}"
END
```

- `name = calculation` names a value; `{…}` puts a result into coordinates, texts and labels.
- After `IN`: ranges (`0..5`, `0..9000..910`), single values, or several at once with commas between them.
- `{i:02}` gives 01, 02 …, `{h/1000:.2}` two decimals, `{w:,}` 3,640.
- `+ - * / % ^`, `pi` and `sqrt sin cos tan asin acos atan atan2 min max round floor ceil abs`; angles in degrees.
- A loop with a mistake in it is taken back as a whole. Write `{{` for a brace.

Examples: [`examples/column-grid.txt`](examples/column-grid.txt), and the larger scripts in [`drawings/`](drawings).

## Profiler

F12 or `PROFILE` shows the time of each frame and where it went. "Save trace…" writes a JSON file for
[Perfetto](https://ui.perfetto.dev). `--profile` measures work without a window.

```bash
shaku convert plan.jww plan.dxf --profile trace.json
```

## Development

The design is described in [docs/DESIGN.md](docs/DESIGN.md), and [AGENTS.md](AGENTS.md) has the rules for changes.

```bash
cargo test --workspace
```

Set `SHAKU_JWW_SAMPLES` or `SHAKU_DWG_SAMPLES` to a folder with JWW or DWG files to test with those as well.

## License

GPL-3.0. No code of other CAD programs is used.

AutoCAD, DWG and DXF are trademarks of Autodesk, Inc. Other names belong to their owners. They are mentioned here only to say what
Shaku works with or resembles: it is an independent project, not connected with or endorsed by Autodesk or the author of Jw_cad.
