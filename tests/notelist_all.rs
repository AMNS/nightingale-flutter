//! Comprehensive integration tests for ALL Notelist (.nl) files.
//!
//! Every file in tests/notelist_examples/ gets the same treatment:
//! 1. Parse → Notelist
//! 2. Convert → InterpretedScore
//! 3. Render → CommandRenderer (structural validation)
//! 4. Geometry checks (positions on page, reasonable stems, etc.)
//! 5. Render → PdfRenderer (valid PDF output)
//! 6. Insta snapshot for regression detection

mod common;

use nightingale_core::draw::render_score;
use nightingale_core::notelist::{notelist_to_score, parse_notelist, NotelistLayoutConfig};
use nightingale_core::render::{CommandRenderer, PdfRenderer, RenderCommand};
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;

// ============================================================================
// Test infrastructure
// ============================================================================

/// All 41 notelist fixtures, in alphabetical order.
const ALL_NOTELISTS: &[&str] = &[
    "tests/notelist_examples/accidentals.nl",
    "tests/notelist_examples/BachEbSonata_20.2sizes.nl",
    "tests/notelist_examples/BachEbSonata_20.nl",
    "tests/notelist_examples/BachStAnne_63.nl",
    "tests/notelist_examples/barline_types.nl",
    "tests/notelist_examples/bass_clef_melody.nl",
    "tests/notelist_examples/beamed_eighths.nl",
    "tests/notelist_examples/BinchoisDePlus-17.nl",
    "tests/notelist_examples/chord_seconds.nl",
    "tests/notelist_examples/chromatic_scale.nl",
    "tests/notelist_examples/clef_change.nl",
    "tests/notelist_examples/compound_meter.nl",
    "tests/notelist_examples/Debussy.Images_9.nl",
    "tests/notelist_examples/dotted_notes.nl",
    "tests/notelist_examples/GoodbyePorkPieHat.nl",
    "tests/notelist_examples/grace_notes_test.nl",
    "tests/notelist_examples/HBD_33.nl",
    "tests/notelist_examples/keysig_d_major.nl",
    "tests/notelist_examples/keysig_eb_major.nl",
    "tests/notelist_examples/keysig_flats_all.nl",
    "tests/notelist_examples/keysig_sharps_all.nl",
    "tests/notelist_examples/KillingMe_36.nl",
    "tests/notelist_examples/ledger_lines.nl",
    "tests/notelist_examples/MahlerLiedVonDE_25.nl",
    "tests/notelist_examples/MendelssohnOp7N1_2.nl",
    "tests/notelist_examples/mixed_durations.nl",
    "tests/notelist_examples/RavelScarbo_15.nl",
    "tests/notelist_examples/rests_all_durations.nl",
    "tests/notelist_examples/SchenkerDiagram_Chopin_6.nl",
    "tests/notelist_examples/SchoenbergOp19N1-21.nl",
    "tests/notelist_examples/sixteenths_32nds.nl",
    "tests/notelist_examples/TestMIDIChannels_3.nl",
    "tests/notelist_examples/text_annotations.nl",
    "tests/notelist_examples/tied_notes.nl",
    "tests/notelist_examples/time_sig_changes.nl",
    "tests/notelist_examples/tuplet_quintuplet.nl",
    "tests/notelist_examples/tuplet_triplet.nl",
    "tests/notelist_examples/two_voices.nl",
    "tests/notelist_examples/Webern.Op5N3_22.nl",
    "tests/notelist_examples/whole_notes.nl",
    "tests/notelist_examples/wide_intervals.nl",
];

/// Derive a short test-friendly name from a notelist path.
fn short_name(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .replace(['.', '-'], "_")
}

/// Count render commands by name.
fn count_by_name(commands: &[RenderCommand], name: &str) -> usize {
    commands.iter().filter(|c| c.name() == name).count()
}

/// Compute a deterministic hash of the full render command stream.
fn command_stream_hash(commands: &[RenderCommand]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for cmd in commands {
        format!("{:?}", cmd).hash(&mut hasher);
    }
    hasher.finish()
}

/// Build a compact summary of render commands for snapshot regression.
fn render_summary(commands: &[RenderCommand]) -> String {
    let mut lines = Vec::new();

    // Command counts
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for cmd in commands {
        *counts.entry(cmd.name()).or_insert(0) += 1;
    }
    lines.push("=== COMMAND COUNTS ===".to_string());
    for (name, count) in &counts {
        lines.push(format!("{}: {}", name, count));
    }
    lines.push(format!("TOTAL: {}", commands.len()));

    // Staff positions
    lines.push("\n=== STAVES ===".to_string());
    for cmd in commands {
        if let RenderCommand::Staff {
            y,
            x0,
            x1,
            n_lines,
            line_spacing,
        } = cmd
        {
            lines.push(format!(
                "y={:.1} x=[{:.1}..{:.1}] lines={} spacing={:.2}",
                y, x0, x1, n_lines, line_spacing
            ));
        }
    }

    // Barlines
    lines.push("\n=== BARLINES ===".to_string());
    for cmd in commands {
        if let RenderCommand::BarLine { top, bottom, x, .. } = cmd {
            lines.push(format!("x={:.1} top={:.1} bottom={:.1}", x, top, bottom));
        }
    }

    // Beams (slope info)
    lines.push("\n=== BEAMS ===".to_string());
    for cmd in commands {
        if let RenderCommand::Beam {
            x0,
            y0,
            x1,
            y1,
            thickness,
            ..
        } = cmd
        {
            let slope = if (x1 - x0).abs() > 0.1 {
                (y1 - y0) / (x1 - x0)
            } else {
                0.0
            };
            lines.push(format!(
                "x=[{:.1}..{:.1}] y=[{:.1}..{:.1}] slope={:.3} thick={:.2}",
                x0, x1, y0, y1, slope, thickness
            ));
        }
    }

    // Stem count
    let stem_count = commands.iter().filter(|c| c.name() == "NoteStem").count();
    lines.push(format!("\n=== STEMS: {} total ===", stem_count));

    // MusicChar glyph distribution
    lines.push("\n=== GLYPHS ===".to_string());
    let mut glyph_counts: BTreeMap<String, usize> = BTreeMap::new();
    for cmd in commands {
        if let RenderCommand::MusicChar { glyph, .. } = cmd {
            *glyph_counts.entry(format!("{:?}", glyph)).or_insert(0) += 1;
        }
    }
    for (glyph, count) in &glyph_counts {
        lines.push(format!("{}: {}", glyph, count));
    }

    lines.join("\n")
}

// ============================================================================
// Parse + Convert: every file should produce a valid InterpretedScore
// ============================================================================

#[test]
fn test_all_notelists_parse_and_convert() {
    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file =
            fs::File::open(path).unwrap_or_else(|e| panic!("[{}] Failed to open: {}", name, e));
        let notelist =
            parse_notelist(file).unwrap_or_else(|e| panic!("[{}] Failed to parse: {:?}", name, e));

        assert!(
            !notelist.records.is_empty(),
            "[{}] Notelist should have records",
            name
        );

        let score = notelist_to_score(&notelist);

        assert!(
            !score.objects.is_empty(),
            "[{}] Score should have objects",
            name
        );

        // Every score needs at least one SYNC (note/rest container)
        let sync_count = score
            .objects
            .iter()
            .filter(|o| o.header.obj_type as u8 == nightingale_core::defs::SYNC_TYPE)
            .count();
        assert!(
            sync_count > 0,
            "[{}] Score should have SYNC objects, got 0",
            name
        );

        println!(
            "[{}] OK: {} records → {} objects ({} syncs)",
            name,
            notelist.records.len(),
            score.objects.len(),
            sync_count
        );
    }
}

// ============================================================================
// Render + Geometry: every file should produce renderable, sane output
// ============================================================================

#[test]
fn test_all_notelists_render_and_geometry() {
    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();
        let score = notelist_to_score(&notelist);

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let staff_count = count_by_name(&commands, "Staff");
        let barline_count = count_by_name(&commands, "BarLine");
        let music_char_count = count_by_name(&commands, "MusicChar");
        let stem_count = count_by_name(&commands, "NoteStem");

        // Basic content assertions
        assert!(staff_count > 0, "[{}] Should render at least 1 staff", name);
        assert!(barline_count > 0, "[{}] Should render barlines", name);
        assert!(
            music_char_count > 0,
            "[{}] Should render noteheads/rests",
            name
        );

        // Geometry validation on every command
        for cmd in &commands {
            match cmd {
                RenderCommand::Staff {
                    y,
                    x0,
                    x1,
                    n_lines,
                    line_spacing,
                } => {
                    assert!(*y > 0.0, "[{}] Staff y should be positive: {}", name, y);
                    assert!(x0 < x1, "[{}] Staff x0 ({}) < x1 ({})", name, x0, x1);
                    assert_eq!(*n_lines, 5, "[{}] Staff should have 5 lines", name);
                    assert!(
                        *line_spacing > 3.0 && *line_spacing < 15.0,
                        "[{}] Line spacing {} should be reasonable",
                        name,
                        line_spacing
                    );
                }
                RenderCommand::BarLine { top, bottom, x, .. } => {
                    assert!(
                        top < bottom,
                        "[{}] Barline top ({}) < bottom ({})",
                        name,
                        top,
                        bottom
                    );
                    assert!(*x > 0.0, "[{}] Barline x should be positive: {}", name, x);
                }
                RenderCommand::MusicChar { x, y, .. } => {
                    // X should be within page width (612pt) with margin.
                    // Y can extend far beyond the page for scores with many
                    // systems — multi-page layout is future work.
                    assert!(
                        *x > -10.0 && *x < 700.0,
                        "[{}] Note x ({}) should be within page width",
                        name,
                        x
                    );
                    assert!(
                        *y > -10.0,
                        "[{}] Note y ({}) should be non-negative",
                        name,
                        y
                    );
                }
                RenderCommand::NoteStem {
                    x,
                    y_top,
                    y_bottom,
                    width,
                } => {
                    assert!(
                        y_top <= y_bottom,
                        "[{}] Stem y_top ({}) <= y_bottom ({})",
                        name,
                        y_top,
                        y_bottom
                    );
                    assert!(*x > 0.0, "[{}] Stem x should be positive: {}", name, x);
                    let length = y_bottom - y_top;
                    assert!(
                        length < 120.0,
                        "[{}] Stem length {} should be reasonable",
                        name,
                        length
                    );
                    assert!(
                        *width > 0.0 && *width < 5.0,
                        "[{}] Stem width {} should be thin",
                        name,
                        width
                    );
                }
                _ => {}
            }
        }

        println!(
            "[{}] OK: {} staves, {} barlines, {} noteheads, {} stems, {} total commands",
            name,
            staff_count,
            barline_count,
            music_char_count,
            stem_count,
            commands.len()
        );
    }
}

// ============================================================================
// PDF output: every file should produce a valid PDF
// ============================================================================

#[test]
fn test_all_notelists_produce_valid_pdf() {
    let output_dir = Path::new("test-output/notelists");
    fs::create_dir_all(output_dir).expect("Failed to create output directory");

    let config = NotelistLayoutConfig::default();
    let font_path = Path::new("assets/fonts/Bravura.otf");

    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();
        let score = notelist_to_score(&notelist);

        let mut pdf_renderer = PdfRenderer::new(
            config.layout.page_width as f32,
            config.layout.page_height as f32,
        );

        if font_path.exists() {
            pdf_renderer.load_music_font_file(font_path);
        }

        render_score(&score, &mut pdf_renderer);
        let pdf_bytes = pdf_renderer.finish();

        assert!(
            pdf_bytes.starts_with(b"%PDF-"),
            "[{}] Output should be valid PDF",
            name
        );
        assert!(
            pdf_bytes.len() > 500,
            "[{}] PDF should be substantial ({} bytes)",
            name,
            pdf_bytes.len()
        );

        let output_path = output_dir.join(format!("{}.pdf", name));
        fs::write(&output_path, &pdf_bytes).unwrap();

        println!(
            "[{}] PDF: {} bytes → {}",
            name,
            pdf_bytes.len(),
            output_path.display()
        );
    }
}

// ============================================================================
// Insta snapshots: regression detection for every file's render output
// ============================================================================

#[test]
fn test_all_notelists_regression_snapshots() {
    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();
        let score = notelist_to_score(&notelist);

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let summary = render_summary(&commands);
        insta::assert_snapshot!(format!("notelist_{}", name), summary);
    }
}

// ============================================================================
// Score content validation: check each file has expected musical content
// ============================================================================

#[test]
fn test_all_notelists_score_content() {
    use nightingale_core::notelist::parser::NotelistRecord;

    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();

        let note_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::Note { .. }))
            .count();
        let rest_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::Rest { .. }))
            .count();
        let barline_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::Barline { .. }))
            .count();
        let clef_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::Clef { .. }))
            .count();
        let keysig_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::KeySig { .. }))
            .count();
        let timesig_count = notelist
            .records
            .iter()
            .filter(|r| matches!(r, NotelistRecord::TimeSig { .. }))
            .count();

        // Every piece should have notes or rests
        assert!(
            note_count > 0 || rest_count > 0,
            "[{}] Should have notes or rests (notes={}, rests={})",
            name,
            note_count,
            rest_count
        );

        // Every piece should have at least one barline
        assert!(barline_count > 0, "[{}] Should have barlines", name);

        // Every piece should declare clefs
        assert!(clef_count > 0, "[{}] Should have clef declarations", name);

        // Staves should be declared in part_staves
        let total_staves: u8 = notelist.part_staves.iter().sum();
        assert!(
            total_staves > 0,
            "[{}] Should declare at least 1 staff in part_staves",
            name
        );

        println!(
            "[{}] Content: {} notes, {} rests, {} barlines, {} clefs, {} keysigs, {} timesigs, {} staves",
            name, note_count, rest_count, barline_count, clef_count, keysig_count, timesig_count, total_staves
        );
    }
}

// ============================================================================
// Beam rendering: every file with eighth notes or shorter should have beams
// ============================================================================

#[test]
fn test_all_notelists_beam_presence() {
    use nightingale_core::notelist::parser::NotelistRecord;

    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();

        // Check if the file has eighth notes or shorter (dur >= 5 in l_dur encoding)
        let has_beamable_notes = notelist.records.iter().any(|r| match r {
            NotelistRecord::Note { dur, .. } | NotelistRecord::Rest { dur, .. } => *dur >= 5,
            _ => false,
        });

        if !has_beamable_notes {
            println!("[{}] SKIP: no beamable durations", name);
            continue;
        }

        let score = notelist_to_score(&notelist);
        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let beam_count = count_by_name(&commands, "Beam");

        // Files with eighth notes should produce beams
        assert!(
            beam_count > 0,
            "[{}] Has beamable notes but produced 0 beams",
            name
        );

        println!("[{}] Beams: {}", name, beam_count);
    }
}

// ============================================================================
// Command-stream hash: exact render output fingerprint for refactor safety
// ============================================================================

/// Exact render-command fingerprint for every Notelist fixture.
///
/// Same approach as the NGL hash test: captures the full sequence of render
/// commands. Any behavioral change will break the hash.
/// Use `REGENERATE_REFS=1 cargo test` to update baselines.
#[test]
fn test_all_notelists_command_stream_hashes() {
    let regenerate = std::env::var("REGENERATE_REFS").is_ok();

    let expected: std::collections::HashMap<&str, u64> = [
        ("accidentals", 13258621152728631058),
        ("BachEbSonata_20_2sizes", 7232367177398560301),
        ("BachEbSonata_20", 7232367177398560301),
        ("BachStAnne_63", 526179953182600275),
        ("barline_types", 3220218277451383302),
        ("bass_clef_melody", 10864819173219167405),
        ("beamed_eighths", 9300707455126913103),
        ("BinchoisDePlus_17", 14791302954260552598),
        ("chord_seconds", 12389437337333127973),
        ("chromatic_scale", 14352019221948210000),
        ("clef_change", 9660012672405078216),
        ("compound_meter", 13524826394777859837),
        ("Debussy_Images_9", 4771034404904755383),
        ("dotted_notes", 9385177304100386899),
        ("GoodbyePorkPieHat", 17927678918061319469),
        ("grace_notes_test", 4346517268942076026),
        ("HBD_33", 10391275324754389859),
        ("keysig_d_major", 7709985182125574940),
        ("keysig_eb_major", 5756093958194021238),
        ("keysig_flats_all", 11328957385195649723),
        ("keysig_sharps_all", 6329464454980248173),
        ("KillingMe_36", 13983884160719745862),
        ("ledger_lines", 2396464642998648319),
        ("MahlerLiedVonDE_25", 13485416604131252755),
        ("MendelssohnOp7N1_2", 15608006015635229732),
        ("mixed_durations", 1070242771764950778),
        ("RavelScarbo_15", 16713197321390867577),
        ("rests_all_durations", 6333270292709982740),
        ("SchenkerDiagram_Chopin_6", 1053927314743746776),
        ("SchoenbergOp19N1_21", 1094641778164682078),
        ("sixteenths_32nds", 5960767814495117776),
        ("TestMIDIChannels_3", 17247170979792144375),
        ("text_annotations", 15184301486670183885),
        ("tied_notes", 17026310924710363897),
        ("time_sig_changes", 15904241000110488154),
        ("tuplet_quintuplet", 13543752073658148699),
        ("tuplet_triplet", 4569946948154666291),
        ("two_voices", 9709569772121491040),
        ("Webern_Op5N3_22", 7293619344255285040),
        ("whole_notes", 1187747627616825682),
        ("wide_intervals", 6499683158596011409),
    ]
    .into_iter()
    .collect();

    let mut all_ok = true;
    for path in ALL_NOTELISTS {
        let name = short_name(path);
        let file = fs::File::open(path).unwrap();
        let notelist = parse_notelist(file).unwrap();
        let score = notelist_to_score(&notelist);

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();
        let hash = command_stream_hash(&commands);

        if regenerate {
            println!("        (\"{}\", {}),", name, hash);
        } else if let Some(&exp) = expected.get(name.as_str()) {
            if exp != 0 && hash != exp {
                eprintln!(
                    "[{}] HASH MISMATCH: expected {} got {} ({} commands)",
                    name,
                    exp,
                    hash,
                    commands.len()
                );
                all_ok = false;
            }
        }
    }

    if regenerate {
        println!("\n// Copy the lines above into the expected hash table");
        return;
    }

    assert!(
        all_ok,
        "Command-stream hash mismatches detected! \
         Run `REGENERATE_REFS=1 cargo test test_all_notelists_command_stream_hashes -- --nocapture` \
         to regenerate baselines after intentional changes."
    );
}

// ============================================================================
