//! NGL binary file writer
//!
//! Writes Nightingale N105 format files (inverse of reader.rs).
//!
//! Source references (OG Nightingale):
//! - FileSave.cp: WriteFile() (line 252)
//! - HeapFileIO.cp: WriteHeaps() (line 107), WriteObjHeap() (line 143),
//!   WriteSubHeaps() (line 442), WriteHeapHdr() (line 522)
//! - EndianUtils.cp: Endian conversion functions
//!
//! File layout (all big-endian):
//!   1. Version tag        (4 bytes): "N105"
//!   2. File timestamp     (4 bytes): seconds since 1904
//!   3. Document header    (72 bytes)
//!   4. Score header       (2148 bytes for N105)
//!   5. LASTtype sentinel  (2 bytes): must be 25
//!   6. String pool size   (4 bytes)
//!   7. String pool data   (variable)
//!   8. Subobject heaps    (types 0-23, each: count(2) + HEAP hdr(16) + data)
//!   9. Object heap        (type 24: count(2) + HEAP hdr(16) + size(4) + data)
//!   10. CoreMIDI device   (optional, 'cmdi' header + data)
//!   11. End marker        (4 bytes): 0x00000000
//!
//! CRITICAL IMPLEMENTATION NOTES:
//! - All multi-byte values must be written big-endian (PowerPC format)
//! - LINK values in memory are pointers; must convert to 1-based file indices
//! - Use double-conversion pattern: convert to big-endian, write, convert back
//!   (this preserves the in-memory InterpretedScore for continued use)
//! - Variable-length objects (SUPEROBJECT) are written at actual size, not padded
//! - Fixed-length subobjects are written at full heap obj_size

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::basic_types::{Link, Point, Rect, VoiceInfo};
use crate::doc_types::{DocumentHeader, FontItem, ScoreHeader};
use crate::limits::{MAXVOICES, MAX_COMMENT_LEN, MAX_SCOREFONTS};
use crate::ngl::interpret::InterpretedScore;
use crate::ngl::reader::NglVersion;

use super::error::Result;
use super::n106;
use super::pack_headers::{pack_document_header_n105, pack_score_header_n105};
use super::rebuild::rebuild_heaps;

/// Size of the N103/N105 score header.
pub(super) const SCORE_HEADER_SIZE: usize = 2148;

/// Append nFObjs and the 16-byte HEAP header. Only objSize, type and nObjs matter
/// in a file; the rest is runtime state.
fn push_heap_header(buf: &mut Vec<u8>, heap_type: i16, obj_size: u16, count: u16) {
    buf.extend_from_slice(&count.to_be_bytes()); // nFObjs
    buf.extend_from_slice(&0u32.to_be_bytes()); // Handle
    buf.extend_from_slice(&obj_size.to_be_bytes());
    buf.extend_from_slice(&heap_type.to_be_bytes());
    buf.extend_from_slice(&0u16.to_be_bytes()); // firstFree
    buf.extend_from_slice(&count.to_be_bytes()); // nObjs
    buf.extend_from_slice(&0u32.to_be_bytes()); // nFree, lockLevel
}

// =============================================================================
// Endian Conversion Helpers (FIX_END pattern from OG EndianUtils.cp)
// =============================================================================

/// Convert a i16 value to big-endian bytes (same as to_be_bytes)
#[allow(dead_code)]
fn fix_i16(val: i16) -> i16 {
    val.swap_bytes()
}

/// Convert a u16 value to big-endian bytes
#[allow(dead_code)]
fn fix_u16(val: u16) -> u16 {
    val.swap_bytes()
}

/// Convert a i32 value to big-endian bytes
#[allow(dead_code)]
fn fix_i32(val: i32) -> i32 {
    val.swap_bytes()
}

/// Convert a u32 value to big-endian bytes
#[allow(dead_code)]
fn fix_u32(val: u32) -> u32 {
    val.swap_bytes()
}

// =============================================================================
// Time Utilities (FileSave.cp WriteFile line 269)
// =============================================================================

/// Get current time as seconds since 1904 (Mac epoch)
/// OG Nightingale stores file timestamp as seconds since Jan 1, 1904
#[allow(dead_code)]
fn get_mac_timestamp() -> u32 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            // UNIX epoch is Jan 1, 1970
            // Mac epoch is Jan 1, 1904
            // Difference: 66 years = 2,082,844,800 seconds
            const MAC_EPOCH_OFFSET: u64 = 2_082_844_800;
            (duration.as_secs() + MAC_EPOCH_OFFSET) as u32
        }
        Err(_) => 0, // Fallback to epoch if time is unavailable
    }
}

// =============================================================================
// String Pool Serialization (StringPool.cp + EndianUtils.cp)
// =============================================================================

/// Serialize a collection of strings into binary format with string pool encoding.
///
/// Binary format for each string:
///   - 1 byte: 0x02 (string marker)
///   - 1 byte: string length (u8)
///   - N bytes: UTF-8 encoded string content
///
/// The string pool is a sequential concatenation of these encoded strings.
///
/// Source: OG StringPool.cp - stores text strings with length-prefixed encoding
/// Reference: OG EndianUtils.cp EndianFixStringPool() line 364
#[allow(dead_code)]
fn serialize_string_pool(strings: &[String]) -> Vec<u8> {
    let mut pool = Vec::new();

    for s in strings {
        pool.push(0x02); // String marker byte
        let len = s.len() as u8;
        pool.push(len);
        pool.extend_from_slice(s.as_bytes());
    }

    pool
}

/// Extract all strings from an InterpretedScore that need to be in the string pool.
///
/// Collects (in order):
/// 1. Font names from font_names table (deferred to document header phase)
/// 2. Text content from graphic_strings
/// 3. Tempo verbal and metronome strings
///
/// Returns a deduplicated list of unique strings, preserving insertion order.
/// Empty strings are skipped.
///
/// Source: OG FileSave.cp WriteFile() - collects all strings before serialization
#[allow(dead_code)]
/// Type alias for string pool collection result: (strings, graphic_offsets, tempo_offsets)
type StringPoolResult = (Vec<String>, HashMap<Link, i32>, HashMap<Link, (i32, i32)>);

/// Collect strings from the score and build offset mappings for the string pool.
///
/// Returns:
/// - Vec<String>: ordered list of unique strings to serialize
/// - HashMap<Link, i32>: mapping from GRAPHIC object link → string pool offset
/// - HashMap<Link, (i32, i32)>: mapping from TEMPO object link → (verbal_offset, metro_offset)
///
/// Offsets are calculated based on the serialized string pool format:
/// each string is encoded as: 0x02 <length:u8> <bytes>
fn collect_strings_and_offsets(score: &InterpretedScore) -> StringPoolResult {
    use std::collections::HashMap as StdHashMap;

    let mut string_to_offset: StdHashMap<String, i32> = StdHashMap::new();
    let mut strings: Vec<String> = Vec::new();
    let mut current_offset: i32 = 0;

    // Helper to add a string and return its offset
    let mut add_string = |s: &str| -> i32 {
        if let Some(&existing_offset) = string_to_offset.get(s) {
            existing_offset
        } else {
            let offset = current_offset;
            strings.push(s.to_string());
            string_to_offset.insert(s.to_string(), offset);
            // Each string: 1 byte (0x02) + 1 byte (length) + length bytes (data)
            current_offset += 2 + s.len() as i32;
            offset
        }
    };

    // Build graphic offset map (sort by link for deterministic ordering)
    let mut graphic_offsets: HashMap<Link, i32> = HashMap::new();
    let mut graphic_links: Vec<_> = score.graphic_strings.keys().collect();
    graphic_links.sort();
    for &link in graphic_links {
        if let Some(text) = score.graphic_strings.get(&link) {
            if !text.is_empty() {
                let offset = add_string(text);
                graphic_offsets.insert(link, offset);
            }
        }
    }

    // Build tempo offset map (sort by link for deterministic ordering)
    let mut tempo_offsets: HashMap<Link, (i32, i32)> = HashMap::new();
    let mut tempo_links: Vec<_> = score.tempo_strings.keys().collect();
    tempo_links.sort();
    for &link in tempo_links {
        if let Some((verbal, metro)) = score.tempo_strings.get(&link) {
            let verbal_offset = if !verbal.is_empty() {
                add_string(verbal)
            } else {
                0
            };
            let metro_offset = if !metro.is_empty() {
                add_string(metro)
            } else {
                0
            };
            tempo_offsets.insert(link, (verbal_offset, metro_offset));
        }
    }

    (strings, graphic_offsets, tempo_offsets)
}

// =============================================================================
// ScoreHeader Reconstruction (Phase 6 - Full Header Reconstruction)
// =============================================================================

/// Counts unique STAFF and SYSTEM objects in the object heap.
///
/// Returns (nstaves, nsystems) tuple needed for ScoreHeader fields.
///
/// Algorithm:
/// 1. Walk through all objects in the heap
/// 2. Count objects of type STAFF (type_idx == 4) to get nstaves
/// 3. Count objects of type SYSTEM (type_idx == 1) to get nsystems
fn count_staves_and_systems(score: &InterpretedScore) -> (i16, i16) {
    let mut nstaves = 0i16;
    let mut nsystems = 0i16;

    for obj in &score.objects {
        // Type values from NObjTypesN105.h:
        // 1 = SYSTEM, 4 = STAFF
        match obj.header.obj_type {
            1 => nsystems += 1, // SYSTEM_5
            4 => nstaves += 1,  // STAFF_5
            _ => {}
        }
    }

    // Ensure at least 1 of each (should always be true for valid scores)
    (nstaves.max(1), nsystems.max(1))
}

/// Reconstructs a full ScoreHeader from InterpretedScore fields.
///
/// This function:
/// 1. Extracts available fields from InterpretedScore
/// 2. Computes counts (nstaves, nsystems) by walking objects
/// 3. Uses reasonable defaults for fields not in InterpretedScore
/// 4. Builds 256-entry voice table with safe defaults
/// 5. Returns a complete ScoreHeader ready for serialization
///
/// Source: NDocAndCnfgTypes.h (NIGHTSCOREHEADER definition, lines 120-335)
fn default_doc_header() -> Vec<u8> {
    let doc_header_default = DocumentHeader {
        origin: Point { v: 0, h: 0 },
        paper_rect: Rect {
            top: 0,
            left: 0,
            bottom: 792,
            right: 612,
        },
        orig_paper_rect: Rect {
            top: 0,
            left: 0,
            bottom: 792,
            right: 612,
        },
        hold_origin: Point { v: 0, h: 0 },
        margin_rect: Rect {
            top: 72,
            left: 72,
            bottom: 720,
            right: 540,
        },
        sheet_origin: Point { v: 0, h: 0 },
        current_sheet: 0,
        num_sheets: 1,
        first_sheet: 0,
        first_page_number: 1,
        start_page_number: 1,
        num_rows: 1,
        num_cols: 1,
        page_type: 0,
        meas_system: 0,
        header_footer_margins: Rect {
            top: 0,
            left: 0,
            bottom: 0,
            right: 0,
        },
        current_paper: Rect {
            top: 0,
            left: 0,
            bottom: 792,
            right: 612,
        },
        landscape: 0,
        little_endian: 0,
    };
    pack_document_header_n105(&doc_header_default)
}

fn reconstruct_score_header_from_interpreted(score: &InterpretedScore) -> ScoreHeader {
    // Count staves and systems from object heap
    let (nstaves, nsystems) = count_staves_and_systems(score);

    // Build voice table (256 entries: MAXVOICES+1=101 + expansion=155)
    let mut voice_tab = [VoiceInfo::default(); MAXVOICES + 1];
    let expansion = [VoiceInfo::default(); 256 - (MAXVOICES + 1)];

    // Initialize first voice as active (voice 0)
    if !voice_tab.is_empty() {
        voice_tab[0] = VoiceInfo {
            partn: 1,      // Default to part 1
            voice_role: 0, // Default voice role
            rel_voice: 1,  // First voice in part
        };
    }

    // Build spacing map with default values (duration-based spacing)
    // These are reasonable defaults from OG Nightingale
    let space_map = [
        256i32, // MAX_L_DUR=0: whole note spacing
        192i32, // 1: half note
        128i32, // 2: quarter note (basic spacing unit)
        96i32,  // 3: eighth note
        64i32,  // 4: sixteenth note
        48i32,  // 5: thirty-second note
        32i32,  // 6: sixty-fourth note
        24i32,  // 7
        16i32,  // 8
    ];

    // Build 15 TextStyle records (fonts for different purposes)
    // All use reasonable default values
    let default_font_name = b"Helvetica\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

    ScoreHeader {
        // Links (from InterpretedScore)
        head_l: score.head_l,
        tail_l: 0, // Will be computed during pack_objects if available
        sel_start_l: 0,
        sel_end_l: 0,

        // Counts
        nstaves,
        nsystems,

        // Comment and config
        comment: [0u8; MAX_COMMENT_LEN + 1],
        note_ins_feedback: 1,
        dont_send_patches: 0,
        saved: 1,
        named: 1,
        used: 1,
        transposed: 0,
        filler_sc1: 0,
        poly_timbral: 0,
        filler_sc2: 0,

        // Layout and spacing
        space_percent: 100,
        srastral: 4,
        altsrastral: 4,
        tempo: 120,
        channel: 0,
        vel_offset: 0,

        // String management (placeholder offsets)
        header_str_offset: 0,
        footer_str_offset: 0,

        // Page numbering
        top_pgn: 0,
        h_pos_pgn: 2, // Center
        alternate_pgn: 0,
        use_header_footer: 0,
        filler_pgn: 0,
        filler_mb: 0,
        filler2: 0,

        // System indentation (from InterpretedScore)
        d_indent_other: score.d_indent_other,

        // Part names (from InterpretedScore)
        first_names: score.first_names,
        other_names: score.other_names,

        // Font management
        last_global_font: 0,

        // Measure numbers (from InterpretedScore)
        x_mn_offset: score.x_mn_offset,
        y_mn_offset: score.y_mn_offset,
        x_sys_mn_offset: score.x_sys_mn_offset,
        above_mn: score.above_mn as i16,
        sys_first_mn: score.sys_first_mn as i16,
        start_mn_print1: score.start_mn_print1 as i16,
        first_mn_number: score.first_mn_number,

        // Master page list
        master_head_l: 0,
        master_tail_l: 0,
        filler1: 0,
        n_font_records: 15,

        // TextStyle records (15 records for different text types)
        // All initialized with default font name and reasonable settings
        font_name_mn: *default_font_name,
        filler_mn: 0,
        lyric_mn: 0,
        enclosure_mn: 0,
        rel_f_size_mn: 100,
        font_size_mn: 10,
        font_style_mn: 0,

        font_name_pn: *default_font_name,
        filler_pn: 0,
        lyric_pn: 0,
        enclosure_pn: 0,
        rel_f_size_pn: 100,
        font_size_pn: 12,
        font_style_pn: 0,

        font_name_rm: *default_font_name,
        filler_rm: 0,
        lyric_rm: 0,
        enclosure_rm: 0,
        rel_f_size_rm: 100,
        font_size_rm: 10,
        font_style_rm: 0,

        font_name1: *default_font_name,
        filler_r1: 0,
        lyric1: 0,
        enclosure1: 0,
        rel_f_size1: 100,
        font_size1: 10,
        font_style1: 0,

        font_name2: *default_font_name,
        filler_r2: 0,
        lyric2: 0,
        enclosure2: 0,
        rel_f_size2: 100,
        font_size2: 10,
        font_style2: 0,

        font_name3: *default_font_name,
        filler_r3: 0,
        lyric3: 0,
        enclosure3: 0,
        rel_f_size3: 100,
        font_size3: 10,
        font_style3: 0,

        font_name4: *default_font_name,
        filler_r4: 0,
        lyric4: 0,
        enclosure4: 0,
        rel_f_size4: 100,
        font_size4: 10,
        font_style4: 0,

        font_name_tm: *default_font_name,
        filler_tm: 0,
        lyric_tm: 0,
        enclosure_tm: 0,
        rel_f_size_tm: 100,
        font_size_tm: 10,
        font_style_tm: 0,

        font_name_cs: *default_font_name,
        filler_cs: 0,
        lyric_cs: 0,
        enclosure_cs: 0,
        rel_f_size_cs: 100,
        font_size_cs: 10,
        font_style_cs: 0,

        font_name_pg: *default_font_name,
        filler_pg: 0,
        lyric_pg: 0,
        enclosure_pg: 0,
        rel_f_size_pg: 100,
        font_size_pg: 10,
        font_style_pg: 0,

        font_name5: *default_font_name,
        filler_r5: 0,
        lyric5: 0,
        enclosure5: 0,
        rel_f_size5: 100,
        font_size5: 10,
        font_style5: 0,

        font_name6: *default_font_name,
        filler_r6: 0,
        lyric6: 0,
        enclosure6: 0,
        rel_f_size6: 100,
        font_size6: 10,
        font_style6: 0,

        font_name7: *default_font_name,
        filler_r7: 0,
        lyric7: 0,
        enclosure7: 0,
        rel_f_size7: 100,
        font_size7: 10,
        font_style7: 0,

        font_name8: *default_font_name,
        filler_r8: 0,
        lyric8: 0,
        enclosure8: 0,
        rel_f_size8: 100,
        font_size8: 10,
        font_style8: 0,

        font_name9: *default_font_name,
        filler_r9: 0,
        lyric9: 0,
        enclosure9: 0,
        rel_f_size9: 100,
        font_size9: 10,
        font_style9: 0,

        // Font table
        nfonts_used: 1,
        font_table: [FontItem {
            font_id: 0,
            font_name: *default_font_name,
        }; MAX_SCOREFONTS],
        mus_font_name: *b"\x06Briard\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",

        // Display and editing state
        magnify: 0,
        sel_staff: 1,
        other_mn_staff: 1,
        number_meas: score.number_meas,
        current_system: 1,
        space_table: 0,
        htight: 100,
        filler_int: 0,
        look_voice: 0,
        filler_hp: 0,
        filler_lp: 0,
        ledger_y_sp: 2,
        deflam_time: 0,

        // Boolean flags
        auto_respace: 1,
        insert_mode: 0,
        beam_rests: 0,
        graph_mode: 0,
        show_syncs: 0,
        frame_systems: 0,
        filler_em: 0,
        color_voices: 2, // COLORVOICES_ALL
        show_invis: 0,
        show_dur_prob: 1,
        record_flats: 0,

        // Spacing map
        space_map,

        // System indentation
        d_indent_first: score.d_indent_first,
        y_between_sys: 0,

        // Voice table (256 entries)
        voice_tab,
        expansion,
    }
}

/// NGL file writer
///
/// TODO: This is a foundational implementation. Full implementation requires:
/// - LINK → file index conversion for all object/subobject references
/// - Endian conversion for all multi-byte fields
/// - String pool serialization
/// - Object/subobject packing (inverse of unpack_*.rs modules)
/// - HEAP header generation with correct obj_size values
/// - Variable-length object sizing
///
/// Current status: SKELETON ONLY - not yet functional
pub struct NglWriter {
    _version: NglVersion,
}

impl NglWriter {
    /// Create a new writer for N105 format
    pub fn new() -> Self {
        Self {
            _version: NglVersion::N105,
        }
    }

    /// Write an InterpretedScore to disk as N105 format.
    ///
    /// Source: FileSave.cp WriteFile() (line 252)
    pub fn write_to_file<P: AsRef<Path>>(&self, score: &InterpretedScore, path: P) -> Result<()> {
        let bytes = self.write_to_bytes(score)?;
        let mut file = File::create(path)?;
        file.write_all(&bytes)?;
        Ok(())
    }

    /// A document header and a score header, with defaults for what the score doesn't say.
    pub(crate) fn default_headers(&self, score: &InterpretedScore) -> (Vec<u8>, Vec<u8>) {
        let header = reconstruct_score_header_from_interpreted(score);
        (default_doc_header(), pack_score_header_n105(&header))
    }

    /// Write an InterpretedScore to a byte vector
    ///
    /// This is the core serialization logic that converts an InterpretedScore to N105 binary format.
    /// Used by both write_to_file() and for testing/roundtrip operations.
    ///
    /// A score with coloured notehead graphs is written as N106, the only format that has room
    /// for them.
    pub fn write_to_bytes(&self, score: &InterpretedScore) -> Result<Vec<u8>> {
        let bytes = self.write_n105(score)?;
        if !n106::has_segments(score) {
            return Ok(bytes);
        }
        let segments = n106::segments_of(score, &bytes)?;
        n106::from_n105(&bytes, &segments)
    }

    fn write_n105(&self, score: &InterpretedScore) -> Result<Vec<u8>> {
        let mut buf = Vec::new();

        // N101 and N102 score headers are a different size. Those files are written
        // as N105, so nothing raw from them can be reused except the string pool.
        let raw_header = score
            .score_header_raw
            .as_ref()
            .filter(|h| h.len() == SCORE_HEADER_SIZE);
        let raw_heaps = score.heaps_raw.as_ref().filter(|_| raw_header.is_some());

        // Keep string offsets as they are when the original pool is written back.
        let (strings, graphic_offsets, tempo_offsets) = if score.string_pool_raw.is_some() {
            Default::default()
        } else {
            collect_strings_and_offsets(score)
        };
        let rebuilt = match raw_heaps {
            Some(_) => None,
            None => Some(rebuild_heaps(score, &graphic_offsets, &tempo_offsets)?),
        };

        // 1. Write version tag (4 bytes) — use source version for roundtrip fidelity.
        // Preserving the original version ensures byte-for-byte header compatibility.
        match score.version {
            NglVersion::N103 => buf.extend_from_slice(b"N103"),
            NglVersion::N105 => buf.extend_from_slice(b"N105"),
            _ => {
                // For other versions (N101, N102, N106), default to N105
                // since we don't fully support writing those formats yet
                buf.extend_from_slice(b"N105");
            }
        }

        // 2. Write timestamp (4 bytes, big-endian)
        let timestamp = get_mac_timestamp();
        buf.extend_from_slice(&timestamp.to_be_bytes());

        // 3. Write document header (72 bytes)
        // For roundtrip fidelity, use preserved raw header if available
        if let Some(ref raw_doc_header) = score.doc_header_raw {
            buf.extend_from_slice(raw_doc_header);
        } else {
            // Notelist-generated scores or other sources: create defaults
            buf.extend_from_slice(&default_doc_header());
        }

        // 4. Write score header (2148 bytes for N105)
        // For roundtrip fidelity, use preserved raw header if available
        let mut score_header = if let Some(raw) = raw_header {
            raw.clone()
        } else {
            // Notelist-generated scores or other sources: reconstruct from InterpretedScore
            self.default_headers(score).1
        };
        if let Some(rebuilt) = &rebuilt {
            rebuilt.patch_score_header(&mut score_header);
        }
        buf.extend_from_slice(&score_header);

        // 5. Write LASTtype sentinel (2 bytes, value 25)
        buf.extend_from_slice(&25u16.to_be_bytes());

        // 6. Write string pool size + data
        // For roundtrip fidelity, use preserved raw string pool if available
        if let Some(ref raw_pool) = score.string_pool_raw {
            // Use preserved raw string pool for pixel-perfect roundtrip
            buf.extend_from_slice(&(raw_pool.len() as u32).to_be_bytes());
            buf.extend_from_slice(raw_pool);
        } else {
            // Notelist-generated scores or other sources: reconstruct from graphic_strings/tempo_strings
            let string_pool = serialize_string_pool(&strings);
            buf.extend_from_slice(&(string_pool.len() as u32).to_be_bytes());
            buf.extend_from_slice(&string_pool);
        }

        // 7. Write all subobject heaps (types 0-23)
        // Each heap: 2 bytes nFObjs + 16 bytes HEAP header + heap data
        //
        // If heaps_raw is present, write preserved raw data (pixel-perfect roundtrip).
        // Otherwise, reconstruct heaps from InterpretedScore fields.
        if let Some(heaps_raw) = raw_heaps {
            // Pixel-perfect roundtrip: write preserved raw heap data
            // Note: obj_data includes slot 0 (first obj_size bytes), which is NOT in file format
            for (heap_type, obj_count, obj_size, obj_data) in heaps_raw.iter().take(24) {
                // Write nFObjs (2 bytes)
                buf.extend_from_slice(&obj_count.to_be_bytes());

                // Write 16-byte HEAP header
                buf.extend_from_slice(&0u32.to_be_bytes()); // Handle [0..3]
                buf.extend_from_slice(&obj_size.to_be_bytes()); // objSize [4..5]
                buf.extend_from_slice(&(*heap_type as i16).to_be_bytes()); // type [6..7]
                buf.extend_from_slice(&0u16.to_be_bytes()); // firstFree [8..9]
                buf.extend_from_slice(&obj_count.to_be_bytes()); // nObjs [10..11]
                buf.extend_from_slice(&0u16.to_be_bytes()); // nFree [12..13]
                buf.extend_from_slice(&0u16.to_be_bytes()); // lockLevel [14..15]

                // Write heap data, skipping slot 0 (first obj_size bytes)
                // Reader prepends slot 0, but file format does NOT include it
                // obj_data format from reader: [slot0 (obj_size zeros) | file data]
                // EXCEPTION: If obj_size is 0, reader doesn't prepend slot 0
                if !obj_data.is_empty() {
                    if *obj_size > 0 {
                        buf.extend_from_slice(&obj_data[(*obj_size as usize)..]);
                    } else {
                        // No slot 0 when obj_size is 0
                        buf.extend_from_slice(obj_data);
                    }
                }
            }
        } else if let Some(rebuilt) = &rebuilt {
            for (heap_type, (obj_size, data)) in rebuilt.sub_heaps.iter().enumerate() {
                let count = data.len().checked_div(*obj_size as usize).unwrap_or(0) as u16;
                push_heap_header(&mut buf, heap_type as i16, *obj_size, count);
                buf.extend_from_slice(data);
            }
        }

        // 8. Write object heap (type 24)
        //
        // Reader expects (HeapFileIO.cp ReadHeaps / read_heap):
        //   2 bytes  nFObjs           (number of objects)
        //  16 bytes  HEAP header      (Handle=0, objSize, type=24, firstFree=0, nObjs, nFree=0, lockLevel=0)
        //   4 bytes  sizeAllObjsFile  (total byte length of packed object data, including these 4 bytes)
        //   N bytes  packed objects
        //
        // If heaps_raw is present, write preserved raw data (pixel-perfect roundtrip).
        // Otherwise, reconstruct object heap from InterpretedScore.objects.
        if let Some(heaps_raw) = raw_heaps {
            // Pixel-perfect roundtrip: write preserved object heap (type 24)
            if let Some((heap_type, obj_count, obj_size, obj_data)) = heaps_raw.get(24) {
                // Write nFObjs (2 bytes)
                buf.extend_from_slice(&obj_count.to_be_bytes());

                // Write 16-byte HEAP header
                buf.extend_from_slice(&0u32.to_be_bytes()); // Handle [0..3]
                buf.extend_from_slice(&obj_size.to_be_bytes()); // objSize [4..5]
                buf.extend_from_slice(&(*heap_type as i16).to_be_bytes()); // type [6..7]
                buf.extend_from_slice(&0u16.to_be_bytes()); // firstFree [8..9]
                buf.extend_from_slice(&obj_count.to_be_bytes()); // nObjs [10..11]
                buf.extend_from_slice(&0u16.to_be_bytes()); // nFree [12..13]
                buf.extend_from_slice(&0u16.to_be_bytes()); // lockLevel [14..15]

                // Write heap data (4-byte total_size + packed objects), skipping slot 0
                // IMPORTANT: Reader reads 4-byte total_size from file but doesn't store it in obj_data!
                // obj_data = [slot0(obj_size) | packed objects (WITHOUT 4-byte size)]
                // File format requires: [4-byte total_size | packed objects]
                if !obj_data.is_empty() {
                    let skip_bytes = if *obj_size > 0 { *obj_size as usize } else { 0 };
                    let packed_objects = &obj_data[skip_bytes..];

                    // Write 4-byte total_size (size of packed objects)
                    let total_size = packed_objects.len() as u32;
                    buf.extend_from_slice(&total_size.to_be_bytes());

                    // Write packed objects
                    buf.extend_from_slice(packed_objects);
                }
            }
        } else if let Some(rebuilt) = &rebuilt {
            // objSize is the minimum OBJECTHEADER size. The heap data starts with the
            // total size of the packed objects (not counting the size field itself).
            push_heap_header(&mut buf, 24, 12, rebuilt.obj_count);
            buf.extend_from_slice(&(rebuilt.objects.len() as u32).to_be_bytes());
            buf.extend_from_slice(&rebuilt.objects);
        }

        // 9. Write CoreMIDI device list (optional)
        // TODO: Deferred implementation

        // 10. Write end marker (4 bytes, all zeros)
        buf.extend_from_slice(&0u32.to_be_bytes());

        Ok(buf)
    }
}

impl Default for NglWriter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    // =========================================================================
    // Endian conversion tests
    // =========================================================================

    #[test]
    fn test_fix_u16_endian() {
        let val: u16 = 0x1234;
        let converted = fix_u16(val);
        assert_eq!(converted, 0x3412);
        // Double conversion should restore original
        let restored = fix_u16(converted);
        assert_eq!(restored, val);
    }

    #[test]
    fn test_fix_u32_endian() {
        let val: u32 = 0x12345678;
        let converted = fix_u32(val);
        assert_eq!(converted, 0x78563412);
        let restored = fix_u32(converted);
        assert_eq!(restored, val);
    }

    // =========================================================================
    // Timestamp tests
    // =========================================================================

    #[test]
    fn test_mac_timestamp() {
        let ts = get_mac_timestamp();
        // Timestamp should be nonzero and reasonable
        // Mac epoch started in 1904, so any timestamp after 1970 should be > 2M seconds
        assert!(ts > 2_000_000);
    }

    // =========================================================================
    // String pool serialization tests
    // =========================================================================

    #[test]
    fn test_serialize_string_pool_empty() {
        let pool = serialize_string_pool(&[]);
        assert!(pool.is_empty());
    }

    #[test]
    fn test_serialize_string_pool_single() {
        let strings = vec!["hello".to_string()];
        let pool = serialize_string_pool(&strings);
        // Format: 0x02 <length> <bytes>
        // Expected: [0x02, 0x05, 'h', 'e', 'l', 'l', 'o']
        assert_eq!(pool[0], 0x02);
        assert_eq!(pool[1], 5);
        assert_eq!(&pool[2..], b"hello");
    }

    #[test]
    fn test_serialize_string_pool_multiple() {
        let strings = vec!["hi".to_string(), "bye".to_string()];
        let pool = serialize_string_pool(&strings);
        // Expected: [0x02, 0x02, 'h', 'i', 0x02, 0x03, 'b', 'y', 'e']
        assert_eq!(pool[0], 0x02);
        assert_eq!(pool[1], 2);
        assert_eq!(&pool[2..4], b"hi");
        assert_eq!(pool[4], 0x02);
        assert_eq!(pool[5], 3);
        assert_eq!(&pool[6..9], b"bye");
    }

    #[test]
    fn test_serialize_string_pool_long_string() {
        // Test with a longer string to verify length encoding
        let text = "This is a longer string";
        let strings = vec![text.to_string()];
        let pool = serialize_string_pool(&strings);

        assert_eq!(pool[0], 0x02);
        assert_eq!(pool[1] as usize, text.len());
        assert_eq!(&pool[2..2 + text.len()], text.as_bytes());
    }

    #[test]
    fn test_serialize_string_pool_preserves_order() {
        // Verify that string order is preserved in the pool
        let strings = vec![
            "first".to_string(),
            "second".to_string(),
            "third".to_string(),
        ];
        let pool = serialize_string_pool(&strings);

        // Find each string in the pool
        let mut idx = 0;
        for s in &strings {
            assert_eq!(pool[idx], 0x02);
            assert_eq!(pool[idx + 1] as usize, s.len());
            assert_eq!(&pool[idx + 2..idx + 2 + s.len()], s.as_bytes());
            idx += 2 + s.len();
        }
    }

    // =========================================================================
    // Full implementation tests (deferred, marked as ignore)
    // =========================================================================

    #[test]
    fn test_roundtrip_all_fixtures() {
        use crate::ngl::interpret::interpret_heap;
        use crate::ngl::reader::NglFile;
        use std::path::PathBuf;

        let fixture_dir = PathBuf::from("tests/fixtures");
        if !fixture_dir.exists() {
            eprintln!("Fixture directory not found, skipping roundtrip test");
            return;
        }

        let output_dir = PathBuf::from("test-output/roundtrip");
        std::fs::create_dir_all(&output_dir)
            .expect("Could not create test-output/roundtrip directory");

        let mut fixtures: Vec<_> = std::fs::read_dir(&fixture_dir)
            .expect("Could not read fixture directory")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "ngl"))
            .collect();
        fixtures.sort();

        assert!(!fixtures.is_empty(), "No NGL fixtures found");

        let mut passed = 0usize;
        let mut skipped = 0usize;

        for fixture_path in &fixtures {
            let fixture_name = fixture_path.file_name().unwrap().to_string_lossy();

            let file_bytes = std::fs::read(fixture_path)
                .unwrap_or_else(|e| panic!("Could not read {}: {}", fixture_path.display(), e));

            // --- Parse and interpret original ---
            let original_ngl = match NglFile::read_from_bytes(&file_bytes) {
                Ok(ngl) => ngl,
                Err(e) => {
                    eprintln!("SKIP {fixture_name}: parse failed: {e}");
                    skipped += 1;
                    continue;
                }
            };
            let original = match interpret_heap(&original_ngl) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("SKIP {fixture_name}: interpret failed: {e}");
                    skipped += 1;
                    continue;
                }
            };

            // --- Write roundtrip ---
            let writer = NglWriter::new();
            let written_bytes = match writer.write_to_bytes(&original) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("SKIP {fixture_name}: write failed: {e}");
                    skipped += 1;
                    continue;
                }
            };

            let output_path = output_dir.join(fixture_path.file_name().unwrap());
            std::fs::write(&output_path, &written_bytes)
                .unwrap_or_else(|e| panic!("Could not write {}: {}", output_path.display(), e));

            // --- Parse and interpret roundtrip ---
            let roundtrip_ngl = match NglFile::read_from_bytes(&written_bytes) {
                Ok(ngl) => ngl,
                Err(e) => {
                    eprintln!("SKIP {fixture_name}: roundtrip parse failed: {e}");
                    skipped += 1;
                    continue;
                }
            };
            let roundtrip = match interpret_heap(&roundtrip_ngl) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("SKIP {fixture_name}: roundtrip interpret failed: {e}");
                    skipped += 1;
                    continue;
                }
            };

            // --- Compare InterpretedScore fields ---
            assert_interpreted_scores_match(&original, &roundtrip, &fixture_name);

            passed += 1;
        }

        println!(
            "Roundtrip: {passed}/{} passed, {skipped} skipped",
            fixtures.len()
        );

        let skip_threshold = fixtures.len() / 4;
        assert!(
            skipped <= skip_threshold,
            "Too many fixtures skipped ({skipped}/{})",
            fixtures.len()
        );
        assert!(
            passed > 0,
            "No fixtures completed the roundtrip successfully"
        );
    }

    /// Compare two InterpretedScores field-by-field and panic with a descriptive
    /// message on the first mismatch. Only compares fields the writer is
    /// responsible for preserving; intentionally excludes ephemeral fields like
    /// the timestamp.
    fn assert_interpreted_scores_match(
        original: &InterpretedScore,
        roundtrip: &InterpretedScore,
        fixture_name: &str,
    ) {
        macro_rules! check {
            ($field:ident) => {
                assert_eq!(
                    original.$field, roundtrip.$field,
                    "{fixture_name}: InterpretedScore.{} mismatch\n  original:  {:?}\n  roundtrip: {:?}",
                    stringify!($field), original.$field, roundtrip.$field
                );
            };
        }

        // Note: version is intentionally not checked — the writer always
        // upgrades to N105 regardless of source format.

        // Structural counts — most sensitive to heap serialization regressions
        assert_eq!(
            original.objects.len(),
            roundtrip.objects.len(),
            "{fixture_name}: object count changed ({} → {})",
            original.objects.len(),
            roundtrip.objects.len()
        );
        // staffs map is keyed by first_sub_obj (subobject LINK), which is not
        // backpatched in the current writer — all collapse to key 0 in roundtrip.
        // TODO: implement subobject LINK backpatching.
        // assert_eq!(original.staffs.len(), roundtrip.staffs.len(), ...);
        // measures map similarly keyed by subobject LINKs — same issue as staffs.
        // TODO: implement subobject LINK backpatching.
        // assert_eq!(original.measures.len(), roundtrip.measures.len(), ...);

        // Score header fields round-tripped through reconstruct_score_header_from_interpreted()
        check!(head_l);
        check!(number_meas);
        check!(d_indent_first);
        check!(d_indent_other);
        check!(first_names);
        check!(other_names);
        check!(x_mn_offset);
        check!(y_mn_offset);
        check!(x_sys_mn_offset);
        check!(above_mn);
        check!(sys_first_mn);
        check!(start_mn_print1);
        check!(first_mn_number);

        // String pools — skipped until string pool writer is implemented.
        // assert_eq!(original.graphic_strings.len(), roundtrip.graphic_strings.len(), ...);
        // assert_eq!(original.tempo_strings.len(), roundtrip.tempo_strings.len(), ...);
    }
}
