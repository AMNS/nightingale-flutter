# Nightingale Flutter

[![Coverage](https://raw.githubusercontent.com/AMNS/nightingale-flutter/badges/coverage.svg)](TESTING.md)

**Nightingale reborn in the 21st century: a faithful cross-platform port of the classic Mac music notation app.**

> ### [Try Nightingale in your browser](https://ngale.app/)
>
> Nothing to install, and your scores stay on your device. Or start with a score:
> [Me and Lucy](https://ngale.app/?score=01_me_and_lucy.ngl) ·
> [Swiss Ann](https://ngale.app/?score=wedding_12_swiss_ann.ngl)
>
> With tablature: [an étude by Carcassi](https://ngale.app/?score=carcassi_etude.ngl) for guitar ·
> [Weiss's Tombeau](https://ngale.app/?score=weiss_tombeau.ngl) for Baroque lute ·
> [a pavan by Milán](https://ngale.app/?score=milan_pavana.ngl) for Renaissance lute ·
> [Spandex Sunrise](https://ngale.app/?score=spandex_sunrise.ngl) for big hair, and
> [Slambang Sundown](https://ngale.app/?score=slambang_sundown.ngl) for its drummer
> ([every drum of the kit](https://ngale.app/?score=drum_kit.ngl))
>
> The browser version is new and experimental. For everyday work,
> [download the application](https://github.com/AMNS/nightingale-flutter/releases) for macOS,
> Windows or Linux.
>
> Something wrong, or missing? [Tell us](https://github.com/AMNS/nightingale-flutter/issues/new/choose),
> or use the Help menu.

Nightingale is a music notation editor for the Mac, developed from 1988 through
the mid-2020s, largely by Don Byrd from the software's inception until not long before his death.
This project attempts to port the full application — its engraving engine, data model, and
UI — from ~195K lines of C/QuickDraw/Carbon to a modern Rust core with a Flutter UI.

- Upstream (origin C source): https://github.com/AMNS/Nightingale
- License: MPL-2.0. `THIRD_PARTY.md` lists the fonts, sounds and libraries, and their licenses

---

## Architecture

```
nightingale-flutter/
├── src/                    # Rust core library (nightingale_core crate)
│   ├── ngl/                # .ngl files, reading and writing
│   ├── notelist/           # Notelist text format parser + score converter
│   ├── guitar_pro/         # Guitar Pro import and export
│   ├── musicxml/           # MusicXML import and export
│   ├── omr/                # Scanning printed scores
│   ├── midi/               # Playback, MIDI files
│   ├── edit/               # Everything that changes a score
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
│   ├── fixtures/           # Real .ngl score files, and PostScript that OG saved of them
│   ├── notelist_examples/  # Notelist text scores
│   └── musicxml_examples/  # MusicXML of other programs
└── nightingale/            # Flutter app, for the desktop and for browsers
    └── rust/               # Rust FFI bridge (flutter_rust_bridge)
```

### Formats

`.ngl` files, Notelists, MusicXML, Guitar Pro and MIDI files all become an `InterpretedScore`, which is what
is edited and drawn.

### Three rendering backends

All implement the `MusicRenderer` trait:

| Backend | Usage |
|---------|-------|
| `PdfRenderer` | PDF output (document export, printing) |
| `BitmapRenderer` | The app's window, and pictures for tests |
| `CommandRenderer` | A list of what is drawn, for tests to compare |

---

## Development Setup

### Prerequisites

- Rust stable (1.75+): https://rustup.rs
- Flutter 3.x: https://flutter.dev/docs/get-started/install (for the UI app only)

### Build & test

```sh
make test-small   # 10 s: what needs no sample scores
make test         # 1 min: the usual
make test-large   # 5 min: with every sample score
make test-huge    # 15 min: thousands of random edits, for before a release

# Run a specific test
cargo test test_ngl_capital_regiment_march
```

### Running the Flutter app

```sh
make run          # the desktop application
make web          # in a browser, at http://localhost:8000
```

What is in `main` can be tried at https://ngale.app/next/ some 15 minutes after a merge. A branch can be
put there too, by running the Web workflow for it by hand. The site
itself, https://ngale.app, changes when a release is published.

This installs `flutter_rust_bridge_codegen` if it is missing, gets the Dart packages,
generates the Dart side of the Rust API when it is out of date, and starts the app
(`nightingale/`). `make help` lists the other commands. On Linux, building needs
`libasound2-dev` for sound and MIDI keyboards, besides what Flutter needs.

What is in `nightingale/lib/src/rust/` is made from `nightingale/rust/src/api/` by
`make bindings`, and is not in git.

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

## Testing

See `TESTING.md`.

---

## Status

Nearly everything that Nightingale 6.0 could do works, from entering notes to playback, MIDI and
printing (as PDF), and it reads and writes MusicXML, reads and writes Guitar Pro files, and has tablature besides. `PROGRESS.md` has the details, and
what is left.

---

## Credits

**This version**: [Geoff Chirgwin](https://github.com/chirgwin)

**The original** ([AMNS/Nightingale](https://github.com/AMNS/Nightingale)): designed and mostly
written by Donald Byrd, with Charles Rose, Doug McKenna, John Gibson and Dave Winzler. Donald
Byrd and Geoff Chirgwin kept it going on GitHub from 2012 on. All of its own credits go by in
About Nightingale.
