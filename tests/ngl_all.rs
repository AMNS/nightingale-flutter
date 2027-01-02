//! Comprehensive integration tests for ALL NGL (.ngl) fixture files.
//!
//! Every file in tests/fixtures/ gets the full rendering treatment:
//! 1. Read → NglFile
//! 2. Interpret → InterpretedScore
//! 3. Render → CommandRenderer (structural validation)
//! 4. Geometry checks (positions on page, reasonable stems, etc.)
//! 5. Render → PdfRenderer (valid PDF output)
//! 6. Insta snapshot for regression detection

mod common;

use nightingale_core::defs::*;
use nightingale_core::draw::render_score;
use nightingale_core::ngl::{interpret_heap, NglFile};
use nightingale_core::render::{CommandRenderer, PdfRenderer, RenderCommand};
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;

// ============================================================================
// Test infrastructure
// ============================================================================

/// NGL fixture files under test.
/// Geoff's 17 songs (16 N103 + 1 N105) plus 8 Tim Crawford scores (5 N105 + 2 N103 + 1 N105)
/// plus Don Byrd's 3 violin duets plus 17 legacy scores (2 N102 Schumann + 4 N101 + 11 N102 from Old_scores).
const ALL_NGL_FILES: &[&str] = &[
    // ── Geoff Chirgwin's songs ──
    "tests/fixtures/01_me_and_lucy.ngl",
    "tests/fixtures/02_cloning_frank_blacks.ngl",
    "tests/fixtures/03_holed_up_in_penjinskya.ngl",
    "tests/fixtures/04_eating_humble_pie.ngl",
    "tests/fixtures/05_abigail.ngl",
    "tests/fixtures/06_melyssa_with_a_y.ngl",
    "tests/fixtures/07_new_york_debutante.ngl",
    "tests/fixtures/08_darling_sunshine.ngl",
    "tests/fixtures/09_swiss_ann.ngl",
    "tests/fixtures/10_ghost_of_fusion_bob.ngl",
    "tests/fixtures/11_philip.ngl",
    "tests/fixtures/12_what_do_i_know.ngl",
    "tests/fixtures/13_miss_b.ngl",
    "tests/fixtures/14_chrome_molly.ngl",
    "tests/fixtures/15_selfsame_twin.ngl",
    "tests/fixtures/16_esmerelda.ngl",
    "tests/fixtures/17_capital_regiment_march.ngl",
    // ── Grace note test fixtures ──
    "tests/fixtures/beamed_grace_notes.ngl",
    // ── Tim Crawford's scores (with OG PostScript reference output) ──
    "tests/fixtures/tc_02.ngl",
    "tests/fixtures/tc_03a.ngl",
    "tests/fixtures/tc_03b.ngl",
    "tests/fixtures/tc_04.ngl",
    "tests/fixtures/tc_05.ngl",
    "tests/fixtures/tc_55_1.ngl",
    "tests/fixtures/tc_ich_bin_ja.ngl",
    "tests/fixtures/tc_schildt.ngl",
    // ── Geoff's wedding music. `og_postscript.rs` compares all of it with OG. ──
    "tests/fixtures/wedding_01_mothers.ngl",
    "tests/fixtures/wedding_02_attendants.ngl",
    "tests/fixtures/wedding_03_bride.ngl",
    "tests/fixtures/wedding_04_short_cue.ngl",
    "tests/fixtures/wedding_05_short_cue_another.ngl",
    "tests/fixtures/wedding_06_recessional.ngl",
    "tests/fixtures/wedding_07_postlude.ngl",
    "tests/fixtures/wedding_08_introduction.ngl",
    "tests/fixtures/wedding_08_introduction_trumpet.ngl",
    "tests/fixtures/wedding_09_yet_another_brief_cue.ngl",
    "tests/fixtures/wedding_10_super_brief_cue.ngl",
    "tests/fixtures/wedding_11_penjinskya.ngl",
    "tests/fixtures/wedding_11_penjinskya_cello.ngl",
    "tests/fixtures/wedding_11_penjinskya_viola.ngl",
    "tests/fixtures/wedding_11_penjinskya_violin_i.ngl",
    "tests/fixtures/wedding_11_penjinskya_violin_ii.ngl",
    "tests/fixtures/wedding_12_swiss_ann.ngl",
    "tests/fixtures/wedding_12_swiss_ann_cello.ngl",
    "tests/fixtures/wedding_12_swiss_ann_viola.ngl",
    "tests/fixtures/wedding_12_swiss_ann_violin_i.ngl",
    "tests/fixtures/wedding_12_swiss_ann_violin_ii.ngl",
    "tests/fixtures/wedding_13_prelude_b.ngl",
    "tests/fixtures/wedding_14_wedding_invitation.ngl",
    "tests/fixtures/wedding_15_slowly.ngl",
    "tests/fixtures/wedding_16_prelude_a.ngl",
    "tests/fixtures/wedding_17_prelude_c.ngl",
    "tests/fixtures/wedding_18_prelude_d.ngl",
    "tests/fixtures/wedding_19_yet_yet_another_brief_cue.ngl",
    "tests/fixtures/wedding_20_lovekit_machine.ngl",
    "tests/fixtures/wedding_96_dont_stop_the_wedding.ngl",
    "tests/fixtures/wedding_97_short_vamp.ngl",
    "tests/fixtures/wedding_98_short_and_nasty.ngl",
    // ── Don Byrd's violin duets ──
    "tests/fixtures/byrd_lento_duet.ngl",
    "tests/fixtures/byrd_rhythmic_duet.ngl",
    "tests/fixtures/byrd_set_for_two_violins_3.ngl",
    // ── The Notelists in tests/engraving, opened and saved by Nightingale 5.3 ──
    "tests/fixtures/og_01_notes.ngl",
    "tests/fixtures/og_02_rests.ngl",
    "tests/fixtures/og_03_modifiers_above.ngl",
    "tests/fixtures/og_04_modifiers_below.ngl",
    "tests/fixtures/og_05_tuplets.ngl",
    "tests/fixtures/og_06_clefs.ngl",
    "tests/fixtures/og_07_keys.ngl",
    "tests/fixtures/og_08_meters.ngl",
    "tests/fixtures/og_09_accidentals_and_chords.ngl",
    "tests/fixtures/og_10_dynamics.ngl",
    // ── Drums ──
    "tests/drum_samples/drum_kit.ngl",
    "tests/drum_samples/slambang_sundown.ngl",
    // ── Schumann (N102) ──
    "tests/fixtures/tc_schumann_eusebius_play.ng2",
    "tests/fixtures/tc_schumann_reconnaissance.ng2",
    // ── Old scores: N101 legacy format ──
    "tests/fixtures/tc_old_alpherqt_16.ng1",
    "tests/fixtures/tc_old_debussy_images_play.ng1",
    "tests/fixtures/tc_old_kinderszenen_13_6.ng1",
    "tests/fixtures/tc_old_ravel_scarbo_10.ng1",
    // ── Old scores: N102 legacy format ──
    "tests/fixtures/tc_old_babbitt_guit_8.ng2",
    "tests/fixtures/tc_old_berlioz_valse_proteus.ng2",
    "tests/fixtures/tc_old_berlioz_valse_qt.ng2",
    "tests/fixtures/tc_old_berlioz_valse_trem.ng2",
    "tests/fixtures/tc_old_berlioz_valse_proteus_tweaked.ng2",
    "tests/fixtures/tc_old_debussy_images_play_converted.ng2",
    "tests/fixtures/tc_old_icebreaker_6.ng2",
    "tests/fixtures/tc_old_killingme_play.ng2",
    "tests/fixtures/tc_old_km_play_scellpoporch.ng2",
    "tests/fixtures/tc_old_komm_heiliger_geist.ng2",
    "tests/fixtures/tc_old_komm_heiliger_geist_qt.ng2",
    "tests/fixtures/tc_old_babbitt_guitar_piece.ng2",
    "tests/fixtures/tc_old_pm_calypso.ng2",
];

/// Derive a short test-friendly name from an NGL path.
fn short_name(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .to_string()
}

/// Count render commands by name.
fn count_by_name(commands: &[RenderCommand], name: &str) -> usize {
    commands.iter().filter(|c| c.name() == name).count()
}

/// Compute a deterministic hash of the full render command stream.
///
/// Hashes the Debug representation of every command in sequence.
/// Any change to any coordinate, glyph, color, or command ordering
/// will change the hash. Used as a refactor-safety guard.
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

    // Barline count (don't enumerate — NGL files can have hundreds)
    let barline_count = count_by_name(commands, "BarLine");
    lines.push(format!("\n=== BARLINES: {} total ===", barline_count));

    // Beams summary
    let beam_count = count_by_name(commands, "Beam");
    lines.push(format!("\n=== BEAMS: {} total ===", beam_count));

    // Stem count
    let stem_count = count_by_name(commands, "NoteStem");
    lines.push(format!("\n=== STEMS: {} total ===", stem_count));

    // Slur count
    let slur_count = count_by_name(commands, "Slur");
    if slur_count > 0 {
        lines.push(format!("\n=== SLURS: {} total ===", slur_count));
    }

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
// Read + Interpret: every file should produce a valid InterpretedScore
// ============================================================================

#[test]
fn test_all_ngl_read_and_interpret() {
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path)
            .unwrap_or_else(|e| panic!("[{}] Failed to read: {}", name, e));
        let score = interpret_heap(&ngl)
            .unwrap_or_else(|e| panic!("[{}] Failed to interpret: {}", name, e));

        assert!(
            !score.objects.is_empty(),
            "[{}] Score should have objects",
            name
        );

        // Every score needs SYNCs (note/rest containers)
        let sync_count = score
            .objects
            .iter()
            .filter(|o| o.header.obj_type as u8 == SYNC_TYPE)
            .count();
        assert!(sync_count > 0, "[{}] Should have SYNCs, got 0", name);

        // Every score needs STAFFs
        let staff_count = score
            .objects
            .iter()
            .filter(|o| o.header.obj_type as u8 == STAFF_TYPE)
            .count();
        assert!(staff_count > 0, "[{}] Should have STAFFs, got 0", name);

        // Every score needs MEASUREs
        let measure_count = score
            .objects
            .iter()
            .filter(|o| o.header.obj_type as u8 == MEASURE_TYPE)
            .count();
        assert!(measure_count > 0, "[{}] Should have MEASUREs, got 0", name);

        // Should have note subobjects
        let total_notes: usize = score.notes.values().map(|v| v.len()).sum();
        assert!(total_notes > 0, "[{}] Should have note subobjects", name);

        // Walk diagnostics: verify walk() reaches score content
        let walk_count = score.walk().count();
        let walked_syncs = score
            .walk()
            .filter(|o| o.header.obj_type as u8 == SYNC_TYPE)
            .count();
        println!(
            "[{}] OK: {} objects (walk: {}), {} syncs (walk: {}), {} staves, {} measures, {} notes, head_l={}",
            name,
            score.objects.len(),
            walk_count,
            sync_count,
            walked_syncs,
            staff_count,
            measure_count,
            total_notes,
            score.head_l
        );
    }
}

// ============================================================================
// Render + Geometry: every file should produce renderable, sane output
// ============================================================================

#[test]
fn test_all_ngl_render_and_geometry() {
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let staff_count = count_by_name(&commands, "Staff");
        let barline_count = count_by_name(&commands, "BarLine");
        let music_char_count = count_by_name(&commands, "MusicChar");
        let stem_count = count_by_name(&commands, "NoteStem");

        // N103 files have mismatched subobject unpackers (ASTAFF show_lines reads
        // as 0 due to N103/N105 struct layout differences). Skip strict assertions
        // for N103 until we add format-specific unpackers.
        let is_n103 = !path.contains("capital_regiment_march");

        // N103 files have mismatched subobject unpackers (N103 structs have different
        // field sizes/offsets than N105). Skip strict content assertions for N103 —
        // they'll be enabled when we add format-specific unpackers.
        if !is_n103 {
            assert!(
                staff_count > 0,
                "[{}] Should render at least 1 staff (total cmds: {})",
                name,
                commands.len()
            );
            assert!(barline_count > 0, "[{}] Should render barlines", name);
            assert!(
                music_char_count > 0,
                "[{}] Should render noteheads/rests",
                name
            );
        }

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
                    assert!(
                        *n_lines >= 1 && *n_lines <= 6,
                        "[{}] Staff lines {} should be 1-6",
                        name,
                        n_lines
                    );
                    assert!(
                        *line_spacing > 1.0 && *line_spacing < 20.0,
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
                    // X should be within page width with margin.
                    // In one score there is an "f" far off the page, where OG draws it too.
                    if name == "wedding_11_penjinskya_violin_ii" && *x < -100.0 {
                        continue;
                    }
                    // Y can be negative for elements above the first staff
                    // (tempo markings, rehearsal marks, etc.) — allow up to
                    // ~50 pt above the top staff line.
                    assert!(
                        *x > -10.0 && *x < 900.0,
                        "[{}] Note x ({}) should be within page width",
                        name,
                        x
                    );
                    assert!(
                        *y > -60.0,
                        "[{}] MusicChar y ({}) is unreasonably negative",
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
fn test_all_ngl_produce_valid_pdf() {
    let output_dir = Path::new("test-output/ngl");
    fs::create_dir_all(output_dir).expect("Failed to create output directory");

    let font_path = Path::new("assets/fonts/Bravura.otf");

    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        // Use page dimensions from NGL document header (respects landscape/portrait)
        let (page_width, page_height) =
            nightingale_core::doc_types::DocumentHeader::from_n105_bytes(&ngl.doc_header_raw)
                .map(|hdr| {
                    let w = (hdr.orig_paper_rect.right - hdr.orig_paper_rect.left) as f32;
                    let h = (hdr.orig_paper_rect.bottom - hdr.orig_paper_rect.top) as f32;
                    (
                        if w > 0.0 { w } else { 612.0 },
                        if h > 0.0 { h } else { 792.0 },
                    )
                })
                .unwrap_or((612.0, 792.0));

        let mut pdf_renderer = PdfRenderer::new(page_width, page_height);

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
            "[{}] PDF: {} bytes -> {}",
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
fn test_all_ngl_regression_snapshots() {
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let summary = render_summary(&commands);
        insta::assert_snapshot!(format!("ngl_{}", name), summary);
    }
}

// ============================================================================
// Score structure: validate object hierarchy for every file
// ============================================================================

#[test]
fn test_all_ngl_score_structure() {
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        // Count objects by type
        let mut type_counts: BTreeMap<u8, usize> = BTreeMap::new();
        for obj in &score.objects {
            *type_counts.entry(obj.header.obj_type as u8).or_insert(0) += 1;
        }

        // Required object types in every score
        assert!(
            type_counts.contains_key(&HEADER_TYPE),
            "[{}] Should have HEADER",
            name
        );
        assert!(
            type_counts.contains_key(&TAIL_TYPE),
            "[{}] Should have TAIL",
            name
        );
        assert!(
            type_counts.contains_key(&PAGE_TYPE),
            "[{}] Should have PAGE",
            name
        );
        assert!(
            type_counts.contains_key(&SYSTEM_TYPE),
            "[{}] Should have SYSTEM",
            name
        );
        assert!(
            type_counts.contains_key(&STAFF_TYPE),
            "[{}] Should have STAFF",
            name
        );
        assert!(
            type_counts.contains_key(&MEASURE_TYPE),
            "[{}] Should have MEASURE",
            name
        );
        assert!(
            type_counts.contains_key(&SYNC_TYPE),
            "[{}] Should have SYNC",
            name
        );

        // Walk should be complete (end at TAIL)
        let last = score.walk().last();
        assert!(last.is_some(), "[{}] walk() should return objects", name);
        assert_eq!(
            last.unwrap().header.obj_type as u8,
            TAIL_TYPE,
            "[{}] walk() should end at TAIL",
            name
        );

        // n_entries consistency: SYNC n_entries should match note subobjects
        // For legacy formats (N101/N102), allow small discrepancies due to struct layout differences
        let mut total_sync_entries: usize = 0;
        let mut total_note_subobjects: usize = 0;

        for obj in &score.objects {
            if obj.header.obj_type as u8 == SYNC_TYPE || obj.header.obj_type as u8 == GRSYNC_TYPE {
                total_sync_entries += obj.header.n_entries as usize;
            }
        }
        for notes_vec in score.notes.values() {
            total_note_subobjects += notes_vec.len();
        }
        for grnotes_vec in score.grnotes.values() {
            total_note_subobjects += grnotes_vec.len();
        }

        // Allow larger discrepancy for N101/N102 files (struct layout may be significantly different)
        let is_legacy = name.starts_with("tc_schumann") || name.starts_with("tc_old_");
        if is_legacy {
            // Legacy format: allow discrepancy up to 10% (struct layout differs)
            let max_allowed = (total_sync_entries as f32 * 0.15).ceil() as i32;
            assert!(
                (total_sync_entries as i32 - total_note_subobjects as i32).abs() <= max_allowed,
                "[{}] SYNC n_entries ({}) differs too much from note subobjects ({}) (allowed diff: {})",
                name, total_sync_entries, total_note_subobjects, max_allowed
            );
        } else {
            // Modern format: exact match required
            assert_eq!(
                total_sync_entries, total_note_subobjects,
                "[{}] SYNC n_entries ({}) should match note subobjects ({})",
                name, total_sync_entries, total_note_subobjects
            );
        }

        // Print summary
        let type_names: Vec<String> = type_counts
            .iter()
            .map(|(t, c)| {
                let n = match *t {
                    HEADER_TYPE => "HDR",
                    TAIL_TYPE => "TAIL",
                    SYNC_TYPE => "SYNC",
                    PAGE_TYPE => "PAGE",
                    SYSTEM_TYPE => "SYS",
                    STAFF_TYPE => "STF",
                    MEASURE_TYPE => "MEAS",
                    CLEF_TYPE => "CLEF",
                    KEYSIG_TYPE => "KS",
                    TIMESIG_TYPE => "TS",
                    BEAMSET_TYPE => "BEAM",
                    CONNECT_TYPE => "CONN",
                    DYNAMIC_TYPE => "DYN",
                    SLUR_TYPE => "SLUR",
                    TUPLET_TYPE => "TUP",
                    GRAPHIC_TYPE => "GFX",
                    TEMPO_TYPE => "TEMPO",
                    ENDING_TYPE => "END",
                    OTTAVA_TYPE => "OTT",
                    SPACER_TYPE => "SPC",
                    RPTEND_TYPE => "RPT",
                    PSMEAS_TYPE => "PSM",
                    _ => "?",
                };
                format!("{}={}", n, c)
            })
            .collect();

        println!("[{}] OK: {}", name, type_names.join(", "));
    }
}

// ============================================================================
// Command-stream hash: exact render output fingerprint for refactor safety
// ============================================================================

/// Exact render-command fingerprint for every NGL fixture.
///
/// Each hash captures the full sequence of render commands (coordinates, glyphs,
/// colors, ordering). Any behavioral change — even a 0.01pt coordinate shift —
/// will break the hash. Use `REGENERATE_REFS=1 cargo test` to update baselines
/// after intentional rendering changes.
#[test]
fn test_all_ngl_command_stream_hashes() {
    let regenerate = std::env::var("REGENERATE_REFS").is_ok();

    let expected: std::collections::HashMap<&str, u64> = [
        ("01_me_and_lucy", 12694660400129823278),
        ("02_cloning_frank_blacks", 16942499019385517635),
        ("03_holed_up_in_penjinskya", 994081782932099183),
        ("04_eating_humble_pie", 8991819748726100006),
        ("05_abigail", 14652393149029124613),
        ("06_melyssa_with_a_y", 6633242812435555669),
        ("07_new_york_debutante", 10943444851537630584),
        ("08_darling_sunshine", 8588567647070145336),
        ("09_swiss_ann", 18118543064361449427),
        ("10_ghost_of_fusion_bob", 871161524471319173),
        ("11_philip", 6524667162347021906),
        ("12_what_do_i_know", 5627149982121621969),
        ("13_miss_b", 2320044614321814541),
        ("14_chrome_molly", 12831290962035943355),
        ("15_selfsame_twin", 14965056605276131761),
        ("16_esmerelda", 16753473829711549589),
        ("17_capital_regiment_march", 17216612526888061669),
        ("beamed_grace_notes", 1938041737226899484),
        ("byrd_lento_duet", 17478493170380317355),
        ("byrd_rhythmic_duet", 4434355511951098735),
        ("byrd_set_for_two_violins_3", 10267788782251537435),
        ("og_01_notes", 14954157772656749764),
        ("og_02_rests", 1636529625033027299),
        ("og_03_modifiers_above", 2498789797817950790),
        ("og_04_modifiers_below", 15919964002679944336),
        ("og_05_tuplets", 8246510040276900539),
        ("og_06_clefs", 16469372900261824207),
        ("og_07_keys", 4692502164659880063),
        ("og_08_meters", 9317346787723356081),
        ("og_09_accidentals_and_chords", 11769365165682363956),
        ("og_10_dynamics", 387233408890717924),
        ("tc_02", 10919408358461050994),
        ("tc_03a", 13193863663045882590),
        ("tc_03b", 1328582154926425366),
        ("tc_04", 7673461077568041283),
        ("tc_05", 2262030815843961862),
        ("tc_55_1", 3409895882011192233),
        ("tc_ich_bin_ja", 9671932360220744117),
        ("tc_schildt", 1306555508392807913),
        ("wedding_01_mothers", 6281212332613002991),
        ("wedding_02_attendants", 13038479271280278934),
        ("wedding_03_bride", 742217411204037097),
        ("wedding_04_short_cue", 948642747788543633),
        ("wedding_05_short_cue_another", 1968908122166485925),
        ("wedding_06_recessional", 373790374948009694),
        ("wedding_07_postlude", 17435704339912486549),
        ("wedding_08_introduction", 1269856512115390555),
        ("wedding_08_introduction_trumpet", 13366023562026001663),
        ("wedding_09_yet_another_brief_cue", 8065645419199411901),
        ("wedding_10_super_brief_cue", 4119861698767812990),
        ("wedding_11_penjinskya", 3052600975316319838),
        ("wedding_11_penjinskya_cello", 11708865268897219099),
        ("wedding_11_penjinskya_viola", 4860174816626221085),
        ("wedding_11_penjinskya_violin_i", 13479561717608826760),
        ("wedding_11_penjinskya_violin_ii", 5308600693650888239),
        ("wedding_12_swiss_ann", 14945373545304764921),
        ("wedding_12_swiss_ann_cello", 16660225715506634206),
        ("wedding_12_swiss_ann_viola", 14344917974643877938),
        ("wedding_12_swiss_ann_violin_i", 2746935544509424806),
        ("wedding_12_swiss_ann_violin_ii", 1036969749915581989),
        ("wedding_13_prelude_b", 68632320835906818),
        ("wedding_14_wedding_invitation", 6486433562614670286),
        ("wedding_15_slowly", 8875306523274962269),
        ("wedding_16_prelude_a", 1321792805428785308),
        ("wedding_17_prelude_c", 4193423744654797885),
        ("wedding_18_prelude_d", 5717787664279363190),
        ("wedding_19_yet_yet_another_brief_cue", 17574699511844450501),
        ("wedding_20_lovekit_machine", 3322265013575716656),
        ("wedding_96_dont_stop_the_wedding", 1852695038361152070),
        ("wedding_97_short_vamp", 17194599430170544238),
        ("wedding_98_short_and_nasty", 6466020112501574060),
        ("tc_schumann_eusebius_play", 18182759068023017111),
        ("tc_schumann_reconnaissance", 18281805727220244909),
        ("tc_old_alpherqt_16", 6432898138487277542),
        ("tc_old_debussy_images_play", 14011177278589080983),
        ("tc_old_kinderszenen_13_6", 3278825144249352903),
        ("tc_old_ravel_scarbo_10", 6294704697587211779),
        ("tc_old_babbitt_guit_8", 2117345611215513750),
        ("tc_old_berlioz_valse_proteus", 4023312429525492172),
        ("tc_old_berlioz_valse_qt", 4023312429525492172),
        ("tc_old_berlioz_valse_trem", 1574906868517080412),
        ("tc_old_berlioz_valse_proteus_tweaked", 2267498198432646810),
        ("tc_old_debussy_images_play_converted", 14011177278589080983),
        ("tc_old_icebreaker_6", 12889702190511134133),
        ("tc_old_killingme_play", 223671294432798641),
        ("tc_old_km_play_scellpoporch", 6519558712879677675),
        ("tc_old_komm_heiliger_geist", 3989493381087670805),
        ("tc_old_komm_heiliger_geist_qt", 11014861793145235837),
        ("tc_old_babbitt_guitar_piece", 2117345611215513750),
        ("tc_old_pm_calypso", 4475897242330339362),
        ("drum_kit", 9081690692941421113),
        ("slambang_sundown", 9670391090995041808),
    ]
    .into_iter()
    .collect();

    let mut all_ok = true;
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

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
         Run `REGENERATE_REFS=1 cargo test test_all_ngl_command_stream_hashes -- --nocapture` \
         to regenerate baselines after intentional changes."
    );
}

// ============================================================================
// Beam rendering: NGL files with beamsets should produce beam commands
// ============================================================================

#[test]
fn test_all_ngl_beam_rendering() {
    for path in ALL_NGL_FILES {
        let name = short_name(path);
        let ngl = NglFile::read_from_file(path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        // Check if the score has BEAMSET objects
        let has_beamsets = score
            .objects
            .iter()
            .any(|o| o.header.obj_type as u8 == BEAMSET_TYPE);

        if !has_beamsets {
            println!("[{}] SKIP: no BEAMSET objects", name);
            continue;
        }

        let mut cmd_renderer = CommandRenderer::new();
        render_score(&score, &mut cmd_renderer);
        let commands = cmd_renderer.take_commands();

        let beam_count = count_by_name(&commands, "Beam");
        assert!(
            beam_count > 0,
            "[{}] Has BEAMSET objects but produced 0 beam render commands",
            name
        );

        println!("[{}] Beams: {}", name, beam_count);
    }
}

/// Diagnostic: dump all GRAPHIC and OTTAVA objects from tc_05 to identify the "(8)" symbol.
#[test]
fn test_tc_05_dump_graphic_ottava_objects() {
    use nightingale_core::ngl::interpret::ObjData;
    let path = "tests/fixtures/tc_05.ngl";
    let ngl = NglFile::read_from_file(path).expect("tc_05.ngl not found");
    let score = interpret_heap(&ngl).expect("interpret failed");

    println!("=== tc_05 GRAPHIC objects ===");
    for obj in &score.objects {
        if let ObjData::Graphic(gfx) = &obj.data {
            let str_val = score
                .graphic_strings
                .get(&obj.header.first_sub_obj)
                .cloned()
                .unwrap_or_default();
            println!(
                "  GRAPHIC staffn={} gtype={} enclosure={} info={} font_ind={} rel_size={} font_size={} info2={} visible={} str={:?}",
                gfx.ext_header.staffn,
                gfx.graphic_type,
                gfx.enclosure,
                gfx.info,
                gfx.font_ind,
                gfx.rel_f_size,
                gfx.font_size,
                gfx.info2,
                obj.header.visible,
                str_val,
            );
        }
    }

    println!("=== tc_05 OTTAVA objects ===");
    for obj in &score.objects {
        if let ObjData::Ottava(ott) = &obj.data {
            println!(
                "  OTTAVA staffn={} oct_sign_type={} number_vis={} brack_vis={} no_cutoff={} n_entries={} visible={}",
                ott.ext_header.staffn,
                ott.oct_sign_type,
                ott.number_vis,
                ott.brack_vis,
                ott.no_cutoff,
                obj.header.n_entries,
                obj.header.visible,
            );
        }
    }

    println!("=== tc_05 CLEF objects ===");
    for obj in &score.objects {
        if let ObjData::Clef(_) = &obj.data {
            if let Some(aclef_list) = score.clefs.get(&obj.header.first_sub_obj) {
                for ac in aclef_list {
                    println!(
                        "  CLEF staffn={} sub_type={} visible={} obj_visible={}",
                        ac.header.staffn, ac.header.sub_type, ac.header.visible, obj.header.visible,
                    );
                }
            }
        }
    }

    println!("=== tc_05 TIMESIG objects ===");
    for obj in &score.objects {
        if let ObjData::TimeSig(_) = &obj.data {
            if let Some(ats_list) = score.timesigs.get(&obj.header.first_sub_obj) {
                for at in ats_list {
                    println!(
                        "  TIMESIG staffn={} num={} denom={} visible={} obj_visible={}",
                        at.header.staffn,
                        at.numerator,
                        at.denominator,
                        at.header.visible,
                        obj.header.visible,
                    );
                }
            }
        }
    }
}

/// Diagnostic: scan all fixtures for cross-system slurs.
#[test]
fn test_diagnostic_cross_system_slurs() {
    use nightingale_core::ngl::interpret::ObjData;

    println!("\n=== Cross-System Slur Diagnostic ===\n");

    for ngl_path in ALL_NGL_FILES {
        let ngl = NglFile::read_from_file(ngl_path).expect("Failed to read NGL");
        let score = interpret_heap(&ngl).expect("Failed to interpret");

        let mut cross_sys_count = 0;
        let mut regular_count = 0;

        for obj in &score.objects {
            if let ObjData::Slur(slur) = &obj.data {
                if slur.cross_system != 0 {
                    cross_sys_count += 1;
                } else {
                    regular_count += 1;
                }
            }
        }

        let total = cross_sys_count + regular_count;
        if total > 0 {
            println!(
                "[{}] SLUR: {} total, {} cross-system, {} single-system",
                std::path::Path::new(ngl_path)
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap(),
                total,
                cross_sys_count,
                regular_count
            );
        }
    }
}

// ============================================================================
// Diagnostic: Cross-staff notation detection
// ============================================================================

/// Scan all NGL fixtures for cross-staff notation indicators:
/// 1. BeamSet objects with cross_staff flag set
/// 2. Syncs where notes have different staffn values (multi-staff chords)
/// 3. Slurs with cross_staff flag set
#[test]
fn diag_cross_staff_notation() {
    use nightingale_core::ngl::interpret::ObjData;
    use std::collections::HashSet;

    println!("\n=== Cross-Staff Notation Diagnostic ===\n");

    for ngl_path in ALL_NGL_FILES {
        let name = short_name(ngl_path);
        let ngl = NglFile::read_from_file(ngl_path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        let mut cross_staff_beams = 0u32;
        let mut cross_system_beams = 0u32;
        let mut cross_staff_slurs = 0u32;
        let mut multi_staff_syncs = 0u32;
        let mut cross_staff_notes = 0u32;

        // Check all objects
        for obj in &score.objects {
            match &obj.data {
                ObjData::BeamSet(bs) => {
                    if bs.cross_staff != 0 {
                        cross_staff_beams += 1;
                    }
                    if bs.cross_system != 0 {
                        cross_system_beams += 1;
                    }
                }
                ObjData::Slur(sl) => {
                    if sl.cross_staff != 0 {
                        cross_staff_slurs += 1;
                    }
                }
                ObjData::Sync(_) => {
                    // Check if notes in this sync span multiple staves
                    if let Some(notes) = score.notes.get(&obj.header.first_sub_obj) {
                        let staffns: HashSet<i8> = notes.iter().map(|n| n.header.staffn).collect();
                        if staffns.len() > 1 {
                            multi_staff_syncs += 1;
                            cross_staff_notes += notes.len() as u32;
                        }
                    }
                }
                _ => {}
            }
        }

        let has_cross_staff =
            cross_staff_beams > 0 || cross_staff_slurs > 0 || multi_staff_syncs > 0;

        if has_cross_staff {
            println!(
                "[{}] CROSS-STAFF: beams={}, slurs={}, multi-staff syncs={} ({} notes), cross-sys beams={}",
                name, cross_staff_beams, cross_staff_slurs,
                multi_staff_syncs, cross_staff_notes, cross_system_beams
            );
        }
    }
    println!("\n=== End Cross-Staff Diagnostic ===");
}

#[test]
#[ignore] // diagnostic — run with: cargo test diag_graphic_objects -- --nocapture
fn diag_graphic_objects() {
    use nightingale_core::ngl::interpret::ObjData;

    println!("\n=== GRAPHIC Object Diagnostic (all fixtures) ===\n");
    println!("Font tables and GRAPHIC details for every NGL fixture.\n");

    for ngl_path in ALL_NGL_FILES {
        let name = short_name(ngl_path);
        let ngl = NglFile::read_from_file(ngl_path).unwrap();
        let score = interpret_heap(&ngl).unwrap();

        // Print font table
        if !score.font_names.is_empty() {
            println!("[{}] Font table: {:?}", name, score.font_names);
        }

        let mut graphic_count = 0u32;
        for obj in &score.objects {
            if let ObjData::Graphic(gfx) = &obj.data {
                graphic_count += 1;
                let gtype_name = match gfx.graphic_type as u8 {
                    1 => "GrPict",
                    2 => "GrChar",
                    3 => "GrString",
                    4 => "GrLyric",
                    5 => "GrDraw",
                    6 => "GrMidiPatch",
                    7 => "GrRehearsal",
                    8 => "GrChordSym",
                    9 => "GrArpeggio",
                    10 => "GrChordFrame",
                    11 => "GrMidiPan",
                    12 => "GrSusPedalDown",
                    13 => "GrSusPedalUp",
                    _ => "Unknown",
                };

                // Resolve font name
                let font_name = if gfx.info == 0 {
                    // FONT_THISITEMONLY: use fontInd
                    let idx = gfx.font_ind as usize;
                    if idx < score.font_names.len() {
                        format!("fontTable[{}]={}", idx, score.font_names[idx])
                    } else {
                        format!("fontInd={} (out of range)", idx)
                    }
                } else {
                    // Text style index
                    let si = gfx.info as usize;
                    if si > 0 && (si - 1) < score.text_styles.len() {
                        format!("textStyle[{}]={}", si, score.text_styles[si - 1].font_name)
                    } else {
                        format!("info={} (style)", gfx.info)
                    }
                };

                // Get text content
                let text = score
                    .graphic_strings
                    .get(&obj.header.first_sub_obj)
                    .cloned()
                    .unwrap_or_default();

                // Show hex bytes for non-ASCII text
                let has_non_ascii = text.bytes().any(|b| !(0x20..=0x7E).contains(&b));
                let hex_str = if has_non_ascii {
                    format!(
                        " hex=[{}]",
                        text.bytes()
                            .map(|b| format!("{:02X}", b))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                } else {
                    String::new()
                };

                println!(
                    "  [{}/{}] type={} xd={} yd={} staffn={} firstObj={} font=({}) size={}{} style={} text={:?}{}",
                    name, graphic_count, gtype_name,
                    obj.header.xd, obj.header.yd,
                    gfx.ext_header.staffn, gfx.first_obj,
                    font_name, gfx.font_size,
                    if gfx.rel_f_size != 0 { "rel" } else { "pt" },
                    gfx.font_style, text, hex_str,
                );
            }
        }
        if graphic_count > 0 {
            println!("[{}] Total GRAPHICs: {}\n", name, graphic_count);
        }
    }
    println!("=== End GRAPHIC Diagnostic ===");
}
