# What others made

Nightingale is © Avian Music Notation Foundation and under the Mozilla Public License 2.0
(`LICENSE`), as the [original](https://github.com/AMNS/Nightingale) is, whose code this is a
translation of. The menus, dialogs, palette, cursors, credits and logo in `assets/og-ui/` and
`nightingale/assets/` come from there too.

All that the app is made with may be used so, but for Briard: Fox Mahoney lets Nightingale and what
descends from it have that, and any other use needs his permission. Help > About Nightingale… > Licenses (on a Mac,
Nightingale > About Nightingale…) has the full texts.

| What | License | Where |
|------|---------|-------|
| Briard, © Francis X. (Fox) Mahoney, Jr., who made it with Don Byrd's guidance | By permission | `nightingale/assets/fonts/LICENSE-Briard.txt` |
| [Bravura](https://github.com/steinbergmedia/bravura), © Steinberg | SIL OFL 1.1 | `nightingale/assets/fonts/OFL.txt` |
| Names of music characters, from [SMuFL](https://github.com/w3c/smufl), © W3C Music Notation Community Group | [W3C Community Final Specification Agreement](https://w3c-cg.github.io/smufl/latest/preamble/license.html) | `src/smufl_names.txt` |
| [Liberation fonts](https://github.com/liberationfonts/liberation-fonts), © Google, Red Hat | SIL OFL 1.1 | `nightingale/assets/fonts/LICENSE-Liberation.txt` |
| FluidR3Mono GM sounds, © Frank Wen, Michael Cowgill and others | MIT | `nightingale/assets/sounds/LICENSE-FluidR3Mono.txt` |
| Rust libraries | MIT, Apache 2.0, BSD, ISC, Zlib, CC0, Unicode, MPL 2.0 | `nightingale/assets/licenses/rust.txt` |
| Flutter and its packages | mostly BSD | Flutter puts them in the app |
| [Cargokit](https://github.com/irondash/cargokit), for building only | MIT or Apache 2.0 | `nightingale/rust_builder/cargokit/LICENSE` |

After changing a Rust dependency, run `make licenses`. CI fails if that list is out of date or a
license isn't among those in `nightingale/rust/about.toml`.

The network that reads printed scores (`assets/omr/net.bin`) is our own. It learnt from pictures of random scores and of
those in [music21](https://github.com/cuthbertLab/music21)'s corpus, which [Verovio](https://github.com/rism-digital/verovio)
drew with Leipzig, Bravura, LilyPond's Emmentaler (all SIL OFL 1.1) and Briard. None of that is in the app.

## Samples of tablature

They are on the web site, from `tests/tab_samples/`. The music is in the public domain, and so are these
editions (CC0 1.0), whose notes they have:

- `carcassi_etude.ngl` and `milan_pavana.ngl`: Jeff Covey's, from the [Mutopia Project](https://www.mutopiaproject.org)
- `weiss_tombeau.ngl`: Oehaa's, from [IMSLP](https://imslp.org). The strings of bars 1 to 20 are those of the
  manuscript (British Library, Add. MS 30387), but for bar 9, which isn't there

Their other strings and frets are ours. `spandex_sunrise.ngl` was written for Nightingale, and is CC0 too.
So are `slambang_sundown` and `drum_kit` in `tests/drum_samples/`.

## Only for tests

These aren't in the app.

- `tests/schemas/musicxml-4.0/`: the [MusicXML](https://github.com/w3c/musicxml) DTD, © the
  Contributors to the MusicXML Group, W3C Community Contributor License Agreement
- `tests/musicxml_examples/`: MakeMusic's and Recordare's samples of MusicXML. Their own notices
  are in them (`<rights>`). `NothingBetterToDo.mxl` is by Geoff Chirgwin
- `tests/fixtures/byrd_*.ngl`: three duets for violins, © Donald Byrd
- The rest of `tests/fixtures/`, `tests/notelist_examples/`, `tests/og_reference/`: scores from the work on
  the original
