# The design of Shaku

Shaku (尺, the Japanese foot) is a general 2D CAD program written in Rust. It aims for two things at once: the feel of
the AutoCAD family, with its command line, and the exchange of data with Jw_cad (JWW), which is
widely used on Japanese building sites.

## 1. Principles

| Subject | Decision | Reason |
|---|---|---|
| Code | All of it new. What other CAD programs do, and what their users report, is studied; none of their code, symbols, icons or texts is taken | To keep the licence clean |
| Basis for the formats | Published specifications (JWW: `jwdatafmt.txt` from jwcad.net, DXF: the public Autodesk reference) and the study of real files | As above |
| Dependencies | Only crates under MIT, Apache-2.0, BSD and similar licences | They go together with the GPL-3.0 of Shaku |
| Coordinates | `f64`, real size in mm, Y upwards | Precise even at the large coordinates of buildings. They become `f32` only after the change to screen coordinates |
| UI | egui (wgpu) | One code base for Windows, macOS and Linux |
| Languages | Japanese and English. The English text is the key, and each other language is one file in `locales/` | A new language is only a new file and its line in `LANGS` |

One idea was taken from elsewhere, as a concept and not as code: the window and scripts both go through the same named
commands. Every command can therefore be tested without a screen.

### What comes first

An AI draws and a person answers for the drawing. When two aims are in each other's way, the upper one wins:

1. **No drawing is lost or changed without a word.** What a file format cannot hold, what was not understood and what somebody else has saved meanwhile is told before it is too late.
   Reading back with our own reader proves little, as a mistake in both goes unseen. A format counts as working when another program has opened the file.
2. **The person has the last word.** One sees what an AI has done and can take back any part of it. Only one side writes a drawing at a time, so nobody's work is overwritten by a merge.
3. **Light and fast.** Size, memory, start, the tokens an AI reads and the code to maintain all count. Every limit has a test or a measurement, because such things grow unnoticed.
4. **Easy to begin with.** Nothing is reachable in one place only, and nothing can be hidden without a way back.
5. **More functions** come last. The smallest version that solves the problem of a real user is built, and what is open gets finished before something new starts.

Other open CAD programs show why this order: with hundreds of commands and weekly releases, many of their reports are about files that other programs refuse, lost objects, releases that became slower and clicks that are not taken.

### What is left out on purpose

| Left out | Why |
|---|---|
| Feature history, constraints, dimensions that drive the shape | A drawing says what is there. Conditions may be checked, but never move anything |
| Writing DWG | The format is not published, and nobody here can check the result in AutoCAD. A file it refuses is worse than a DXF |
| LISP, plug-ins, code in drawings | Values, `{…}` and `FOR` cover the need. Foreign code is a risk, and its dialects never end |
| 3D, land surveying, GIS, building models | Other trades with other data, each as large as Shaku |
| Several writers in one drawing at once | Nobody has asked for it, and it needs locks or merging |
| Panels to move and dock | Many small faults for little use. What does not fit a small screen moves into a menu |

## 2. Structure

```
shaku (GUI)
 ├─ shaku-host     use without a screen: opening and saving files, CLI, MCP server
 ├─ shaku-engine   command engine, selection, undo, reading of input, translation   (independent of the GUI)
 ├─ shaku-symbols  symbols for electricity, ladder diagrams, piping and more, and the analysis of connections
 ├─ shaku-render   drawing → lines and areas, fonts, SVG/PDF/PNG
 ├─ shaku-io       reading and writing DXF / JWW / .shaku, reading DWG
 └─ shaku-core     geometry, objects, the drawing model, editing operations, snaps     (independent of I/O)
```

Dependencies go one way only, from top to bottom.

## 3. The drawing model (shaku-core)

- `Document` = objects (`BTreeMap<Id, Arc<Entity>>`) + tables (`Arc<Tables>`: layers, linetypes, blocks, settings).
  IDs only grow, and they are the drawing order too, except for objects moved by DRAWORDER: `Tables::order` gives those another place.
  An object therefore keeps the number an AI knows it by. Files store objects in this order and need nothing else for it.
- `Tables::hidden` lists objects hidden one by one (ISOLATEOBJECTS). It can be undone, but it is not saved, and a file always contains
  everything. A tab that follows an AI goes on following it, because hiding is not an edit.
- `Entity` = common properties (`Props`: layer, color, linetype, lineweight) + shape (`Kind`).
- `Kind`: Line, Ray (one end or none), Circle, Arc, Ellipse, Polyline (bulge), Spline (NURBS), Point, Text, Dimension, Hatch, Insert, Image, Viewport.
- **Undo**: changes go only through `insert / replace / remove / tables_mut`, and each transaction records the `Arc`
  before and after. The drawing as a whole is never copied.
- **One form for curves**, `Curve` (Line / Arc / Ellipse / Spline): intersections, splitting and nearest points are in one
  place, shared by trim, extend, fillet, snaps and the search for hatch boundaries.
  Pairs of lines and arcs are solved exactly. For the others, polylines give a first estimate and Newton's method finishes it.
- **Annotation scale**: `settings.scale` (100 for 1/100). Text heights, arrows and linetype patterns are kept in mm on paper
  and multiplied by the scale to get the real size.
- **Too many to tell apart**: seen from afar, thousands of objects are within reach of the cursor. Picking and snaps then take only the
  nearest hundred or so, and look farther only if none of them will do (`Document::around`).
- **Finding what is near** (`index`): the drawing keeps the boxes of its objects sorted into squares, so picking, snaps and windows look
  only at a few of them. Changes are noted and entered at the next question, so drawing many objects costs nothing extra.
  A test compares it with looking at everything over thousands of random changes.
- **Lines without end** (XLINE, RAY) are a point and a direction. For cutting and snapping they are lines longer than any drawing. They do not count
  for the extents, and are drawn as far as one can see (`Options::area`), so the window makes them anew for every picture and keeps them out of its buffers.
- **A wipeout** is a hatch filled with the colour of the background (`HatchFill::Mask`): the drawing order alone decides what it hides.
- **Groups** are a number in `Props`. Copies get new numbers, and clicking one member selects all. MCP and scripts still mean one object by `#id`.
- **Attributes**: a text with a `tag` is only the makings of one. BLOCK turns it into an `AttDef`, and each insert has its own values.
- **Attached drawings** are blocks with a `source`. Their contents are saved too, so nothing is missing if the file is gone, and `files::refresh`
  replaces them when the drawing is opened. Blocks inside are named `drawing|block`, so they never mix with others of that name.
  Two drawings can have each other attached: contents go four levels deep and end there.
  What a drawing says must not make the program talk to another computer, and on Windows looking for a file is enough to sign in on its server.
  So `files::elsewhere` decides by the text of the path, before anything is looked for. Only the server the drawing itself is on is asked.
- **Duplicates** (`overlap`, OVERKILL): only objects with the same properties are compared. The first one drawn stays and grows over the others.

### The model and the layouts (`layout`)

- A layer is off for the moment and frozen on purpose. Both hide it, but `ALL` takes what is off and leaves what is frozen,
  and the current layer cannot be frozen. One state for both would undo what somebody else has put away.
  As in AutoCAD, making a layer current turns it on. One can still turn it off afterwards, and is told.
- Nothing on a locked layer changes, and new objects may go onto it. A command that goes through the drawing itself leaves out what is locked and
  says so, or refuses if half of it would be wrong. What is about the whole drawing takes everything along: its scale and unit, the name of a
  block, a deleted layout, a group. A test runs all commands on locked drawings, so a new one is checked without anybody thinking of it.
- Objects lie in *spaces*: the model (0) and one for each layout. All share the ids, the layers, the blocks and one history of undo.
- `Document` always looks at one space, and `iter`, `get`, `extents` and the settings for scale and sheet mean that one. Commands therefore work on a
  layout without knowing of it. What concerns the whole drawing (deleting layers, PURGE, what MCP reports) uses `everywhere` and `lookup`.
- `switch` is not a change: no undo step, no new revision, nothing to save. A step remembers its space, so undo shows what it takes back.
- A layout is a sheet at 1:1. Only its viewports have scales, so DWGSCALE refuses to work there.
- A `Viewport` is an object with a frame on the sheet and a point, a scale and an angle in the model. Moving and stretching work as for any other.
  Moving a side uncovers more of the model and leaves what is there in place.
- New viewports go on the layer VIEWPORT, which does not print. If a layer of a viewport is off, only its frame disappears.
- Left out: working in the model through a viewport (MSPACE), as one tab away the same is simpler; frames that are not rectangles;
  and turning by other than quarter turns, where only the frame moves along.

## 4. File formats (shaku-io / shaku-render)

| Format | Read | Write | Notes |
|---|:-:|:-:|---|
| `.shaku` | ✓ | ✓ | Shaku's own format (JSON). Nothing is lost |
| `.jww` | ✓ | ✓ | Reads Ver. 3 to 7 and later, tried with real files of 6.00 and 7.00. Writes the format of Ver. 6.00, or 7.00 for pictures and Unicode |
| `.dxf` | ✓ | ✓ | Reads ASCII and binary, from R12. Writes 2007 (UTF-8) and R12 (Shift_JIS) |
| `.dwg` | ✓ | – | AutoCAD 2000 to 2006 and 2010 onwards, not 2007 to 2009 |
| `.svg` `.pdf` `.png` | – | ✓ | For printing and sharing. Text becomes outlines |

### How JWW is mapped

- The binary is an MFC `CArchive`. Objects and classes share one running number: `0xFFFF` = a new class, `0x8000|n` = a class seen before.
- The layout depends on the version of the file. Real files were read only of 6.00 and 7.00 (`TRIED`). Others are read by the published description,
  and Shaku says so, because a wrong number in a drawing does not show. Add a version there once a real file of it was compared with Jw_cad.
- Coordinates are **paper sizes** (mm on paper, with the origin in the middle of the sheet). Reading multiplies them by the
  scale of the layer group to get the real size, and writing divides them again.
  Drawings made in Shaku have their origin at the lower left of the sheet, so writing moves them to its middle (`Settings::sheet`).
- The 16 groups × 16 layers become layers named `G-L name` (for example `0-1 Walls`). The scales and names of the groups are kept too.
  Layers that do not follow this rule are given a free layer when writing.
- Line colors 1 to 9 become ACI colors, and the SXF extended colors become TrueColor by the color table in the file.
- A dimension object is read as a dimension if its value and its two points can be recovered, otherwise as lines and text.
- The font name, bold and italic of a text are kept for writing them back (`Text::font`). Shaku itself draws all texts with one font.
  The real files at hand hold only the usual font, so the numbers for bold and italic come from the published format alone.
- Pictures are kept as `Kind::Image` with their position, size and contents, and writing restores them. If Jw_cad was told to show a part of one,
  only a frame and the file name are shown: what those numbers mean is not known.
- The patterns of the line types and the way points are drawn are kept for writing them back (`Settings::jw`). Shaku draws its own dashes.
  Drawings made in Shaku get the table of Jw_cad's own files.
- A temporary point (仮点) is a point with the line type `AUXILIARY`, which is not printed either.
- Jw_cad 10 saves settings such as `Printer_PaperSize = 0` as texts 1 m below the middle of the sheet. They are not read: they would make the
  extents huge, and Jw_cad puts them in again.

- Dimensions are written as lines and texts. Their dots become real points, as in Jw_cad's own dimensions: as areas they would be piles of strips.
- Text is Shift_JIS in Ver. 6.00. If it has no code for a character, all strings are written in UTF-16 in Ver. 7.00, as Jw_cad 10 does, and `files::changes`
  says so. Older versions read Ver. 6.00, so it stays the normal case. DXF R12 writes such characters as `\U+XXXX` (in UTF-16 units).

### Layouts in files

- `.shaku` files with layouts are version 3, those with anything newer (rays, wipeouts, groups …) version 4. All others are still written as before,
  so older programs can read them.
- DXF 2007 has a block, a LAYOUT object and VIEWPORT entities for each layout. Reading drops layouts with nothing on them, as every DXF file has one.
  Viewports with a view from the side are left out, and frames of another shape become rectangles. Both are counted.
- DXF R12 and JWW get the model, from wherever one saves, and the message says how many layouts are missing.
- A PDF has a page for each layout with something on it, or else the model. SVG and PNG show the space one is in.

### Autosave and recovery (shaku-host `recovery`)

- The copies go to `recovery/`, next to the settings, and the original file is not touched. A copy is a `.shaku` file with one more entry, `recovery`.
- A running program locks the `lock` file in its own folder. A folder that can be locked belongs to a program that ended abnormally.
  When several run at once, the drawings of those still running are not offered for recovery.
- Recovery moves the copies, so even after a crash halfway each copy is in one place or the other. Copies that cannot be read are not deleted.
- A copy of a drawing shares its objects and is therefore cheap (a few ms for 100,000 objects). Writing is done on another thread.
- "Quit" in the macOS menu ends the program without asking, so copies are left in that case too.

### Earlier versions (shaku-host `versions`)

- `files::write` is the one way to a drawing file for the window, the CLI and MCP, so none of them can forget to keep what was there.
- A version is a copy of the file, not a `.shaku` made from it: what a reader of Shaku would lose is still in it, and nothing has to be understood to keep it.
- The number to keep lies with the versions and not with the settings of the window, which programs without a window do not read.
- They are found by the path of the drawing. One that was moved or renamed starts anew; its versions stay until their space is needed.
- Going down in number removes older ones only when the drawing is saved again, and 0 removes none, so that a slip in the settings costs nothing.
- If the copy fails, saving goes on and says so. Not saving would lose more.

### Printing (shaku-render `print`, shaku-host `printer`)

- The calculation that turns area, paper, orientation and scale into one `Page` is only in `Setup::layout`.
  The preview, the printer and the saved PDF all draw its result, so the print is what the preview shows.
- A PDF or SVG holds only what is on the sheet or in the chosen window (`scene::draw_page`), pictures included: who is given a part of a drawing must not find the rest behind it.
  Lines are cut a little outside and the file cuts off the rest, so the round ends do not show.
- Printers get a PDF through the standard input of `lp` from CUPS. It is not scaled (`print-scaling=none`), and landscape sheets are turned upright.
- Looking for printers, sending, and drawing the preview happen on other threads and never stop the window.
- On Windows, which has no CUPS, and where there is no printer, the PDF opens in the default viewer.
- The lineweight is decided in this order: object → layer → color (`settings.pens`) → 0.25 mm.
  The printing widths of JWW correspond to `pens`. In files that do not give them in 1/100 mm, they are taken as dots at 300 or 600 dpi.
- MCP cannot print. Putting something on paper is left to a person.

### What older formats have no place for

- JWW and DXF R12 get XLINE and RAY as lines a little longer than the drawing, and no wipeouts (`shaku_io::plainer`). The numbers are shown.
- A DXF without `EOF` at its end was probably cut off. Unlike the other formats it still reads as a smaller drawing, so this is told (`CUT_OFF`),
  and an attached drawing keeps its copy instead. It is no error, because some programs may leave `EOF` out.
- DXF names picture files instead of holding them. Reading takes them from the folder of the drawing; writing leaves the frames and says so,
  as saving one file should not scatter others.
- Everything in Shaku is in millimetres. A DXF or DWG in another unit is turned into them, and its unit stays in the settings (`unit`, INSUNITS), so that
  a DXF is written in it again. Otherwise a plan in metres would come back 1000 times as large to the one who sent it.
  Numbers are then written with 15 digits, which gives those of the file again. R12 has no place for a unit and gets millimetres, and the message says so.
- INSUNITS says what the numbers of a drawing mean, as in AutoCAD, and leaves them alone. As everything is in millimetres here, the objects change
  their size instead. Symbols of the library are the exception: their inserts change, since new ones would otherwise not fit the old (`Document::resize`).
- What a dimension says stays as it was in the file: only its factor changes.
- New dimensions and texts take the sizes of the file, with the factor: otherwise one in a detail at 2:1 says twice as much as its neighbour.
  The header goes before the current style, since AutoCAD writes there what was changed after the style was chosen.
- DXF does not allow every character in names, and case does not count there. Two names that would become one get a number (`dxf::Names`), since a
  second block of the same name is lost when the file is read. The message gives their number and one of them.
- Arc lengths are written to DXF as angular dimensions with their label as text, which every program shows, and are known again by that label.

### How DWG is read

- Written from scratch and without a library, because Shaku is to depend on as little as possible.
- `file.rs` undoes the container (2000 has plain parts, later versions packed pages), `bits.rs` reads the packed numbers, and
  `objects.rs` turns every object into the group codes of DXF. From there on it is the DXF reader (`dxf::build`), so layers, dimensions,
  layouts and the report of losses are the same for both and need to be mended only once.
- The format has no names or lengths of fields, so one bit too many spoils all that follows in an object. That is the check, too:
  an object that was understood ends exactly where its numbers end. If not, it is counted and reported.
- Anonymous blocks are stored as `*U` or `*D` without their number, so their object number is added.
- **What was checked with real files**: the formats of 2013 and 2018. For the first there is a DXF of the same drawing, and both give the same
  objects, layers, layouts and settings. Lines, circles, polylines, texts, attributes, inserts, linear dimensions, solids, points and viewports occur in them.
  2000, 2004 and 2010, and arcs, ellipses, splines, hatches, the other dimensions and pictures have not met a real file yet.
  `SHAKU_DWG_SAMPLES=<folder>` runs the comparison with files of your own; those used here may not be put into the repository.
- 2007 to 2009 packs its pages in another way of its own, and no file to test with was at hand. The message says what to do.
- Not written: nothing here could tell whether AutoCAD opens the result, and a damaged drawing is worse than a DXF.

### Formats that are not supported

- **JWC (JW_CAD for DOS)**: neither a published byte layout nor real files to test with could be found.
  Guessing would damage drawings, so it is left out. Files converted to JWW with Jw_cad itself can be read.

Objects that could not be understood when reading are never dropped in silence: the window and the CLI show their kinds and number.

## 5. The command engine (shaku-engine)

- A command is an ordinary function `fn(&mut Io) -> Result<…>` that asks for its input from top to bottom with `io.point(…)`, `io.select(…)` and so on.
- When input is missing, it stops there. When the next input comes, the drawing goes back to where the command began, and the command runs
  again from the start with all the input so far. No state machine has to be written by hand, and "one step back" only drops the last input.
  While objects are selected, which is no input until it is done, it drops the last step of that.
- Running it with the cursor position as provisional input gives the result before it is confirmed. That is the preview.

- Coordinates: `10,20` / `@10,20` / `@100<45` / a number alone (a distance towards the cursor). Full-width input is changed to half-width.
- At the end of a line, a script ends the command with Enter. Where Enter would do something instead, such as `MOVE` by the coordinates of the base point (`Ask::aloud`), the line has to say it with `_`:
  a target that was forgotten must not move anything.
- One command = one undo. Esc ends a command and keeps the parts already confirmed.
- `input::number` reads numbers as calculations: the four operations, powers, brackets, `sqrt`, `sin` and others, with angles in degrees.

### Adjusting the last command (`adjust`)

Commands can always run again from the start, so this needs no history. Only the input of the one last command is remembered.
When a value is replaced, the drawing goes back to where the command began and the command runs again. If that fails, the former result returns.
Once something else changes the drawing, it can no longer be adjusted. This covers drawing, modifying, annotation, circuits, inserting blocks and pasting.

### The last change again (`again`)

`.` is a command like any other, `AGAIN`. It runs the last one inside itself with other objects or points, so previews, undo and scripts needed nothing for it.
Afterwards the command inside is remembered as if it had been typed out, so it can be repeated or adjusted in turn.

- Only what has changed the drawing is remembered, not a zoom or a measurement. Defaults that were taken are kept as answers, as they may have changed by then.
- Of selected objects, the first set is replaced. Others, such as the object `MATCHPROP` takes from, stay the same, and it says so if they are gone.
- A base point on the objects belongs to them and goes to the same place of the new ones, by their boxes. One outside is a place in the drawing and stays.
  All other points move by the same amount as the first, so a distance never changes.
- Objects picked one by one cannot be guessed, so from there on the command asks as usual.
- What a command leaves selected is replaced by the next pick instead of added to. Otherwise `.` would change the first objects again.
- Only `.` takes what the last command has left selected, as it is about the same change. Any other command asks, as in AutoCAD, or `E` after `ROTATE` would erase
  objects nobody has chosen for that. `P` gives them back. What is lit is meant where one acts on it directly: its menu, Delete, copy and cut. `SELECT` and its like exist to choose, so theirs is taken.

### Finding a command by a few letters (`search`)

- What fits is put into ranks: the whole name, its beginning, a short form, the reading of the Japanese name, something in the middle, and last the letters of the name with others
  left out. Only within a rank do the commands used last come first. A full name or short form therefore always means the same, whatever somebody has used before.
- Only the window uses this. Scripts and AI have to give the name, as a guess there would draw something nobody has seen on a list.
- Readings are kept by word (`locales/ja-yomi.txt`), not by command, so most new names need nothing. A test names the words that are missing.
- Roman letters are not turned into kana. Each kana knows how it can be written, and all ways are tried from the start of the name. `si` and `shi` both work, and so does a word that stops
  in the middle of a kana.
- A test counts the keys to each command: 3.2 on average with Enter, and no more than five commands may need over six.

### Commands that need files

Commands do not touch files, as they run again with every input. WBLOCK, XATTACH and IMAGEATTACH leave a `Request`, and `files::fulfil` in `shaku-host`
does it for the window, the CLI and MCP alike. Paths of MCP go through the same check as those of `open` and `save`, and no file is written over unasked.
In a script this happens after the last line.

### Selecting and changing many objects

- `filter`: conditions such as kind and layer. Shared by `SELECTSIMILAR`, `QSELECT` and the panel of the window.
- `find`: finding and replacing text. Matches that cannot be changed (on locked or hidden layers, inside blocks) are returned as a count.
- `fields`: reading and writing properties across kinds of objects. A new property is just one more entry in `Field`.

### Object snap tracking (`Session::aim`)

The points where the cursor stopped are kept in `Session::guides`, and commands get only the final point. Running commands again is not affected.
Ordinary snaps come first, and ortho mode is combined by taking the intersection. The tracking lines disappear with every confirmed point.

A snap typed by name (`END`, `CEN`, …) holds for the next point, clicked or typed, and for nothing else (`Session::place`). If there is none near, the point
is refused instead of taken as it is, since a gap of half a millimetre looks right and breaks hatches and areas later. On an object it may lie far away, such as the centre of a circle
touched on its edge. The snaps that are always on do not change coordinates that are typed.

### Commands that draw several things at once

- `CIRCUIT` (shaku-symbols `circuit`): draws one rung of a sequence circuit from one line of text. Items in a row are in series, `( … | … )` is parallel, and the last one is the load.
- `DOOR` `WINDOW` (shaku-core `openings`): take the two parallel lines on either side of the given point as a wall, cut the opening and draw the door or window.
  Afterwards they are ordinary lines and arcs.

### A point asked for in two steps, and objects on one another

- `M2P` puts a question of its own in front of the one of the command (`Session::middle`). The command gets only the finished point, so it
  works everywhere a point is asked for, and running commands again is not affected.
- Where several objects lie, `Session::next_under` goes on to the next one. Highlighting and clicking ask the same function, so a click takes what is lit up.

### Going on from a dimension (`DIMCONTINUE`, `DIMBASELINE`)

- They start from the last dimension, whatever its kind. After a radius, or if the last one is gone or hidden, they ask: going on from an older one would draw in a place nobody looks at.
- An angle is kept counter-clockwise and does not know which line was given first. `Env::last_dim` remembers it, so that one drawn clockwise goes on clockwise.
- Enter at the first question chooses another dimension, as in AutoCAD. After that it ends the command, so that in scripts one `_` is enough.

### What the drawing scale does to sizes

- The height of texts, the scale of hatches and `LTSCALE` are shown and typed in drawing units, as in AutoCAD: 250 at 1:100 for 2.5 mm. The drawing and `Env` keep them as on paper, so
  `DWGSCALE` takes the next ones along and the defaults always fit. What is drawn already stays.
- Dimensions and the size of `BREAKLINE` are typed as on paper. In AutoCAD `DIMSCALE` multiplies them, and here the drawing scale does.

### Joining lines and arcs (`JOIN`)

- What touches is put together first, and a gap is bridged only between what is then a plain line or arc. So a piece with a corner never grows over a gap nobody meant.
- A gap between arcs is closed counter-clockwise from the first one, as in AutoCAD. Arcs that touch or lie over one another have no gap, so their order does not matter.
- Ends may be apart by a distance that grows with the view, but two lines count as one straight line only within 1e-6, or the two sides of a thin wall would become one.

### Joining walls (shaku-core `walls`)

The lines inside the area are taken as the outlines of walls. Where walls meet, lines that run inside them are removed and the rest is joined again.
If there is no clear way to join them, the drawing is left as it is and the reason is shown. The results have not been compared with those of Jw_cad yet.

## 6. Drawing on the screen (shaku-render / shaku)

One path, objects → `Sink` (polylines and fills), is shared by the screen, PDF, SVG and PNG, so all of them look the same.

- The drawing is turned into buffers of line segments and triangles on the GPU, and panning and zooming only change the transformation.
- **Only what has changed is made anew** (`shaku/src/scene.rs`): the buffers are cut into pieces of 1,024 places of the drawing order. An object that is
  still at the same address is still the same, so comparing addresses finds the pieces that an edit, undo or an AI has touched, whichever way it came.
- When the zoom crosses a factor of two, curves need more or fewer points. In a drawing of 10,000 objects or more a thread makes
  them, and the old ones stay on the screen until it is done.
- Coordinates stay `f64` until the difference to a base point is taken, and only then become `f32`. Lines do not shake even at large coordinates.
- The range of each object is known, so hiding objects while they are moved does not rebuild anything.
  Buffers of large drawings are built on several threads: about 10 ms for 100,000 objects.
- A viewport draws the model through a sink that scales, moves and cuts off at the frame (`scene::view`). The screen, SVG, PDF and PNG
  need not know about it. Lines are cut, not hidden behind something, so nothing beyond the frame gets into a file.
  Of a selected viewport only the frame lights up. While one is moved in a model of 5,000 objects or more, only the frame follows.
- Each layout keeps its own view, and the canvas notices a switch by itself, whether a tab, a command, undo or an AI made it.
- What is selected and what is under the cursor have buffers of their own, so moving the mouse never rebuilds a large selection.
  The values that selected objects share are likewise gathered only when the selection or the drawing changes.
- Pictures (`raster`) are decoded once and lie behind everything. Files keep each of them once, however often it is placed.
  They are made smaller by halves before they are scaled, as leaving out pixels gives noise.
- Text is made of triangles from the outlines of the Japanese font of the OS, so it stays clean at any zoom and angle.
- A PDF holds the outline of each letter once and refers to it, which makes drawings with much text smaller and quicker to write.

- What lies on top is decided by using the number in the drawing order as the depth. Lines and fills are drawn in separate batches, and later objects are still on top.

### Light and fast

Being light, fast and easy is what Shaku competes on. Where fast and light conflict, fast wins.

- A window nobody touches draws nothing. Files changed by others and drawings of an AI are looked for by threads, which wake the window only when there is
  something to show. For the same reason the text cursor does not blink.
- Of the fonts, those after the main ones are large (47 MB on macOS) and seldom needed, so each is read when a character is in none of those before it.
- What people get is built with the profile `dist`, which takes minutes. `--release` is for working.
- `crates/shaku/tests/budget.rs` limits the number of packages, those of packages included, to 445. A new one needs a reason, written down here.
- Packages carry the licences of all that is linked in. `scripts/licenses.py` writes them anew for each package, as a list kept by hand would soon be wrong.
  It stops at a licence that is not known to go with GPL-3.0, and CI runs it on each system. About Shaku opens the list; a program built without a package has none.

### Releases (`.github/workflows/release.yml`)

A pull request that raises the version starts a release: `version` in `Cargo.toml`, then `cargo check` for `Cargo.lock` and
`python3 scripts/icon.py banner > docs/banner.svg`. Once it is merged, GitHub makes the packages and puts them into a draft.

- So nothing gets out that was not reviewed and tested, and the tag, which is made on publishing, always agrees with the version.
- The tests run once for each commit, in CI. The draft does not wait for them, but says so to the person who publishes it.
- That person opens the packages first. No test sees whether the window opens on a computer of somebody else.
- Published files are never replaced, as Homebrew and others keep their checksums. A mistake gets a new version.
- The program for Windows contains the C library, so it is a single file that starts on a new Windows.
- Linux gets one kind of package, `.deb`, as each further kind has to be built and tried for each version. It is built on the oldest Ubuntu that GitHub
  has, because a program does not start with a C library older than the one it was built with. `scripts/bundle-ubuntu.sh` needs nothing but what Ubuntu
  has itself. The libraries for the window are opened while running, so no tool finds them: they are listed there by hand, and the release opens the window.

### New versions (shaku-host `updates`)

- The window asks GitHub once a day, when it opens, and shows a newer version in the status bar. It does not fetch or replace anything: that would need
  signed packages, or a false one could not be told from a real one.
- `curl` of the system asks, as Shaku has no code for HTTPS and the limit of packages leaves no room for one. Without it, or without a network, nothing is shown.
- GitHub learns the address of the computer and nothing else. The Options turn it off. The CLI and the MCP server never ask, nor do windows for pictures.
- Only the number is taken from the answer. The address that a click opens is put together in the program.

### The clean screen

People mostly use the window to look at what an AI has drawn, so the drawing gets 86% of a window of 1440x900, instead of 53% with all panels.

- It is AutoCAD's `CLEANSCREENON`, and the screen a new user starts with. Each of the two screens remembers its own panels (`Panels::clean`).
- Buttons and messages open over the drawing instead of beside it. The drawing would otherwise jump each time.
- Nothing is reachable on one screen only. What the panels show all the time is in the status bar: the current layer, the selected object with its length, the number of problems.
- Enter and space run the command that is marked in the list, unless what was typed is itself a name (`ui::meant`). `L` therefore stays the line.
- A frame takes one input of the command line, and what was typed after it waits for the next (`ui::one_input`). Keys can come faster than a slow computer draws,
  and whether a space ends an input or belongs to a text depends on the prompt that the word before it leads to.

The top row is the same on both kinds of screen, so that nothing has to be looked for again: headings, what is needed at any time, the drawings (with all panels they have a row of their own), and at the right end what is shown around the drawing.

- Headings are named after what they hold, never after a trade: an architect would not look for doors under "Electrical". A new field of symbols appears in Symbols by itself.
- The buttons open under their heading, only as wide as they have to be, and never move the drawing.
- Tabs that do not fit become one with a list. A row that scrolls hides how many drawings are open.

### The status bar (`status`)

- Icons instead of words: all drawing aids show even in the smallest window, where most of them used to hide in a menu. Names and keys are in the tooltips.
- What is on is bright and underlined, not filled. A row of filled squares would draw more attention than the drawing.
- Next to them it says what mouse and keys do now, as in Blender. It is worked out from the question of the running command (`status::hints`), so a new command needs nothing for it.
  The most needed come first, and what does not fit is left out.
- What is easily overlooked is at the right: hidden objects, problems, changes by an AI, the current layer, the scale.

### The menu of the selected objects (`menu`)

- A right click on an object selects it if nothing else is, and the menu begins with what is done most with that kind. Several of one kind have a list of their own, and different kinds share a short one.
- What suits all kinds is a row of icons at the top, always in the same place. The menu thereby fits into the smallest window.
- The object is known, so nothing asks for it again: `Session::start_on` gives it as the answer to the first question for objects, whenever that comes. `OFFSET` asks for the distance first.
- Typed commands do not work that way. What was selected before answers their very first question only, and scripts start with nothing selected.
- `TRIM`, `FILLET` and others for which the place matters still ask, as a right click is not meant to say which part goes away.
- `BLOCKREPLACE` changes all blocks of a name, as in AutoCAD. From the menu it takes `*`, which cannot be a name, and changes only what is selected.

### Comparing drawings (`shaku-core` and `shaku-host`, `compare`)

Files do not say which object of one is which of the other: JWW has no numbers, and DXF programs give new ones. So objects are told by what they look like. For two states of one drawing, `by_number` uses the numbers instead.

- Each step takes out the pairs it is sure of: the same in every way; the only one of its kind in the same place; moved like most others, where all copies of a shape moved by the same distance; most points in common, and with no other object.
  What is left is shown as removed and added, which is true in any case. A wrong guess would hide a change.
- Coordinates count up to 1/1000 mm, as files round. The direction of a line and the names of fonts do not count.
- Formats say the same thing in different ways: JWW has other text sizes, no attributes and its origin in the middle of the sheet. If only one of the two comes from a JWW or DXF file,
  both are first taken through that format in memory. A drawing and its own file are then the same, and only what somebody has changed remains.
- Changes within 5 mm on paper are one place, like those of an AI. Colors show only while the list is open, so there is no mode to forget and no command to end it.
- 100,000 lines take 0.03 s. The comparison follows the drawing while it is edited, unless that takes more than 0.1 s.

### Places to look at (`places`)

Problems, matches of `FIND`, changes by an AI and differences from another file are lists of the same kind: a text, a space, a box and some objects. One panel, one mark and
two keys, `]` and `[`, serve all of them. The idea is the quickfix list of Vim.

- A thread checks a copy of the drawing after each change, so the window never waits. If that takes more than a second, it happens only while the list is open.
- When a problem is mended, `]` goes on to the one that was behind it, not back to the start.
- Files of others have dozens or hundreds of problems, often on purpose, such as a room name across a floor pattern. What a file had when it was opened is therefore kept apart, and what is new comes first.
- AI is told once that 30 lines are drawn twice, which is short. A person has to see each of them, so the list has one place for each (`Problem::each`).
- Changes by an AI that lie within 5 mm on paper are one place. The latest 500 are kept. Each can be taken back and brought back, and while one is looked at, what was there before shows in the colors of COMPARE.
  Whether a change still stands is read from the drawing every time, so the list cannot disagree with it, whoever undid something.
- A check that breaks off shows `?`, not 0.

### The icon (`crates/shaku/icon`)

One solid that is a square from the front, a circle from above and a triangle from the side: the three views of a drawing. The icon is the view from the front.
All of it is computed by `scripts/icon.py`, with fewer and larger faces for 32 pixels and less, where fine lines run together. `scripts/icon-macos.sh` makes the files from it.
On Windows the colour of the title bar is set before the window shows (`App::new`). egui sets it just after, and then Windows often keeps the old one
under white letters (emilk/egui#9420). This needs `winit` by name, which eframe brings along anyway.

Windows takes the icon of a program from inside the `.exe`. `build.rs` writes `Shaku.ico` as a resource for the linker, which is 30 lines instead of a crate that needs the tools of the Windows SDK.
`docs/banner.svg` at the top of the README is an SVG that moves by itself: the solid turns from one view to the next, and the commands of `examples/motor-starter.txt` run by. A GIF was twenty times as large.

### When the window cannot open (`start`)

Without graphics there is no window to say so, and a release build on Windows has no console either. The reason then goes into a message of the system
and into `start-error.txt` next to the settings. wgpu already takes a device that draws with the processor if it finds no other. If a graphics card is there but
fails, the message offers that device (`--software`), which Windows always has and Ubuntu with Mesa; macOS has none.
OpenGL is tried only when Vulkan or DirectX fail, and its window has one sample: with several and the depth buffer it stays black (`start::split`).
The drawing then goes through a picture of its own with four samples (`gpu::Aside`), as thin parts of text would be missing.
`WGPU_BACKEND=none` makes the start fail on purpose, `WGPU_BACKEND=metal,gl` leaves OpenGL alone on Ubuntu and Windows. With `--shot` there is no message, as nobody is there to close it.

### Themes

A color scheme is a table of roles (30 of them, such as `window`, `accent`, `canvas` and `snap`). The drawing code refers only to roles.

- There are two, dark (the default) and light. There were seven and files for more, but every change of the window had to look right in all of them.
- The theme also decides the background of the drawing area. In the dark one it is black, in the light one white.
- Theme and language are changed in the options. The status bar has only what is used while drawing.
- A test checks the contrast between text and background in both themes.

### Profiler (shaku-core `prof`)

- To measure a place, write one line there: `let _p = prof::span("name");`. It records the time until the variable goes away, and nesting becomes indentation in the table.
- Names need no registration, and no outside library is used. The profiler is about 180 lines, its window about 60.
- The records are a ring of the latest 65,536, so memory does not keep growing. When old records are gone, the table says so.
- The cost per place is about 2 ns when stopped and about 85 ns when recording (measured on Apple silicon). Release builds include it.
- It writes the Chrome trace format. Time inside the GPU is not measured, only the time until the drawing commands are handed over.

### Looking at the window

`shaku --shot OUT.png [--size 1440x900] [--lang ja] [--do "LINE 0,0 100,0;THEME..."] [--keys "400,300 Shift+Space click"] [FILE]`
opens a window, saves a picture and quits. `--do` is separated by `;`, and a command that ends in `...` is left waiting for input.

## 7. Electricity, ladder diagrams, piping and other symbols (shaku-symbols)

A symbol is more than its looks. It is a block that also has two things:

- **Pins** (`Block::pins`): the points where wires connect. They are used for snaps, for cutting wires and for working out wire numbers.
- **Attributes** (`Block::attdefs` / `Insert::attrs`): the device tag `TAG`, and the value or model `VALUE`. They correspond to ATTDEF / ATTRIB in DXF.

The symbols are our own line drawings after the ideas of JIS C 0617 (IEC 60617), JIS C 0303, JIS Z 8204/8207, JIS B 0125 (ISO 1219), JIS B 0021/0031 and JIS Z 3021.
Sizes are mm on paper on a 2.5 mm grid, multiplied by the drawing scale when inserted. Only furniture and fixtures are drawn at 1 = 100 mm and placed in their real size at any scale (`Symbol::size`).

Each field has one table in `library/*.rs`, with one symbol per line. Shapes are written in short codes such as `L` line, `C` circle, `A` arc, `E` ellipse,
`S` rounded rectangle, `R` rectangle, `F` fill, `T` text and `P` pin (all of them are listed in `library.rs`). `N` and `V` give the place of the tag and the value when they belong at a fixed place, such as inside the symbol.
To add a field, add one entry each to `Category` and `TABLES`. A test checks that the start of the names (such as `PI_`) agrees with the field.

| Field | Main symbols | Commands |
|---|---|---|
| Sequence circuits | Normally open and closed contacts, timed contacts, push buttons, thermal relays, coils, lamps, main circuits | `COILREF` (cross references of coils and contacts) |
| Ladder diagrams | Normally open and closed contacts, rising and falling edges, OUT/SET/RST, timers, counters, instruction blocks | `LADDER` (makes the rails and rungs) |
| Electronic circuits | Resistors, capacitors, inductors, diodes, transistors, operational amplifiers, logic gates, power supplies | `WIRE` `WIRENUM` |
| Piping | Valves, pumps, instruments, fittings, heat exchangers, tanks | `PIPE` (single or double line, JIS nominal sizes) |
| Power distribution | Circuit breakers, switches, instrument transformers, transformers, protective relays, meters, generation and conversion | `SYMBOL` |
| Air conditioning, plumbing, fire protection | Dampers, air outlets, air conditioners, taps, drains, catch basins, sprinklers | `SYMBOL` |
| Building wiring and fluid power | Lights, outlets, switches, low-voltage systems, fire alarms / cylinders, directional valves, air preparation | `SYMBOL` |
| Architecture, furniture and fixtures | North arrows, grid bubbles, section, elevation, door and window marks / toilets, bathtubs, kitchens, beds, desks, stairs, cars | `SYMBOL` |
| Mechanical drawings and welding | Surface texture, geometrical tolerances, datums, welds, projection methods, item balloons | `SYMBOL` |

- `SYMBOL` on a wire turns to its direction and cuts the wire between the pins.
- `WIRE` puts a junction (a black dot) on T connections. Lines that only cross are not connected.
- `WIRENUM` works out what is connected (the nets) from common end points and junctions, and gives each net a number.
- `PARTS` counts the symbols and draws a parts list.
- A circuit goes on from sheet to sheet, so devices are looked for in the model and on all layouts (`schematic::symbols`) when parts are counted, free names
  given and coils and names checked. What is connected, and the positions that `COILREF` writes, are still those of one sheet.
- DXF cannot hold pins, so they are restored from the library when a symbol of the same name is read.

## 8. MCP (shaku-host)

`shaku mcp [--root FOLDER] [--show]` is a Model Context Protocol server (stdio, JSON-RPC 2.0 separated by line breaks).
It drives the same command engine as the GUI. The design centres on AI doing most of the drawing and people checking it.

What an AI pays for is the text it reads, the text it writes and the number of round trips. These rules keep them low:

- **Eight tools.** The common commands are in the description of `draw`, so an AI can draw without fetching a list first.
  Everybody pays for that text in every conversation, so what few drawings need, such as the cursor, is told by `help` instead.
- **Draw, check and look in one go.** One reply of `draw` has the objects added, changed and deleted, the problems that are new and, if asked for, a picture.
- **Go on from the line that failed.** Everything before that line stays, and the reply gives the reason, the right way to write it and similar names.
- **No coordinates to work out.** Points can be named (`MC1.2`, `#12.mid`, `room.tl@0,-500`). Circuits and doors are drawn as units of meaning.
- **Small pictures.** Pictures are more than half of the cost, so the instructions say to look at the whole at the standard 900 pixels and at details by giving an area.
- **Say only what is true, and briefly.** If nothing changed, the reply says so. Objects are written the way commands are.

| Tool | What it does |
|---|---|
| `draw` | Runs commands, one per line. With `look` it returns a picture too |
| `look` | A picture of everything, the sheet, the last change, a named object or an area, with object numbers on top if wanted |
| `list` | A summary and a list of objects, narrowed down by name, kind, layer or area |
| `check` | All problems |
| `help` | How commands are written, the symbols and the positions of their pins |
| `open` `save` `undo` | Files, and taking back. The extension decides the format |

- **Points by name (`refs`)**: they are replaced by numbers before the input is read, so the commands know nothing about them.
  `name:` at the start of a script line names the objects that the line draws. If several devices have the same tag, none is chosen and the candidates are returned.
- **Calculations and loops (`script`, `vars`)**: a small notation with only named values, `{…}` and `FOR … END`. There are no conditions and no functions to define.
  Values are put in as text just before a line runs, so the commands know nothing about them. Coordinates of objects drawn by the line before can be used in calculations.
  With ordinary lines, everything before a mistake stays. A loop is taken back as a whole, from the outermost one, because an AI could not tell where to go on in a half-drawn loop.
  One script may take up to 20,000 steps.
- **Checks (`check` in shaku-engine, also the command `CHECK`)**: loose ends of wires and pins, contacts without a coil, coils and tags of devices used twice, symbols on top of each other (except furniture and drawing marks), overlapping text, double lines,
  line ends that just miss each other, text that is too small, and anything outside the frame, the title block or the sheet. Each has its place, the object numbers and, where known, how to mend it.
  Gaps of less than a thousandth of a millimetre on paper are rounding and not told, and all lines through one text are one problem.
  Otherwise the real mistakes drown: this halved what is told about the drawings that come with Jw_cad.
  A dimension is compared by the number people read: a replaced text that is a plain number has to be the measured value, and a chain has to add up to the dimension over it.
  Less than one in the last place passes, because writing 333.34 once is how a chain of thirds is made to come out right. So does a factor of 1000, metres on a drawing in millimetres.
  Only the nearest chain is compared, and a part that is already told as wrong is left out, so that one mistake is told once.
  The scale in the title block (texts on the layer `FRAME`, as `FRAME` writes them, also after a JWW file) has to be that of the drawing, or on a layout that of a viewport.
  If it gives several scales, none is told: the others are for details or another size of paper. `1/50` counts only next to the word, because `1/3` may be the number of a sheet.
  Only objects near each other are compared (`near` in `shaku-core`), so about 75,000 objects take around 0.2 seconds.
- **Layouts**: replies cover the whole drawing and say when the space has changed. Problems on a layout begin with its name, and `look` and `list` take
  that name, so a sheet can be checked without going there. With layouts, the model is no longer compared with a sheet.
  Instead the check looks through the viewports: letters too small at the scale of one, two views drawn over each other, and objects that none of them
  shows whole. A detail cuts things off on purpose, so only what no other viewport has in full is told. The ranges of new objects are given for each space.
- **Connecting (`connect`, `splice`)**: writes one entry, how to start Shaku, into the settings of other apps. This happens only when the user chooses it, never by itself.
  `find` knows where the settings are on each OS. The OS is an argument, so the places of every OS can be tested on any OS.
  The file is not read and written anew. Only the part of the text concerned is replaced, so comments, order and line breaks stay as they are.
  Before writing, the result is read back to make sure that only the intended change was made, and files in an unknown notation are not touched. Permissions and links are kept.
- **When the window opens**: AI apps start their servers whether they are used or not, so `--show` opens the window once, when there is a first drawing.
- **Safety**: reading and writing are limited to `--root` (by default the folder it was started in). Symbolic links cannot lead outside.
  An existing file is overwritten only if this server wrote it last or if `overwrite: true` is given.

### The cursor of the AI (`cursor`)

- Apart from the mouse, there can be one cursor that has only a position and a heading. It uses no screen coordinates and no mouse actions, so it works without a window.
- `CURSOR point [H heading] [T angle to turn]` moves it. Drawing does not move it, and it stays from one `draw` to the next. `@` has another role: it counts from the last point.
- `^ahead,left`, `^100` and `^length<angle` are points seen from the cursor. `^F` `^L` `^B` `^R` are the points on the first object hit in that direction, and `^` as an angle is the heading.
- `CURSOR` returns the objects it touches and the distances to the objects ahead, behind and on both sides. The reply of `draw` has only the last position, after all lines have run:
  positions on the way arrive when the drawing is done, too late to be of use. `cursor` in `look` and `list` returns only what is around it.
- The position is in `Env`, so a loop that fails takes it back together with the objects. It is not saved in the drawing file.
- The window shows it as an arrow with the name of the AI (such as Claude). The name comes from the `clientInfo` that the app sends when it connects over MCP,
  and an app that gives no name is called "AI". The name of the model is not sent, so what appears is the name of the app. When `CURSOR` is not used, the arrow is at the last point used.
- New objects are all shown at once, and the parts that were added or changed light up for 0.8 seconds. The act of drawing is not played back:
  the window is there for checking, and a finished drawing should not have to wait.

### Passing drawings on to the window (`live`)

- The server has a locked folder `live/<number>/` next to the settings and writes the drawing there at every change.
  It writes nothing when no window is watching. The folder disappears when the server ends.
- When a window finds a locked folder (a thread of its own looks for them), it opens a tab with the name of the AI and shows each change as it arrives.
  If a person edits that tab, the drawing stays theirs and the AI goes on in another tab.
- In the other direction, the numbers of the objects selected in the window are passed on. The next reply to the AI says that the user selected #12, so a person can just say "this one".
- The window can also ask for a change to be taken back (`TAKEBACK`), by leaving a file in the folder. Only the server writes its drawing, so window and AI never have two versions of it.
  People go through the changes when the AI is done, so the server looks for such files while it waits for the next call.
  What has changed again since is left alone, as an object cannot be half taken back.
- The AI is told once, with its next reply, what was taken back. Its own `undo` does not undo what a person did, as it would put back just what somebody did not want.
- A person may save the drawing meanwhile, in the window or in Jw_cad. `save` then refuses once and says so, even with `overwrite`: AI programs pass that without having been asked to.
- What could not be read goes with the drawing (`files::Loss`), also into the copy for a restart and to windows that follow an AI, because the file loses it only
  when it is saved over, long after it was said. The window asks, `save` refuses once, and the command line, which cannot ask, says what is gone.
- Once the server has ended, taking back is an ordinary edit of the drawing that stays in the tab. The list keeps both states of each object for that.
- `shaku --film FOLDER` keeps pictures of the window, one every 0.2 seconds.
- The GUI also reads an open file again when something else has changed it. With unsaved changes it does not, and asks when saving.

## 9. Tests

- core: unit tests of the geometry and the editing operations.
- io: round trips (write → read), and no panic on broken input. Real JWW files are tested only when `SHAKU_JWW_SAMPLES` says where they are
  (the data that comes with Jw_cad is not redistributed).
- symbols / host: working out connections, the MCP exchange and the limits on folders.
- engine: runs commands from scripts and checks the resulting objects. Also checks for missing and duplicate translation keys.
- engine `large`: cursor movement and previews do not slow down with 100,000 objects.
- How long things take is measured, not tested, because it depends on the computer: `cargo run --release -p shaku-host --example speed`.
- GitHub Actions (`.github/workflows`) runs the tests on macOS, Windows and Linux, clippy, a build with the oldest Rust that `README.md` names, and compares the
  dependencies with the known vulnerabilities, each week too. Tests with real JWW and DWG files run only on the computer that has them.
