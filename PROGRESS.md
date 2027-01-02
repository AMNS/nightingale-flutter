# Nightingale Modernization — Progress & Roadmap

**Last Updated**: December 25, 2026

---

## Current Focus

### Priority 1: Editing
**Status**: IN PROGRESS
**Goal**: Enter and edit notes as in OG Nightingale.

- [x] Note operations with OG's fixes afterwards (`src/edit/mod.rs`, `src/respace.rs`)
- [x] Clicks to notes, selection, undo (`src/edit/place.rs`, `src/edit/editor.rs`)
- [x] Tool palette and its keys (`src/ui/tools.rs`, `nightingale/lib/score_editor.dart`)
- [x] Edits inside beams, tuplets and octave signs (`src/edit/spans.rs`)
- [x] Beams across staves or systems: making, changing, dragging. Beams are drawn with OG's own
      rules, so broken and flipped secondary beams show
- [x] Deleting notes with ties, slurs or other symbols attached (`src/edit/attached.rs`)
- [x] Tie and slur tool; dragging a note up or down (`src/edit/slurs.rs`, `editor.rs`)
- [x] Grace notes; clefs, key and time signatures, barlines (`grace.rs`, `signs.rs`, `barlines.rs`)
- [x] Selecting and deleting clefs, signatures and barlines
- [x] Dynamics, hairpins, articulations, ornaments, fingerings, tremolo (`marks.rs`)
- [x] Quick redraws: optimized debug builds, fonts kept, unchanged pages skipped
- [x] Text, rehearsal marks, chord symbols, tempo marks, endings, lines, arpeggios (`texts.rs`)
- [x] Chord slash, pedal, MIDI patch change and threader tools
- [x] What 6.0 has in its menus and 5.6 doesn't: Add Cautionary Time Signatures, Set Play
      Duration, Graph Mode with notehead graphs; nudging with the arrow keys; Respace for the
      start of a system
- [x] Selecting many things at once; deleting them; beaming notes (`select.rs`)
- [x] Making and removing tuplets (`tuplets.rs`)
- [x] Insertion point; cut, copy and paste (`clipboard.rs`)
- [x] Symbol-by-symbol comparison with OG's PostScript (`tests/og_postscript.rs`)
- [x] Reformat, Justify and Respace (`reformat.rs`, `cross_system.rs`, `src/respace.rs`)
- [x] Move Measures and Move System Up/Down (`reformat.rs`); Beam by Beat, Break Beam Before, Flip Fractional Beam, Flip Direction (`beaming.rs`)
- [x] Transpose Chromatic and Diatonic, Enharmonic Respell, redundant accidentals, Check Range (`pitches.rs`)
- [x] Selecting, deleting and flipping slurs and ties; octave signs (`ottavas.rs`); Add and Remove Modifiers
- [x] Dragging any symbol with the Option key, shaping slurs, hairpins, lines and beams by their
      handles, and changing symbols by double-clicking (`drag.rs`, `editor/drag.rs`)
- [x] Set Duration; Remove Rhythmic Gaps (`durations.rs`)
- [x] Transpose Key (`transpose_key.rs`), Multivoice Notation and multibar rests (`multivoice.rs`),
      Clarify Rhythm (`clarify.rs`), Fancy Tuplet, Realign, Auto Respace
- [x] View menu: one voice, duration problems, sync lines, invisibles, system boxes, colors,
      pianoroll (`src/draw/view.rs`, `editor/view.rs`)
- [x] Settings of the whole score: left end of systems, text styles, measure and page numbers,
      headers and footers, instruments' MIDI settings; Score Info (`settings.rs`)
- [x] Paste Merge, Double Selection (`merge.rs`); Extend Selection; Fill Empty Measures (`fill.rs`)
- [x] Add, Clear, Copy and Paste System and Pages (`systems.rs`)
- [x] Dialogs as data (`form.rs`, `nightingale/lib/form_dialog.dart`): most new commands need no Dart
- [x] Menu bar from the original's menus (`src/ui/menu_bar.rs`, `nightingale/lib/menus.dart`)
- [x] Opening and saving any file, MIDI export, asking before quitting with changes
- [x] Sound: notes as they are entered and dragged; Play Entire, Continue Play and Play Selection
      (`src/midi/performance.rs`, `player.rs`, `synth.rs`, `nightingale/rust/src/audio.rs`)
- [x] Instruments from a SoundFont, FluidR3 Mono (`src/midi/synth.rs`): each part has its patch, or
      drums if it is on channel 10. OG has those of the system
- [x] Drums (`src/drums.rs`): with a percussion clef and on channel 10, a note is the drum that others at
      its place with its head are in that part, or else the one usually written there, also when it is
      entered, moved or gets another head. Transposing leaves them. In OG, notes there have the pitch
      of a treble clef, and on other channels they still do. MusicXML and Guitar Pro files say which drum
      each is, and MIDI files open with them written as drums
- [x] Mute Part, Relative Playback Speed, Transposed Score
- [x] Dynamics as they are meant (`midi/dynamics.rs`): all signs, hairpins, words such as `cresc.` and
      `morendo`, and marks that are texts, such as `sffz` or `sub. p`. In OG, only signs count, and what
      comes after `sf` is as loud. A staff without any goes with its part. Velocities set by hand stay
- [x] Changes of tempo and fermatas (`midi/tempi.rs`): after `rit.`, `rall.`, `accel.` and the like, the
      tempo changes little by little as far as the next tempo mark, `a tempo`, fermata or double bar. OG
      follows only metronome marks. Not yet: `più mosso` and other words for another tempo
- [x] Trills, mordents, turns, tremolos and arpeggios are played as notes (`midi/ornaments.rs`), and
      articulations are for all of a chord. An arpeggio can have an arrow up or down, as a strum has
      (double-click it), and is played that way. OG plays the notes that are written. Not yet: tremolos
      between two notes
- [x] Held notes swell under hairpins, and fade after `fp`, on instruments that can do that: strings,
      winds, voices and organs (`midi/swell.rs`). Each has a channel of its own for it
- [x] Grace notes are played just before the beat, or on it if nothing is before them
      (`midi/graces.rs`). OG leaves them out
- [x] MIDI files can have what is played, with repeats, ornaments, bends and changes of tempo, if MIDI
      Preferences say so. Otherwise they are as in OG: each note once
- [x] Repeats and endings are played, unless MIDI Preferences say not to (`midi/repeats.rs`). OG plays
      neither. So are D.C., D.S., segno, coda and Fine, which are texts, in words or as signs of the
      music font: once each, and without repeats of what was played already. MusicXML has them as
      `<sound>` (#189).
- [x] Repeats of more than twice (#213): a text over the repeat says so, such as `3x`, `play 4 times` or
      `4 x total`, at its start or end. OG opens that as the text it is. MusicXML and Guitar Pro have the
      number. Endings can have more labels, such as `1.3.`: codes from 18 on, which OG has no names for
- [ ] Playing along with a recording (#190): Play/Rec > Play with Recording…
   - [x] What is kept is an address and when each barline is, as text (`src/midi/recording.rs`). Between them it
         goes as in the score. Repeats that the players leave out are left out
   - [x] Barlines are found by comparing the sound with the score (`src/midi/align.rs`): pitch classes, dynamic
         time warping, then the beginnings of notes. For that the user chooses the sound file, which isn't kept
   - [x] The score's file has this text at its very end, after all that OG reads, so OG opens it as ever. What OG
         saves is without it. While editing, barlines stay with their measures (`src/midi/kept.rs`)
   - [x] Play Entire, From Selection and Selection play the recording or the instruments, whichever is chosen in
         its bar. That can be changed while it plays, and it goes on from there
   - [x] They can be tapped, moved and clicked at (`src/midi/live.rs`, `recording_bar.dart`)
   - [x] Players of SoundCloud, YouTube, Vimeo, and for sound files (`web/recording.js`)
   - [x] On the Mac, Windows and Linux the player is on a page in the user's browser, which the app gives it and
         talks to over a WebSocket (`player_page.dart`). Only this computer can reach it. A sound file to find
         barlines in is read by Symphonia (`src/midi/sound_file.rs`)
   - [x] They follow the playback speed, but for SoundCloud's, which can't, and can play a selection in a loop.
         Not the instruments at the same time: that would lead to mixing
   - [x] That page is a window of its own where there is Chrome, Edge or the like (`app_window.dart`), and else a
         page in the user's browser. A web view would be a large dependency for each system
- [x] Copy and paste between windows, also between browsers and the desktop app (`src/edit/clip_text.rs`): the
      system's clipboard gets the pages that the music is on, as a small score in text, and what of them was
      copied. OG had one clipboard for all its scores, and nothing for other programs
- [x] Storage in browsers (#141, `web/files.js`, `browser_dialogs.dart`): scores and recordings can be kept in any
      browser, changes that weren't saved are offered when the page comes back, and Chrome and Edge save to the
      file that was opened. The desktop app keeps unsaved changes too, in its own folder (`drafts.dart`), and
      offers them after a crash
- [x] Cloud storage of one's own in browsers (#141): Dropbox and Google Drive (`web/cloud.js`, `cloud_dialogs.dart`).
      The page talks to them itself, without a server of ours. If a file has changed since it was opened, ours is
      saved beside it. `web/cloud.js` has the app's public keys. On the desktop, their folders
      are like any other
- [x] Pedal lines (`draw_pedal.rs`): double-click the sign for down or up to have a line after `Ped.`, or a
      bracket, with a notch where the pedal changes. OG shows the signs. MusicXML has all three. They go on
      over as many systems as they have to
- [x] Signs beside a note count in its width (`respace.rs`, `beside`), and slurs and lines go to the next page
- [x] Each staff has its own dots at a repeat sign, also where the lines go through (`DrawRptBar`)
- [x] New; Notelists open as scores to edit (`src/notelist/editable.rs`)
- [x] MIDI keyboards: Step Record Insert and Merge, MIDI Thru (`src/edit/record.rs`,
      `src/edit/editor/step.rs`, `nightingale/rust/src/keyboard.rs`)
- [x] Record Insert, Record Merge, Transcribe Recording and the metronome (`src/edit/editor/take.rs`)
### What is left of Nightingale 6.0
The version to match is the last of `develop` (15 June 2024, "to be build 52" of 6.0), from
doc/DetailedVersionHistory_2012ToPresent.txt and a comparison of its resources with 5.6's.

- [x] Pedal and pan when playing and in MIDI files, patches in MIDI files; muted parts left out of
      them; the pedal's own symbols and the MIDI pan tool
- [x] About Nightingale, with the original's credits going by, and the licenses of all that is in
      the app (`make licenses`, `THIRD_PARTY.md`)
- [x] The Space tool
- [x] Chord frames (`src/chord_frame.rs`). OG's are characters of a font, Seville, that can't be
      included. Here a GRAPHIC of the same type has a text like `x32010`, drawn with SMuFL's
      fretboards, which have four frets. OG shows the text, and a character of OG's is a letter here
- [x] Slurs and ties to a neighbouring staff
- [x] Selecting and deleting tuplets, octave signs and beams; all of OG's Get Info; beams for
      grace notes
- [x] Beams across staves or systems: making, changing, dragging. Beams are drawn with OG's own
      rules, so broken and flipped secondary beams show
- [x] The Clipboard and Search Pattern, shown in place of the score (`editor/windows.rs`); all of
      OG's search options and Find All
- [x] Engraver settings: stem lengths, beam slope, spacing tables, slur widths
- [x] A blinking insertion point; texts with a font and size of their own (This Item Only) when
      double-clicked
- [x] N106, the file format of 6.0, which has room for the colours of notehead graphs
      (`src/ngl/n106.rs`). Worked out from OG's declarations: not yet tried with a file that
      6.0 made, nor with 6.0 opening one of ours
- [x] Several scores open at once, in tabs and in the View menu; Save, Discard or Cancel when one
      is closed; the message box; "Undo Insert" and so on; Go To a measure or rehearsal mark;
      scrolling along with a drag; a tool palette that can be resized and rearranged; a menu
      bar on Linux and Windows (`editor/status.rs`, `nightingale/lib/open_scores.dart`)
- [x] Importing MIDI files: clef changes, beams, and symbols for the pedal and pan
- [x] The keys of OG's dialogs
- [x] From a comparison of all of OG's dialogs, alerts and pop-up menus: moving notes to another
      staff with QuickChange (`staves.rs`), extracted parts left open, Choose Char, Command keys
      in dialogs
- [x] An edition for others, 0.0.1-alpha, that looks as much like OG as it can: no samples or
      buttons, a floating palette, OG's background, native file dialogs (`edition.dart`).
      `make run-release` shows it. A tag like v0.0.1-alpha drafts a release with builds for
      Windows and Linux (`.github/workflows/release.yml`); `make package` on a Mac makes the Mac's
- [x] Spacing as in 6.0: lyrics and arpeggio signs make room for themselves
      (`SyncGraphicWidthLR`), and ledger lines of notes in a row don't touch (`ConsiderLedgerLines`)
- [x] A question before a tie over a barline changes the pitch of what it goes to, and what is in a
      MIDI file ("Info…" when importing it)
- [x] Nightingale Help, from OG's own help file. Checked against what it says: dotted lines show what
      a symbol is or will be attached to, while the mouse button is down (`attachments.rs`), and the
      threader takes notes and rests, or texts with Caps Lock and Shift, and lets go of what it
      touches again
- [x] Flow In Text as in OG: a click on a note for each syllable, Tab, Backspace, the Option and
      Shift keys. Unisons in chords, which 6.0 lets in
- [x] A test that does random things to the sample scores (`monkey_tests.rs`), and what it found
- [x] What Clear System takes away can hold the clef, key or meter change that the next system
      starts with. OG loses it when that goes on in the same system as what is before; here
      Reformat and Move Measures put the change there. Notes that Remove Gaps moves past a clef
      keep their pitches
- [x] MIDI Map (`src/midi/map.rs`): a text file that says which notes to play for which in parts
      with one patch. OG keeps its place in the score's resource fork, we in the preferences
- [x] Combine Parts, the last that was missing of what is in OG's menus (`parity_tests.rs` checks
      that). OG only finished it for a combined part in the same score; here it can also go to a
      score of its own
- We go by the source of 6.0, but don't run it: the build in OG's repository doesn't open N105
  files, and lacks its palettes
- [x] The year in the copyright: 2027 now, and to change each January (`about.dart`, `Runner.rc`, `AppInfo.xcconfig`)
- [x] A window icon on Linux
- Left out: NoteScan and Finale ETF files, the Test menu; Paste as Cue and artificial harmonics,
  which OG never finished

### Engraving: as OG first, then better
What OG drew is known from its PostScript (`tests/og_postscript.rs`), and Sonata's measurements
from its resources (`src/sonata_boxes.txt`). Briard, which the samples were printed
in, has the same ones.
- [x] Every symbol that is in the 32 samples is where OG has it, and as big within 10%
      (`music_font::fit` corrects Bravura)
- [x] Nothing that OG drew is missing (`nothing_is_missing`), and what is further away is counted
      exactly. Slurs go by the system of their notes, also if they are before it in the list
- [x] The same for text: all 2,200 that OG printed with 31 of them have its size and place
- [x] Metronome marks as 5.3 prints them, not smaller as in the source of 6.0
- [x] Scores made for this, with every symbol, modifier, clef and kind of tuplet once, untouched
      by hand (`tests/engraving`, Notelists), which OG 5.3 opened, saved and printed with Briard
      (`tests/fixtures/og_*.ngl`): all is drawn where OG has it (`og_postscript.rs`)
- [x] Notelists become the same scores as in OG (`og_import.rs`): beams by the meter, heights of
      tuplets, spacing. 5.3 made staves of 20 points; we go by the 16 of the source of 6.0, and by
      it for the heights of modifiers, which 5.3 left on the top line
- [x] Music fonts of two kinds (`music_font.rs`): those like Sonata, of which Briard comes with the
      app and is the default, and SMuFL ones like Bravura, which also draws what the others don't
      have. More of either kind can be put in the folder `Fonts` beside the preferences
- [ ] Measurements of other SMuFL fonts: they are drawn with Bravura's corrections. OG has its own
      for some more fonts of the older kind (`MCMp`, `MCOf` and `MFEx`)
- [ ] The music font as OG has it: one for each score
- [x] Sizes of tuplet and octave numerals in Preferences. OG draws the octave ones at 120% (its
      `CNFG` resource), not the 110% that its code falls back on
- [ ] The rest of `CNFG`'s sizes in Preferences: hairpins, dashes, endings, courtesy accidentals,
      curvature of new slurs and ties
- [ ] Better defaults, and placing things out of each other's way; compare with other engravers'
      test collections

### What Don Byrd still wanted
From the 89 open issues of AMNS/Nightingale and `NgaleXUserProblems+Annoyances.txt`. What isn't
here is done, can't happen here (redrawing, Carbon, printing), or is about OG's code.

Wrong here too:
- [x] Redundant time signatures pile up when reformatting (#91); hidden staves are shaded for
      duration problems (#179)
- [x] Slurs and ties curve the wrong way in two-voice notation (#75), and turn over when a system
      break splits or joins them (#141). New ones are on the side of their voice, slurs from stem
      to stem and around the notes in between
- [x] Partial beams always point left where they can go both ways. New ones go as in section 4.4.2 of
      Byrd's dissertation, that OG's `FillSlantBeam` calls much better (`Meter::fraction_goes_left`),
      and away from rests
- [x] Slurs of a voice that is alone on its staff pay no attention to notes between their ends (#75).
      Those of OG's shape that would run into notes (204 of 1386 in the samples) go from stem to stem
      and around them now. They stay on OG's side: all rules we tried for turning them over agreed
      less with what people did in the sample scores
- [ ] A septuplet of 16ths takes 476 ticks, not 480 (#149). Files of OG's have such times

Tried here (`src/edit/issue_tests.rs`):
- [x] Wrong here too, and mended: a whole rest put in a second voice after the first note, which made the measure too
      long (#126); notes at the same height in a chord, which were on top of each other (#64); measures respaced
      together, which all got the first one's spacing (#164); where one is after the Master Page (#81)
- [x] Right here: Paste Merge into a new system (#178), the dots of repeat signs (#133), which aren't from the font,
      and, by reading the code only, a text pasted with its Space object (#147)
- [x] Can't happen here: selected notes on top of each other, which aren't inverted twice (#107), and notes that swap
      voices, which depended on the synthesizer (#159). Too much space where a system starts (#183) has OG's remedy:
      Respace with a clef or key signature selected

Engraving:
- [x] Tremolo slashes too near noteheads and flags (#56): new ones lengthen the stem and go below
      the flags. Beamed notes, and stems laid out again later (a pitch drag, a flip), are not covered
- [x] Octave signs' length (#88) and courtesy accidentals (#169) look right here, also above ledger lines
- [ ] Widths of multibar rests (#148): Don thought of 14 and 3 quarter-spaces instead of the 12 and 2 of OG, by eye.
      Ours are OG's. Space objects that add more than their width (#61)
- [ ] Two voices far apart on a staff don't need room for each other (#46)

Also asked for over the years:
- [x] Grace notes at the end of a tuplet are outside its bracket here
- [x] Stemlets on rests under beams: Stemlets on Rests in the Groups menu, for the beams of the selected notes. OG has a
      setting (`config.drawStemlets`), but only for its screen. MusicXML has nothing for them
- [x] *Subito* as part of a dynamic, before or after it (OG's unused `DYNMOD_SUBITO_PRE` and `POST`): in QuickChange
- [x] Tremolos between two notes (`src/tremolo_pairs.rs`): Tremolo Between Notes in the Groups menu, for two notes that
      are as long as each other. They look twice as long (`doubleDur`, which OG has and doesn't draw), play by turns,
      and are so in MusicXML. Not yet on linked tablature
- [ ] Triangles in chord symbols, which OG didn't always print
- [x] A cue command that makes heads, stems, beams and dynamics small at once: Cue Size in the Notes/Rests menu
      (`src/edit/cue.rs`)
- [x] The last system only as long as its music (OG's issue 127): End Staves with the Music in the Score menu. Such
      staves follow the music when it changes, and Justify Systems makes them fill the page again
- [ ] Spacing by dragging on a timeline over the music
- [ ] Fewer dialogs for changing things: Get Info, QuickChange, Change Note/Rest Appearance and the ones
      that double-clicking opens overlap. Consider one for all
- [ ] Notes that don't fill the measure stay as they are, on purpose: no rests put in unasked

New:
- [x] A staff size for extracted parts (#44), in the dialog of Extract Parts
- [x] Tempo marks and rehearsal marks in every part, also those on notes that the part doesn't have:
      they go to the nearest note or rest of the measure
- [x] Rests of several measures as a bar with a number (`DrawMBRest`), as wide as they are. We drew
      them like a rest of one measure
- [x] Fermatas over rests in extracted parts (#153): such a measure isn't in a multibar rest
- [x] Tempo equations, quarter = quarter (#47): "q", "q." and so on after the "=". They set no speed
      in playback, and OG shows only their words
- [x] Staves of two sizes (#52): Staff Size in the Master Page can be for the selected staves only. Signs are drawn in
      the size of their staff (`draw_tab::use_size_of`), spacing goes by the largest (`context::main_staff`), and
      MusicXML has it as `staff-size`. Tablature keeps its size
- [x] Hiding an accidental, for unisons of two voices (#45): QuickChange. It is hidden only as long as it is the same one
      (a modifier, `src/noteheads.rs`)
- [x] A line that goes on from a text, *rit. - - -* (#49): Line from Text to Note in the Notes/Rests menu, for a
      text and a note that are selected. It is one of OG's lines, dashed. A gradual change of tempo ends where it does,
      and MusicXML has it as `dashes`
- [x] Score Info: instruments that come in after a long rest without a dynamic (#60); how many
      rests Fill Empty Measures added
- [ ] Split Part when a staff's voice is on another one (#103)
- [ ] MIDI Modifier Effects that change the notes, not only how they are played (#106)

### Priority 2: MusicXML
**Status**: Done
- [x] Export MusicXML File (`src/musicxml/export.rs`): everything but changes of
      pan. All the test scores are valid by the DTD, sound the same, and open in a third program
- [x] Open MusicXML or Guitar Pro File (`src/musicxml/import.rs`), compressed or not: the music goes through a
      Notelist, as MIDI files do, and marks, texts, lyrics, chord symbols, brackets, and the look of
      the page are added to that. A message says what couldn't come along: slurs in slurs, slurs
      from grace notes, and scripts that OG's fonts don't have. All the samples and our own exports
      come back with the same notes, ties, and beams
- [x] Open Guitar Pro files, versions 3 to 8: `.gp3`, `.gp4`, `.gp5`, `.gpx` and `.gp` (`src/guitar_pro`). All
      become a `Song`, that MusicXML, and that a score, so what tablature can do in one it can in the other.
      A track with strings is notation with tablature that follows it. Read against alphaTab with the 419
      files of its tests: notes, rhythms and marks are the same but for a few that are odd in the files
   - [x] Slides over the end of a system
   - [x] Drums sound as the file says, and instruments change within a track where it does
   - [x] Fades, as hairpins; wah, golpes, and rasgueados as a text. Slashes become ordinary chords
   - [x] Export Guitar Pro File: version 7, by way of our MusicXML (`from_xml.rs`, `write.rs`). Linked
         tablature is one track with its notation, and notes without strings get those of a guitar.
         alphaTab reads in what we write what it reads in the originals. Guitar Pro 8 and Soundslice open it. Pedals
         and levers become the frets that sound the same without them
   - [x] Repeats that are played more than twice: a text says so, as below
- [x] Ties and slurs of Notelists are objects, as in OG (`CreateAllTies`, `IICreateAllSlurs`)
- [x] From an import of an old Finale file: tuplets go where the file has them, close to the beams;
      one distance for all staves; `relative-x`; no second page number
- [x] Files from Sibelius 24 and Dorico 6 (their own example scores, which can't be in here) open
      with all notes. Sibelius has titles above the first staff, and Dorico's are on another scale
- [x] Staves of one line, for percussion: the line is E4 in the file, but the middle one of five here
- [x] All our exports, and those of the two scores above, are valid by the schema of MusicXML 4.1.
      What the two lose through us: ties to nothing, wavy lines, and slurs from grace notes
- [x] Our files open in Sibelius and Dorico themselves, and look fine (Geoff tried)

### Later: other ways to enter music
A plan, with what trials outside of this repository showed (December 2026). All of them come in by doors
that are there already: Step Record (`Editor::step_midi`), Import MIDI, and Open MusicXML. The first two
steps are the cheapest, and the most use while composing.

1. **Singing or playing into Step Record**: pitch from the microphone, duration from the keyboard
   - [ ] A pitch tracker in Rust (McLeod's method, some 100 lines, no model). It got every note right for
         6 of 7 synthesized instruments, 76–126 ms after each began. A choir's "aah" had 8 of 39 wrong,
         mostly by an octave: prefer the octave nearest the last note, and let a key move it
   - [ ] The microphone: `cpal` has input too; browsers have `getUserMedia`; the Mac asks for permission
         (`NSMicrophoneUsageDescription`). A note counts once it is steady for about 60 ms
   - [ ] Try it with a voice. Everything so far was synthesized
2. **Handwriting, as it is written**: a pen or mouse on the staff, each symbol recognized when it is done
   - [ ] Compare strokes with examples, point by nearest point both ways, as Quil does. With the examples
         of the HOMUS collection: 83 % right for writers it hadn't seen when direction counts too, 97 % among
         the first three, and 90 % with some of the writer's own. So show the alternatives, and learn
   - [ ] What a shape means here: staff position, stem up or down, whether it is on a note that is there.
         That should help more than a better matcher
   - [ ] HOMUS says nothing about its license. Ask its authors, or collect our own, before any is shipped
3. **A recording to a score**
   - [ ] Basic Pitch (Apache 2.0; 230 KB as ONNX) gives MIDI. It found 91 % and 84 % of the notes in
         two duets, and 70 % and 47 % in fuller scores, all synthesized. Enough for a solo or duet to correct
   - [ ] Beats are the harder half: tap along, or say the tempo, then Transcribe as for a take
4. **Pictures and PDFs of scores** (OMR, #128): Scan PDF or Picture in the File menu (`src/omr`)
   - [x] Whole printed scores, page by page, with any number of staves. All our own, in Rust: pages (`page.rs`,
         with the `hayro` library for PDFs), staves and making them straight (`staves.rs`), a small network that
         says where symbols and lines are (`net.rs`, `assets/omr/net.bin`), systems and barlines (`layout.rs`),
         notes from heads, stems, beams, flags and dots (`notes.rs`), clefs, signatures, accidentals, slurs and so
         on (`signs.rs`), voices and when notes begin (`rhythm.rs`), and MusicXML, which is then opened as any (`score.rs`)
   - [x] The network learns from pages that Verovio engraves of random scores and of music21's corpus, in several
         fonts, made worse as a scanner would: `tools/omr/`. `compare.py` says how much of a score was read right
   - [ ] Words: titles, lyrics, tempos, names of parts. A PDF from a music program has them as text
   - [ ] Tuplets other than triplets; octave signs, endings, trill lines, pedals, cue notes, tremolos, arpeggios
   - [ ] Percussion staves with one line, and tablature
   - [ ] Photos of pages that aren't flat; old prints with worn or odd type

### Notation we don't do yet (roughly by priority; open meter is already the default)
- [ ] Tablature, which OG doesn't have (`src/tablature.rs`). Notes are as on other staves, with a string
      in bits that OG doesn't use, and the tuning is a text like a chord frame's, so OG can still open
      the files (from its source: not tried)
   - [x] Tunings of any number of strings, a capo, strings for chords, and drawing: clef, frets, room
         between the lines. `make_tab` (`src/edit/tab.rs`) turns a staff into one
   - [x] The Tab menu, after those of OG (`src/edit/editor/tab.rs`): make a staff tablature or
         notation, add tablature below a staff, which follows it, separate the two, fret, string and
         pedals. Note tools enter notes on the string clicked on, dragging moves them
         to another, and digits typed are the fret of what is selected
   - [x] Tablature that follows notation (`src/follow.rs`): its staff has no notes of its own. Those of
         the staff above are shown there to draw, click and export, so every change shows at once. A
         hidden text on that staff says `TABLATURE BELOW`, and the tuning says `follows`. The two
         have a square bracket and barlines through both (OG's Group Parts), unless they are in a
         group already. Unlink Tablature gives it notes of its own, which are silent, and takes the
         bracket away
   - [x] The same bracket where both staves are one part, as in files of other programs, and in scores that
         were saved with a brace there (`tab::bracket_tabs`). A piano keeps its brace
   - [x] MusicXML: the clef, tuning, capo, strings, frets and stems. MuseScore 3 shows the example
         `rhythm` as we do; not tried in others
   - [x] Pedals and levers held down (Pedals and Levers in the Tab menu): another tuning for a while,
         from a sync until each moves again. A hidden text says so there, `A down, E up`, and frets
         have the letters of those that alter their string. Notes keep their pitches. One note can
         also have pedals of its own
   - [ ] Pedals in MusicXML, which has nothing for them, so that frets of steel guitars come out
         wrong in other programs
   - [x] Rhythm, from the durations of the notes: stems, flags, beams, dots, rests, tuplets, and
         frets in parentheses for ties. The tuning says if it is below or above; if the staff has two
         voices, each has a side. `tests/tab_examples` has scores to open
   - [x] Pedals and levers of steel guitars (`A=5+2,10+2` in the tuning), and strings after the 15th,
         are in modifiers with new codes. OG says these are illegal when it draws them
   - [x] Slurs, over the frets, on linked tablature too
   - [x] Octave signs aren't drawn there on purpose: a fret is where it is, whatever the notation says.
         Notes in a beam that goes to another staff have flags instead
   - [x] The line tool draws slides to the next system too, from a note to one of its voice on the same
         staff. It says so where that isn't the case
   - [x] A slide to a note after a line break is drawn in two parts, and moving measures no longer cuts it
         short. OG has no such lines
   - [x] A hammer-on or pull-off between chords has one letter, and is about every string that both have
         and whose fret goes that way
   - [x] Hammer-ons and pull-offs: slurs with a letter, `H` or `P`, on notation and tablature. It is in
         `reserved` of OG's slurs (`src/edit/slurs.rs`), which is always 0 in OG. Their tools are its
         slur tool with a letter
   - [x] Harmonics (`<12>`) are OG's circle on notation, and muted notes have its x-shaped
         head on both, so that each staff shows what is usual there, and both come back from MusicXML
   - [x] A slide goes in a straight line and is at the other note just when that begins. It takes
         140 ms, and 40 more times the root of its semitones, a little more for notes over a second, and at most half
         of the note that it leaves. What it goes to isn't
         struck: the same sound goes on (#222)
   - [x] Slides: OG's line from note to note, which is attached to both. Linked tablature shows
         them from fret to fret, and so do those entered on tablature. Those into a note and out of
         one are scoops, plops, falls and doits
   - [x] Notes and rests entered on linked tablature go on the staff that it follows. The arrow keys
         with Option move notes to the next string, and in another tuning notes can keep their frets
   - [x] Bends, falls, doits, scoops, plops, wavy lines and slides are played, each note on a channel of
         its own (`midi/glide.rs`).
   - [x] Harmonics are heard at their own pitch, muted notes are short, and notes that hammer-ons and
         pull-offs lead to are softer (`midi/techniques.rs`)
   - [x] Where the page has no room for another staff, the dialog offers the staff size that has (#171)
   - [x] A note that two voices have is on one string, and both move together
   - [x] Systems go on to the next page if they don't fit once there is tablature
   - [x] Slides in MusicXML: OG's lines are `slide` if they go from note to note, and `bracket` if not
   - [x] OG's own marks, above staves that have rhythm of their own (below for a lower voice). They
         are always as far from the staff as there is room for: dragging moves them only sideways.
         The slashes of a tremolo are on the stem
   - [x] Lutes: letters for frets (`letters` in the tuning), the highest course on top as in French
         tablature: `a` is open, skipping j, v and w. Courses after the 6th have no lines: they are
         below the staff as `a`, `/a`, `//a`, `///a`, 4, 5… Renaissance lute, Baroque lute (13
         courses) and theorbo (14) are in the menu. MusicXML has `show-frets="letters"`, and there
         the staff has as many lines as courses, since each needs one for its tuning. Signs for
         rhythm are only where it changes and at the start of measures, as in a manuscript of Weiss
   - [x] The dialog for tunings: an instrument, its chart, letters or numbers, capo, rhythm, and whether
         notes keep pitches or frets. Double-clicking the clef opens it. The chart is a copedent
         (`src/copedent.rs`, `copedent_field.dart`): strings, pedals and levers can be changed, added and
         removed, with undo. What makes no sense is orange and says why at once. A lever that also stops halfway has
         a column for that
   - [x] Tunings that the user makes are kept by name in the preferences, from that dialog or the Copedent
         Editor in the Tab menu, and are among the instruments. The list is a combo box, where they get their name
   - [x] Harp pedals (`src/harp.rs`), by analogy: Harp Pedals in the Tab menu puts a diagram at a note, filled in
         from the notes of the part up to its next diagram, and says which pedals have to change before then
   - [x] Pedals and levers in MusicXML, which has nothing for them: an `other-direction` that isn't
         shown, with `TAB:` and the tuning's text. Other programs show the fret and pitch without them
- [ ] Ornaments that OG doesn't have, on notation and tablature (`src/ornaments.rs`): modifiers with
      new codes, which OG says are illegal when it draws them
   - [x] Falls and doits of three lengths, scoops, plops, bends, wavy lines, in MusicXML too
   - [x] Tools for them, and for muted notes, in the four cells of the
         palette that OG leaves empty and in a 13th row, which can be hidden like the others. A second click takes one off. Double-clicking
         one, or Modifier Info, asks for its length or how far a bend goes: up to 3 whole steps,
         or farther if it came so from MusicXML. They can be clicked on wherever they are
         drawn, also on linked tablature. Double-clicking a fret asks for its string and fret
   - [x] Signs above and below notes: breath, caesura, snap pizzicato and inverted turn, in the last four
         cells of the palette; the fingers of a right hand (p i m a), chosen by double-clicking any
         modifier; and an accidental for a trill's other note, asked for by double-clicking the trill
   - [ ] Room for those before notes and after them
   - [x] Mordents of any length: double-clicking one asks how many waves it has. That is in `data`, which
         OG doesn't use for them, so there they have the usual length. MusicXML has only `long`. Wavy
         lines from MusicXML are still drawn, and have no tool
   - [x] Bends that are let go, and that are there before the note: other kinds of a bend, chosen by
         double-clicking it
   - [x] Playing them (`midi/glide.rs`, `midi/ornaments.rs`)
  - [x] How a string is played (`src/draw/draw_technique.rs`): palm mute and let ring, each written once
        for all notes in a row that have it, a tie to nothing, tapping, slap and pop, ghost notes,
        artificial harmonics (stopped and touched fret, `2<14>`) and the vibrato bar, down or up. They are above the
        staff, on linked tablature and not on its notation. MusicXML has no names for slap, pop, let ring
        and the kind of harmonic: these are `other-technical` and `other-play`
- [x] Slides go up and down with their notes when those get other pitches (`tab::keep_slides`)
- [x] Seven more noteheads (`src/noteheads.rs`): circled x, plus, triangles, slashed both ways and circled,
      in Quick Change and Get Info and in MusicXML. OG draws them as ordinary heads. Its own hollow
      diamonds and squares had the wrong codes of SMuFL, which showed only without Briard
- [x] Signs of guitar music, chosen by double-clicking another modifier: wah open and
      closed, golpe. They come from Guitar Pro and MusicXML and go there. "rasg." for rasgueados is a text,
      and which fingers play it is lost. Fades and volume swells of Guitar Pro are hairpins.
      Its slashes for rhythm are ordinary chords here: OG's chord slash tool draws such slashes
- [x] Any character of SMuFL as a notehead, by name or number, in Quick Change. It is in a
      modifier that OG ignores (codes 102 to 126). It changes only the look: a muted note is still one with
      an x, and a harmonic one with its sign
- [x] Artificial harmonics for bowed strings (`src/edit/harmonics.rs`): the tool adds a diamond a fourth
      above, a note of the chord with its own accidental, and what sounds is the harmonic. Where the
      diamond is moved decides which, so an open string with a diamond is the same thing. What sounds can
      be written too, as a small ghost note with a velocity of 0. Where there is tablature they have letters instead
- [x] Lines from note to note can be dashed, dotted or wavy (`src/draw/line_look.rs`, Quick Change), and go to
      another voice or staff of the part. OG shows them solid
- [x] Feathered beams: Feather Beam in the Groups menu goes from accelerando to ritardando to none. It is in
      `feather` of OG's beams, which OG reads and doesn't draw. MusicXML has them as `fan`. Not in
      center beams. Notes get faster or slower as the beams show (`src/midi/feathers.rs`)
- [x] Nested tuplets, a tuplet inside another: Create Tuplet and Fancy Tuplet are offered for some of a tuplet's notes, and for notes
      with whole tuplets among them. Two deep. The one inside comes after the other in the score and is marked in bits
      that OG doesn't use (`Tuplet::NESTED`); OG has its notes, and those after it, at other times. MusicXML has both.
      Notelists and Guitar Pro files have no place for them
- [ ] Time signatures above the staff, once per bracket, and large time signatures, per layout
- [x] Unpitched percussion notation (`src/drums.rs`)
- [x] Additive meters, such as 3+2+2 (`src/meter.rs`): asked for by double-clicking a time signature, read
      from MusicXML and written there, and Beam by Beat follows them. The groups are in two fields of
      OG's time signatures that it doesn't use, so there it is 7/8. Up to 12 beats. Notelists have only
      the sum
- [x] New durations for notes in tuplets: a note keeps the tuplet's proportion, and the tuplet can be incomplete, as
      a measure can
- [x] Repeat-measure signs (`src/repeat_measures.rs`): Repeat-Measure Sign in the Notes/Rests menu, for whole-measure
      rests. They play the measure before again, unless playing starts at them, and are in MusicXML. OG shows the rest.
      Signs for two or four measures aren't there. For slashes, there is the chord slash tool
- [x] D.C., D.S. and segno: OG has types for them as objects, but doesn't draw them either (`DrawRptBar`). Here they
      are texts and signs, which are played and are in MusicXML. Segno, Coda, D.C., D.S… in the Notes/Rests menu puts
      them in place (`src/edit/jumps.rs`)
- [ ] The double heavy barline (`BAR_HEAVYDBL`)
- [x] Text in a circle, as well as a box (`ENCL_CIRCLE`, which OG has behind `NOTYET`): in the Text dialog, and for a
      style such as that of rehearsal marks in Define Text Styles
- [x] Dotted and dashed barlines, by QuickChange (`barlines.rs`, `kind_of`). OG shows them as single ones
- [x] Subito as a dynamic modifier (`DYNMOD_SUBITO_PRE` in `NObjTypes.h:498`, behind `NOTYET`)
- [ ] Grace notes: accidental position on a downstem chord, and a chord's room for grace notes
      to the right of its stem (`SpaceTime.cp:167`, `:341`, behind `NOTYET`)
- [ ] Spacing for spacer objects (`SpaceHighLevel.cp:718`, `:825`) and for voices a user wants
      left out of spacing (`:403`, `:450`), which goes with #46
- [ ] Combine Parts in the master page too (`Menu.cp:1278`, `:1335`, behind `NOTYET`)
- [ ] Asking whether to fill empty measures when a MIDI file is opened (`MIDIFOpen.cp:2313`, behind `NOTYET`)

Sources for these are OG's own unfinished code. Its history has the code removed behind `NOTYET`
in commit `efdada2` (2012-06-25), which includes the old slur code (`NewSlur.cp` and
`OhioSlurs.cp`), and 31 `NOTYET` blocks in 18 files are still in the tree. Read those before
designing a feature from scratch.

### Later: other languages
- [x] A build for browsers, to try out: `make web`. `.github/workflows/web.yml` puts it in the branch
      `web-preview`. Files are in memory (`src/files.rs`): opening asks for one, and saving downloads it.
      All calls are on one thread (`nightingale/rust/src/handler.rs`), and sound is Web Audio's.
- [x] In browsers: sound made in a worker (`web/sound_worker.js`), MIDI keyboards where there is Web
      MIDI, messages for what can't be done there, and the app's own test in Chrome (`scripts/test-web.sh`)
- [ ] In browsers: Search in Files, and a UI for touch
- [ ] PostScript and EPS files, as OG saves (`PS_Stdio.cp`), and SVG
- [ ] Translations of the app (internationalization). The words are in three places: OG's menus and
      dialogs (`assets/og-ui/og-ui.toml`), forms and alerts in Rust, and Dart. Rust would have to
      give keys instead of sentences; Flutter has `gen-l10n`

### Someday, very low priority: upgrading N101 and N102 files
- [ ] A way to bring them up to N105, perhaps as a tool of its own. They open here, though not in OG
      6.0, but settings in their headers are lost when they are saved, and those with dynamics
      can't be saved once edited

---

## What the tests run

About 97 % of the lines in Rust. CI says which are never run, at the end of the jobs "Rust coverage" and
"Flutter build (linux)". What is left is mostly there in case something is not as it must be, such as a link
to nothing, for which the compiler wants an answer; the Mac's own code, which Linux can't run; and what only a
browser has, which `scripts/test-web.sh` tries without counting.

- `tests/everything.rs`: all commands and tools, on all kinds of things. **A new symbol belongs in
  `tests/musicxml_examples/all_kinds.musicxml`**, and is then tried with all of them
- `tests/damaged_files.rs`: files with random damage; `DAMAGE=10000` tries that many
- `src/edit/monkey_tests.rs`: random clicks and commands, one after the other
- `nightingale/integration_test/`: the app itself, with sound that goes nowhere and a MIDI keyboard that
  isn't there

---

## Completed Phases

### Phase 1: Rust Data Model — COMPLETE
- Rust workspace with cargo, pre-commit hooks (fmt + clippy + tests)
- DDIST/STDIST/SHORTQD coordinate types, 25 object/subobject structs
- .ngl binary reader (N103 + N105 formats), heap interpreter, all 25 types
- Notelist (.nl) parser, V1/V2, 13 record types
- Musical context system, forward-traversal propagation
- Score accessors, document header parser, duration math

### Phase 2: Drawing / Rendering Layer — COMPLETE
- MusicRenderer trait: 32 methods mirroring PS_Stdio.cp primitives
- PdfRenderer (pdf-writer): PostScript operators → PDF content stream, embedded Bravura SMuFL font
- BitmapRenderer (tiny-skia + ab_glyph): pure-Rust bitmap rendering for visual regression
- CommandRenderer: records RenderCommand stream for structural testing + Flutter bridge
- render_score() main loop (DrawHighLevel.cp port) dispatching all 16 object types

#### Notation Rendering
- Staff lines, barlines (single/double/final/repeat/dotted), clefs (all 12 types + aliases)
- Key signatures (all 7 clef types, cancelling naturals), time signatures (numeric + common/cut)
- Noteheads (standard + custom: X, harmonic, square, diamond, slash), stems, flags, dots
- Accidentals (all 5 types + staggering), ledger lines, note collision avoidance
- Beams (slope computation, cross-staff, system-boundary break)
- Ties (cross-system partial ties), slurs (NGL tapered Bezier + Notelist, cross-system)
- Tuplet brackets/numbers, grace notes (70% size, stem slash, beamed)
- Dynamics (hairpin + text), tempo marks (verbal + metronome glyph), volta brackets
- Articulations/ornaments (all 22 MODNR types), arpeggio signs, GRDraw lines
- Part names, measure numbers, page numbers, header/footer text
- Rehearsal mark enclosures, chord symbol normalization
- Ottava (8va/8vb/15ma, dashed brackets)
- Sonata→SMuFL character mapping (90+ characters)
- Cross-staff notation, cross-system slurs, multi-page pagination

#### Layout & Spacing
- Multi-system layout (CreateSystem/NewSysNums port)
- OG Gourlay spacing pipeline (SymWidthRight/Left, FIdealSpace, Respace1Bar)
- Multiple voices per staff, preamble layout, continuation preamble
- Anacrusis measure width, OG line widths

### Phase 3: Engraving Engine — COMPLETE
- Beam.cp → beam.rs (GetBeamEndYStems, cross-staff beams)
- Objects.cp → objects.rs (NormalStemUpDown, ArrangeChordNotes, ArrangeNCAccs)
- SpaceTime.cp → space_time.rs (complete Gourlay pipeline)
- Slurs, tuplets, dynamics, all object types ported

### Phase 4: Flutter Shell — IN PROGRESS
- flutter_rust_bridge setup (v2.11.1, flat DTO bridge)
- FlutterRenderer backend (command-based → CustomPaint, 32 command types)
- Score view widget with multi-page rendering, zoom, file browser
- OG Comparison screen (modern vs OG reference PDFs)
- Main score view uses BitmapRenderer

### Phase 5: MusicXML — COMPLETE

See Priority 2 above.

### NGL Binary Writer — COMPLETE
- Full N105 format writer: `src/ngl/writer.rs` + `src/ngl/pack_*.rs`
- All 24 object types with LINK backpatching
- 26/26 fixtures pass round-trip validation (read → write → read)
- Pixel-perfect roundtrip rendering verified

---

## Key Documents

- **CLAUDE.md** — Project guide (architecture, conventions, porting patterns)
- **PROGRESS.md** — This file (progress tracker + roadmap)
- **TESTING.md** — Test infrastructure and strategy
- **README.md** — Project overview
