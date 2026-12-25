# Testing

## How much

| Command | Takes | What it runs |
|---|---|---|
| `make test-small` | 10 s | The Rust tests that need no sample scores |
| `make test` | 1 min | All Rust tests, the slowest with 14 scores that are unlike each other, and Flutter's widget tests |
| `make test-large` | 5 min | All Rust tests with every sample score, and more random editing |
| `make test-huge` | 15 min | 2,800 long sessions of random editing, for before a release |
| `make ui-test` | 5 min | The app itself, with mouse and keys, on a virtual screen (Linux) |
| `make coverage` | 10 min | How much of the code the tests run |

The times are on two cores, without building. Pull requests get `make test`, the lints and the app's
own tests. After a merge, `main` also gets every score, and the coverage for the badge in the
README. That is drawn by CI and kept in the branch `badges`.

Tests that go through the sample scores are in modules whose names end in `_tests`, which is how
`make test-small` leaves them out. `src/test_scores.rs` has the 14 scores.

## Kinds of tests

- **Editing** (`src/edit/*_tests.rs`): do something to real scores, and check that the music, the
  structure and the drawing are what they should be. `contradictions`, `faults` and `bad_structure`
  find what is wrong with a score.
- **Random editing** (`src/edit/monkey_tests.rs`): any tool, any command, any answers. It says what
  it did when something goes wrong, and `MONKEY=name:seed` does that again.
- **Parity** (`src/edit/parity_tests.rs`): every command in the original's menus can be given, but
  for those that it lists.
- **Drawing** (`tests/ngl_all.rs`, `tests/notelist_all.rs`): all that is drawn, as a list of
  commands, compared with `insta` snapshots.
- **The original's output** (`tests/og_postscript.rs`, `tests/og_ground_truth.rs`): where symbols are,
  compared with what Nightingale 5.6 printed.
- **Files** (`tests/rebuild_roundtrip.rs`, `src/musicxml/*_tests.rs`, `src/midi/*_tests.rs`): what is
  saved or exported comes back the same.
- **The app** (`nightingale/test/`, `nightingale/integration_test/`): dialogs by themselves, and the
  whole app. CI keeps pictures of the window ("app-pictures" among the artifacts of a run).

## After changing how things are drawn

```sh
INSTA_UPDATE=always cargo test     # accept the new snapshots, once they are looked at
./scripts/qa-compare-smart.sh      # pages before and after, in test-output/qa-compare/
```

Look at the scores in the app too (`make run`). What is right in engraving is for eyes to say.

## Adding a test

A bug gets a test that fails without the fix. If it takes a certain kind of score, add the smallest
one that has it to `tests/notelist_examples/`.
