---
name: add-symbol
description: Use when adding, changing or correcting symbols of Shaku's library (circuits, power, ladder, logic, piping, HVAC, instruments, wiring, fluid power, architecture, furniture, mechanical, welding), or when adding a new field of symbols.
---

# Adding symbols

A symbol is one line in `crates/shaku-symbols/src/library/<field>.rs`:

```rust
s("PW_VCB", Power, "Vacuum circuit breaker", "真空遮断器 (VCB)", "VCB", Other, a_contact!("L -3.1 0.6 -1.9 -0.6;R -4 -3 4 1.5")),
```

In order: id, field, English name, Japanese name, letters for automatic tags (`""` = none), role, shape.
The codes for shapes are listed at the top of `library.rs`, together with macros for common bodies (`a_contact!`, `coil!`, `valve!`, `gate!` …).

## Rules

- Draw it yourself after the idea of the standard (JIS / IEC / ISO). Never trace or convert a symbol from another program or library.
- Look for it first: grep the English and Japanese names in `library/`. A clearer name may be all that is missing.
- The id starts with the letters of its field (`PW_`, `PI_` …) and is short: AI reads and types it. Ids are saved in drawings, so an existing one never changes.
- Units are mm on paper, the origin is the centre, and a symbol with two pins lies along the x axis. Put pins (`P`) on the 2.5 mm grid, where a line of the shape ends.
- **Furniture is different**: 1 = 100 mm in real size, the origin in the middle of its back, the front looking down (−y). Give the size in the name.
- Architecture, furniture and mechanical symbols have no pins and never cut wires.
- `Coil`, `ContactA` and `ContactB` take part in cross references: a contact without a coil of the same tag is reported as a mistake.
  Use `Other` for anything that has no coil in the circuit, such as switchgear in single line diagrams.
- Text inside a shape: `T x y height text`, 1.8 mm or more, not touching any line. `N` and `V` put the tag and the value at a fixed place.

A new field needs an entry in `Category` (`ALL`, `key`, `start`, `on_lines`), a table in `TABLES` in the same order, and its key in `locales/ja.txt`.

## Check

1. `cargo test -p shaku-symbols` checks the grid, floating pins, ids and numbers.
2. **Look at it.** Tests do not see ugly shapes or text on top of lines. Make a sheet and read the picture (ids beginning with `PW_`, without the first 32, at most 8):

   ```bash
   cargo run --release -p shaku-render --example export -- --symbols OUT.png PW_ 32 8
   ```

3. Place it on a wire (or in a room) with `shaku run` and see that the wire is cut and turned as expected.
4. `cargo test -p shaku-host --test mcp`: `help symbols` lists every id and has a size limit.
5. If the number of symbols is mentioned in `README.md`, correct it there.
