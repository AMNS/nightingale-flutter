//! The writer must preserve content when it rebuilds heaps from the score model,
//! which is what happens for every edited score (`heaps_raw` is cleared).
use nightingale_core::ngl::interpret::{InterpretedScore, ObjData};
use nightingale_core::ngl::writer::NglWriter;
use nightingale_core::ngl::{interpret_heap, NglFile};
use nightingale_core::obj_types::N105_OBJ_SIZES;
use std::collections::BTreeMap;

fn subs<T: std::fmt::Debug>(m: &std::collections::HashMap<u16, Vec<T>>, k: u16) -> String {
    let s = format!("{:?}", m.get(&k));
    // `next` is a heap slot number: it may change, the content may not.
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(i) = rest.find("next: ") {
        out.push_str(&rest[..i]);
        rest = rest[i + 6..].trim_start_matches(|c: char| c.is_ascii_digit());
    }
    // Unused bits of ASLUR; not written.
    (out + rest).replace("filler: true", "filler: false")
}

fn dump(s: &InterpretedScore) -> Vec<(i8, String)> {
    s.walk()
        .take(s.objects.len() + 1)
        .map(|o| {
            let k = o.header.first_sub_obj;
            let body = match &o.data {
                ObjData::Sync(d) => format!("{} {}", d.time_stamp, subs(&s.notes, k)),
                ObjData::GrSync(_) => subs(&s.grnotes, k),
                ObjData::Staff(_) => subs(&s.staffs, k),
                ObjData::Measure(_) => subs(&s.measures, k),
                ObjData::Clef(_) => subs(&s.clefs, k),
                ObjData::KeySig(_) => subs(&s.keysigs, k),
                ObjData::TimeSig(_) => subs(&s.timesigs, k),
                ObjData::BeamSet(_) => subs(&s.notebeams, k),
                ObjData::Connect(_) => subs(&s.connects, k),
                ObjData::Dynamic(_) => subs(&s.dynamics, k),
                ObjData::Slur(_) => subs(&s.slurs, k),
                ObjData::Tuplet(_) => subs(&s.tuplets, k),
                ObjData::Ottava(_) => subs(&s.ottavas, k),
                ObjData::Graphic(_) => format!("{:?}", s.graphic_strings.get(&k)),
                ObjData::Tempo(_) => format!("{:?}", s.tempo_strings.get(&o.index)),
                _ => String::new(),
            };
            (o.header.obj_type, body)
        })
        .collect()
}

#[test]
fn rebuilt_heaps_preserve_content() {
    let mut files: Vec<_> = std::fs::read_dir("tests/fixtures")
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| ["ngl", "ng1", "ng2"].iter().any(|x| e == *x))
        })
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let mut refused = 0;
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let mut score =
            interpret_heap(&NglFile::read_from_bytes(&std::fs::read(f).unwrap()).unwrap()).unwrap();
        score.heaps_raw = None;
        let before = dump(&score);
        let bytes = match NglWriter::new().write_to_bytes(&score) {
            Ok(b) => b,
            // N101 and N102 dynamics have an older layout the reader cannot decode, so
            // writing must fail rather than drop them.
            Err(_) if ["ng1", "ng2"].iter().any(|x| name.ends_with(x)) => {
                refused += 1;
                continue;
            }
            Err(e) => {
                failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        let after = match NglFile::read_from_bytes(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|n| interpret_heap(&n).map_err(|e| e.to_string()))
        {
            Ok(s) => dump(&s),
            Err(e) => {
                failures.push(format!("{name}: unreadable: {e}"));
                continue;
            }
        };
        let mut by_type: BTreeMap<i8, (usize, usize)> = BTreeMap::new();
        for (i, b) in before.iter().enumerate() {
            let e = by_type.entry(b.0).or_default();
            e.1 += 1;
            if after.get(i) != Some(b) {
                e.0 += 1;
            }
        }
        let bad: Vec<_> = by_type
            .iter()
            .filter(|(_, v)| v.0 > 0)
            .map(|(t, v)| format!("type {t}: {}/{} differ", v.0, v.1))
            .collect();
        if before.len() != after.len() || !bad.is_empty() {
            failures.push(format!(
                "{name}: objects {}->{}; {}",
                before.len(),
                after.len(),
                bad.join(", ")
            ));
        }
    }
    assert!(files.len() > refused);
    assert!(
        failures.is_empty(),
        "{} of {} files damaged:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
}

/// Bits of a subobject byte that carry data. The rest is mac68k padding, which OG
/// writes as whatever was in memory.
fn subobj_mask(heap: usize, at: usize) -> u8 {
    match (heap, at) {
        (0, 62..) => 0,                        // obsolete FreeMIDI destination
        (2, 29) => 0,                          // ANOTE fillerN
        (6, 13 | 49) => 0,                     // ASTAFF
        (6, 31..=43) if at % 2 == 1 => 0,      // its KSITEMs
        (7, 19..=31 | 33) if at % 2 == 1 => 0, // AMEASURE KSITEMs, pad
        (9, 7..=23) if at % 2 == 1 => 0,       // AKEYSIG KSITEMs, pad
        (11, 5) => 0xF0,                       // ANOTEBEAM filler
        (12, 2) => 0xFE,                       // ACONNECT
        (12, 5) => 0,
        (17, 2) => 0xF8, // ASLUR filler
        (17, 3) => 0,
        _ => 0xFF,
    }
}

/// The same for objects. Also masks links that are not data in a file: OG
/// recomputes page, system, staff and measure links when it reads one.
fn object_mask(obj_type: u8, at: usize) -> u8 {
    match (obj_type, at) {
        (_, 0..=5) => 0xFF,
        (_, 11) => 0xFC, // ohdrFiller1
        (0 | 1 | 2 | 4..=7 | 12, 23) => 0,
        (8..=10, 23) => 0x80, // inMeasure:1
        (4, 24..=27) | (5, 24..=29 | 40..=43) | (6, 24..=29) | (7, 24..=31) => 0,
        (13, 24) => 0x01,
        (13 | 21, 25) => 0,
        (15, 27 | 42 | 43) => 0, // pad; lastObj is only set for GRDraw
        (15, 32 | 33) => 0,      // half of a handle: the thickness is in the other half
        (22, 29) => 0,
        _ => 0xFF,
    }
}

/// OG writes heaps in list order, and so do we, so rebuilding an unedited N103 or
/// N105 file must give back its original heaps.
#[test]
fn rebuilt_heaps_match_the_original_bytes() {
    let mut report = std::collections::BTreeSet::new();
    let mut n_files = 0;
    for e in std::fs::read_dir("tests/fixtures").unwrap() {
        let f = e.unwrap().path();
        if f.extension().is_none_or(|e| e != "ngl") {
            continue;
        }
        n_files += 1;
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let original = NglFile::read_from_bytes(&std::fs::read(&f).unwrap()).unwrap();
        let mut score = interpret_heap(&original).unwrap();
        score.heaps_raw = None;
        let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
        let rebuilt = NglFile::read_from_bytes(&bytes).unwrap();

        for t in 0..24 {
            let (a, b) = (&original.heaps[t], &rebuilt.heaps[t]);
            if a.obj_count != b.obj_count || a.obj_data.len() != b.obj_data.len() {
                report.insert(format!(
                    "{name} heap {t}: {} subobjects of {} bytes became {} of {}",
                    a.obj_count, a.obj_size, b.obj_count, b.obj_size
                ));
                continue;
            }
            for (i, (x, y)) in a.obj_data.iter().zip(&b.obj_data).enumerate() {
                let at = i % a.obj_size as usize;
                if (x ^ y) & subobj_mask(t, at) != 0 {
                    report.insert(format!("{name} heap {t} byte {at}"));
                }
            }
        }

        let a = &original.heaps[24];
        let b = &rebuilt.heaps[24];
        let (a_data, b_data) = (
            &a.obj_data[a.obj_size as usize..],
            &b.obj_data[b.obj_size as usize..],
        );
        if a.obj_count != b.obj_count || a_data.len() != b_data.len() {
            report.insert(format!("{name}: object heap changed size"));
            continue;
        }
        let mut pos = 0;
        while pos < a_data.len() {
            let t = a_data[pos + 10];
            let size = N105_OBJ_SIZES[t as usize] as usize;
            for at in 0..size {
                if (a_data[pos + at] ^ b_data[pos + at]) & object_mask(t, at) != 0 {
                    report.insert(format!("{name} object type {t} byte {at}"));
                }
            }
            pos += size;
        }
    }
    assert!(n_files > 0);
    let lines: Vec<_> = report.into_iter().collect();
    assert!(lines.is_empty(), "\n{}", lines.join("\n"));
}
