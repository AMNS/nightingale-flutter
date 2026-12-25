# Nightingale Flutter

**Nightingale reborn in the 21st century: a faithful cross-platform port of the classic Mac music notation app.**

Nightingale is a music notation editor for the Mac, developed from 1988 through
the mid-2020s, largely by Don Byrd from the software's inception until not long before his death.
This project attempts to port the full application — its engraving engine, data model, and
UI — from ~195K lines of C/QuickDraw/Carbon to a modern Rust core with a Flutter UI.

- Upstream (origin C source): https://github.com/AMNS/Nightingale
- License: MPL-2.0. `THIRD_PARTY.md` lists the fonts, sounds and libraries, and their licenses

---

## Architecture

```
nightingale-modernize/
├── src/                    # Rust core library (nightingale_core crate)
│   ├── ngl/                # .ngl binary file reader (N103/N105 formats)
│   ├── notelist/           # Notelist text format parser + score converter
│   ├── draw/               # Drawing modules (mirrors OG C source layout)
│   │   ├── draw_high_level.rs   # render_score() main loop  <- DrawHighLevel.cp
│   │   ├── draw_object.rs       # staff/clef/keysig/timesig <- DrawObject.cp
│   │   ├── draw_nrgr.rs         # notes/rests/beams         <- DrawNRGR.cp
│   │   ├── draw_beam.rs         # beam sets                 <- DrawBeam.cp
│   │   ├── draw_tuplet.rs       # tuplet brackets           <- Tuplet.cp
│   │   └── draw_utils.rs        # glyph mapping, KS offsets <- DrawUtils.cp
│   ├── render/             # Rendering backends
│   │   ├── pdf_renderer.rs      # PDF output via pdf-writer
│   │   ├── bitmap_renderer.rs   # PNG output via tiny-skia (for tests)
│   │   └── command_renderer.rs  # Command stream (for Flutter bridge)
│   ├── beam.rs             # Beam slope computation        <- Beam.cp
│   ├── objects.rs          # Stem direction, chord layout  <- Objects.cp
│   ├── space_time.rs       # Gourlay spacing engine        <- SpaceTime.cp
│   ├── pitch_utils.rs      # Pitch/staff position math     <- PitchUtils.cp
│   ├── utility.rs          # CalcYStem, head widths, etc.  <- Utility.cp
│   └── ...
├── tests/                  # Integration tests
│   ├── fixtures/           # Real .ngl score files (17 fixtures)
│   ├── notelist_examples/  # Notelist text scores (41 fixtures)
│   ├── golden_bitmaps/     # Pixel-exact reference renders (491 PNGs)
│   └── og-reference/       # OG Nightingale PDF renders for visual comparison
├── nightingale/            # Flutter app (file browser + score viewer)
│   └── rust/               # Rust FFI bridge (flutter_rust_bridge)
└── OGNGale_source/         # OG C source (clone with scripts/bootstrap-og-source.sh)
    └── src/CFilesBoth/     # Core engraving algorithms being ported
```

### Two rendering pipelines

The port intentionally supports two input formats in parallel:

| Format | Description | Entry point |
|--------|-------------|-------------|
| `.ngl` | Original Nightingale binary files (N103/N105) | `ngl::read_score()` |
| Notelist | Nightingale text export format | `notelist::parse()` + `to_score()` |

Both pipelines produce an `InterpretedScore` struct that feeds the same rendering engine.

### Three rendering backends

All implement the `MusicRenderer` trait:

| Backend | Usage |
|---------|-------|
| `PdfRenderer` | PDF output (document export, printing) |
| `BitmapRenderer` | PNG output (visual regression tests in `cargo test`) |
| `CommandRenderer` + Flutter canvas | Live rendering in the Flutter UI |

---

## Development Setup

### Prerequisites

- Rust stable (1.75+): https://rustup.rs
- Flutter 3.x: https://flutter.dev/docs/get-started/install (for the UI app only)

### Build & test

```sh
# Run all tests (fast — ~30s, skips slow bitmap regression)
cargo test

# Run with visual regression tests (slow — ~3min, generates/compares 491 PNGs)
cargo test --features visual-regression

# With every sample score. The slowest tests use only some otherwise (src/test_scores.rs)
ALL_SCORES=1 cargo test

# Run a specific test
cargo test test_ngl_capital_regiment_march

# Regenerate golden bitmaps after intentional rendering changes
REGENERATE_REFS=1 cargo test --features visual-regression test_all_ngl_bitmap_regression
REGENERATE_REFS=1 cargo test --features visual-regression test_all_notelists_bitmap_regression
```

### Running the Flutter app

```sh
make run
```

This installs `flutter_rust_bridge_codegen` if it is missing, gets the Dart packages,
generates the Dart side of the Rust API when it is out of date, and starts the app
(`nightingale/`). `make help` lists the other commands. On Linux, building needs
`libasound2-dev` for sound and MIDI keyboards, besides what Flutter needs.

What is in `nightingale/lib/src/rust/` is made from `nightingale/rust/src/api/` by
`make bindings`, and is not in git.

### OG comparison renders

The `tests/og_comparison.rs` suite renders our output alongside the original Nightingale
PDF output for side-by-side comparison. Images go to `test-output/og-comparison/`:

```sh
cargo test compare_og_references
# Then view PNG pairs in test-output/og-comparison/:
#   {fixture}_og_page1.png   — original Nightingale output
#   {fixture}_ours_page1.png — our render
```

The golden bitmap diff workflow produces visual diffs across all 491 golden bitmaps:

```sh
# Run visual regression and produce diff images for changed bitmaps
cargo test --features visual-regression

# Diff images go to test-output/golden-diff/:
#   {name}_old.png   — committed golden
#   {name}_new.png   — current render
#   {name}_diff.png  — pixel diff (matching=dimmed, changed=red)
```

### Pre-commit hooks

The repo has a pre-commit hook that runs `cargo fmt`, `cargo clippy`, `cargo test`,
and the golden bitmap diff check before each commit. Run manually:

```sh
.git/hooks/pre-commit
```

---

## Key Concepts

### Coordinate system

Distances in the engraving engine use `DDIST` (1/16 point resolution):

```
DDIST    = i16    (±2048 points @ 1/16pt resolution)
STDIST   = i16    (staff interline units @ 1/8 staffLine)
STD_LINEHT = 8   (STDIST units per staff interline space)
```

### Object model

Scores are a linked list of typed objects (`ObjData` enum), each with zero or more
subobjects. The main types mirror the OG `NObjTypes.h`:

- `SYNC` / note: notes and rests, grouped into chords by voice
- `MEASURE`: barline + measure metadata
- `STAFF` / `SYSTEM`: layout containers
- `CLEF`, `KEYSIG`, `TIMESIG`: preamble objects
- `SLUR`, `BEAM`, `TUPLET`, `DYNAMIC`, `TEMPO`, `GRAPHIC`: attached markings

### Porting convention

Every ported function includes a comment citing the OG source file and line number:

```rust
// OG: DrawObject.cp:1490 DrawEnclosure()
fn draw_enclosure(renderer: &mut dyn MusicRenderer, ...) { ... }
```

When in doubt about the intended behavior, read the OG C source
(clone with `scripts/bootstrap-og-source.sh`).

---

## Testing Strategy

| Test suite | File | What it covers |
|------------|------|----------------|
| Unit tests | `src/**/*.rs` | Individual functions (spacing math, glyph mapping, etc.) |
| NGL integration | `tests/ngl_all.rs` | Read + render all 17 .ngl fixtures |
| Notelist integration | `tests/notelist_all.rs` | Parse + render all 41 .nl fixtures |
| Visual regression | (both, `--features visual-regression`) | Pixel-diff against 491 golden PNGs |
| OG comparison | `tests/og_comparison.rs` | Side-by-side vs original Nightingale output |
| Cross-validation | `tests/cross_validate.rs` | Consistency checks across formats |

Golden bitmaps live in `tests/golden_bitmaps/`. Update them intentionally with
`REGENERATE_REFS=1`; the diff check in the pre-commit hook will catch accidental changes.

---

## Status

Nearly everything that Nightingale 6.0 could do works, from entering notes to playback, MIDI and
printing (as PDF), and it reads and writes MusicXML besides. `PROGRESS.md` has the details, and
what is left.

---

## Credits

**This version**: [Geoff Chirgwin](https://github.com/chirgwin), with
[Claude](https://claude.com/claude-code) by Anthropic.

**The original** ([AMNS/Nightingale](https://github.com/AMNS/Nightingale)): designed and mostly
written by Donald Byrd, with Charles Rose, Doug McKenna, John Gibson and Dave Winzler. Donald
Byrd and Geoff Chirgwin kept it going on GitHub from 2012 on. All of its own credits go by in
About Nightingale.
