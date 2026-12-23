//! Rebuild the file heaps from the score model.
//!
//! Follows OG `WriteObjHeap` / `WriteSubHeaps` (HeapFileIO.cp): objects are
//! numbered 1, 2, 3... in list order, the main list first and then the Master
//! Page list, and each subobject heap is written in the same object order.
//! Links in the score model are only valid in memory, so every link that goes
//! into the file is translated here. Objects no longer in either list (deleted
//! ones) are not written.

use super::error::{NglError, Result};
use super::interpret::{InterpretedObject, InterpretedScore, ObjData};
use super::pack_objects::{pack_object_n105, LinkMap};
use super::pack_subobjects::*;
use super::reader::NglVersion;
use crate::basic_types::{Link, NILINK};
use crate::defs::{GRSYNC_TYPE, HEADER_TYPE, MODNR_TYPE, SYNC_TYPE, TAIL_TYPE};
use crate::obj_types::ANote;
use std::collections::{HashMap, HashSet};

/// Offsets of `masterHeadL` and `masterTailL` in the N103/N105 score header.
const MASTER_HEAD_OFFSET: usize = 304;
const MASTER_TAIL_OFFSET: usize = 306;

/// PARTINFO size in N103 files. N105 added two bytes at the end.
const PARTINFO_SIZE_N103: u16 = 344;

/// Subobject size in bytes for each object type (N105), 0 if it has none.
const SUBOBJ_SIZE: [u16; 24] = [
    346, 0, 30, 6, 0, 0, 50, 40, 10, 24, 12, 6, 12, 14, 6, 6, 4, 42, 4, 30, 0, 0, 0, 6,
];

/// Heaps in file form, plus the header links that go with them.
pub(super) struct RebuiltHeaps {
    /// Types 0-23: (subobject size, packed subobjects).
    pub sub_heaps: Vec<(u16, Vec<u8>)>,
    pub obj_count: u16,
    pub objects: Vec<u8>,
    links: LinkMap,
    head: Link,
    tail: Link,
    master_head: Link,
    master_tail: Link,
}

impl RebuiltHeaps {
    /// Point the score header's links at the renumbered objects.
    pub fn patch_score_header(&self, header: &mut [u8]) {
        let link_at = |h: &[u8], at: usize| u16::from_be_bytes([h[at], h[at + 1]]);
        let sel_start = self.links.convert(link_at(header, 4));
        let sel_end = self.links.convert(link_at(header, 6));
        // As in OG, "no selection" is an insertion point at the tail.
        let (sel_start, sel_end) = if sel_start == NILINK || sel_end == NILINK {
            (self.tail, self.tail)
        } else {
            (sel_start, sel_end)
        };
        for (at, link) in [
            (0, self.head),
            (2, self.tail),
            (4, sel_start),
            (6, sel_end),
            (MASTER_HEAD_OFFSET, self.master_head),
            (MASTER_TAIL_OFFSET, self.master_tail),
        ] {
            header[at..at + 2].copy_from_slice(&link.to_be_bytes());
        }
    }
}

/// Head of the Master Page list: the other HEADER object. As when OG reads a
/// file (`HeapFixObjLinks`), the score header's `masterHeadL` is not used, since
/// files can hold a stale value there.
fn master_head_l(score: &InterpretedScore, head_l: Link) -> Link {
    score
        .objects
        .iter()
        .find(|o| o.header.obj_type as u8 == HEADER_TYPE && o.index != head_l)
        .map_or(NILINK, |o| o.index)
}

/// Objects from `head` rightwards. Fails on a broken or circular list, since
/// writing one would produce a file nothing can open.
fn list_from<'a>(
    score: &'a InterpretedScore,
    head: Link,
    seen: &mut HashSet<Link>,
) -> Result<Vec<&'a InterpretedObject>> {
    let mut list = Vec::new();
    let mut cur = head;
    while cur != NILINK {
        let obj = score
            .get(cur)
            .ok_or_else(|| NglError::HeapError(format!("object list has a dead link {cur}")))?;
        if !seen.insert(cur) {
            return Err(NglError::HeapError(format!(
                "object list is circular at link {cur}"
            )));
        }
        list.push(obj);
        // Files can hold a stale right link in the tail; OG resets it when reading.
        if obj.header.obj_type as u8 == TAIL_TYPE {
            break;
        }
        cur = obj.header.right;
    }
    Ok(list)
}

struct SubHeaps {
    size: [u16; 24],
    data: Vec<Vec<u8>>,
    count: [u32; 24],
}

impl SubHeaps {
    /// Append one object's subobjects to its heap as a chain, returning the
    /// link of the first. The first two bytes of every subobject are `next`.
    fn push(&mut self, heap: usize, packed: Vec<Vec<u8>>) -> Result<Link> {
        if packed.is_empty() {
            return Ok(NILINK);
        }
        let first = self.count[heap] + 1;
        let last = self.count[heap] + packed.len() as u32;
        if last > u16::MAX as u32 {
            return Err(NglError::HeapError(format!("heap {heap} is too large")));
        }
        for (i, mut p) in packed.into_iter().enumerate() {
            p.truncate(self.size[heap] as usize);
            debug_assert_eq!(p.len(), self.size[heap] as usize);
            let this = first + i as u32;
            let next = if this == last {
                NILINK
            } else {
                this as Link + 1
            };
            p[0..2].copy_from_slice(&next.to_be_bytes());
            self.data[heap].extend_from_slice(&p);
        }
        self.count[heap] = last;
        Ok(first as Link)
    }
}

/// Rebuild all heaps. `graphic_offsets` and `tempo_offsets` give new string pool
/// offsets, and must be empty when the original string pool is being kept.
pub(super) fn rebuild_heaps(
    score: &InterpretedScore,
    graphic_offsets: &HashMap<Link, i32>,
    tempo_offsets: &HashMap<Link, (i32, i32)>,
) -> Result<RebuiltHeaps> {
    let mut seen = HashSet::new();
    let head_l = if score.head_l != NILINK {
        score.head_l
    } else {
        score.objects.first().map_or(NILINK, |o| o.index)
    };
    let master_head = master_head_l(score, head_l);
    let main = list_from(score, head_l, &mut seen)?;
    let master = list_from(score, master_head, &mut seen)?;

    let mut links = LinkMap::new();
    for obj in main.iter().chain(&master) {
        links.register(obj.index);
    }

    // The subobject packers translate `next` through a map; `SubHeaps::push`
    // sets it instead, so they get an empty one.
    let no_map = SubobjLinkMap::new();
    let mut size = SUBOBJ_SIZE;
    if score.version == NglVersion::N103 {
        size[HEADER_TYPE as usize] = PARTINFO_SIZE_N103;
    }
    let mut subs = SubHeaps {
        size,
        data: vec![Vec::new(); 24],
        count: [0; 24],
    };
    let mut objects = Vec::new();

    for (i, obj) in main.iter().chain(&master).enumerate() {
        let key = obj.header.first_sub_obj;
        let obj_type = obj.header.obj_type as u8;

        macro_rules! pack {
            ($map:ident, $f:expr) => {
                score
                    .$map
                    .get(&key)
                    .map_or_else(Vec::new, |v| v.iter().map($f).collect())
            };
        }
        let mut pack_notes = |notes: Option<&Vec<ANote>>| -> Result<Vec<Vec<u8>>> {
            let mut out = Vec::new();
            for note in notes.into_iter().flatten() {
                let mut note = note.clone();
                if note.first_mod != NILINK {
                    let mods = score.modnrs.get(&note.first_mod);
                    let mods = mods.into_iter().flatten().map(pack_amodnr_n105).collect();
                    note.first_mod = subs.push(MODNR_TYPE as usize, mods)?;
                }
                out.push(pack_anote_n105(&note, &no_map));
            }
            Ok(out)
        };

        let packed: Vec<Vec<u8>> = match &obj.data {
            _ if obj_type == HEADER_TYPE => {
                let parts = if i < main.len() || score.master_part_infos.is_empty() {
                    &score.part_infos
                } else {
                    &score.master_part_infos
                };
                parts.iter().map(pack_partinfo).collect()
            }
            _ if obj_type == SYNC_TYPE => pack_notes(score.notes.get(&key))?,
            _ if obj_type == GRSYNC_TYPE => pack_notes(score.grnotes.get(&key))?,
            ObjData::RptEnd(_) => pack!(rptend_subs, |s| pack_arptend_n105(s, &no_map)),
            ObjData::Staff(_) => pack!(staffs, |s| pack_astaff_n105(s, &no_map)),
            ObjData::Measure(_) => pack!(measures, |s| pack_ameasure_n105(s, &no_map)),
            ObjData::Clef(_) => pack!(clefs, |s| pack_aclef_n105(s, &no_map)),
            ObjData::KeySig(_) => pack!(keysigs, |s| pack_akeysig_n105(s, &no_map)),
            ObjData::TimeSig(_) => pack!(timesigs, |s| pack_atimesig_n105(s, &no_map)),
            ObjData::Connect(_) => pack!(connects, pack_aconnect_n105),
            ObjData::Dynamic(_) => pack!(dynamics, |s| pack_adynamic_n105(s, &no_map)),
            ObjData::Slur(_) => pack!(slurs, pack_aslur_n105),
            ObjData::PsMeas(_) => pack!(psmeas_subs, |s| pack_apsmeas_n105(s, &no_map)),
            ObjData::BeamSet(_) => pack!(notebeams, |s| {
                let mut s = s.clone();
                s.bp_sync = links.convert(s.bp_sync);
                pack_anotebeam_n105(&s)
            }),
            ObjData::Ottava(_) => pack!(ottavas, |s| {
                let mut s = s.clone();
                s.op_sync = links.convert(s.op_sync);
                pack_anoteottava_n105(&s)
            }),
            ObjData::Tuplet(_) => pack!(tuplets, |s| {
                let mut s = s.clone();
                s.tp_sync = links.convert(s.tp_sync);
                pack_anotetuple_n105(&s)
            }),
            ObjData::Graphic(_) => pack!(graphics, |s| {
                let mut s = s.clone();
                if let Some(&offset) = graphic_offsets.get(&key) {
                    s.str_offset = offset;
                }
                pack_agraphic_n105(&s)
            }),
            _ => Vec::new(),
        };

        let has_subs = SUBOBJ_SIZE[obj_type as usize] > 0;
        if has_subs && packed.is_empty() && obj.header.n_entries > 0 {
            return Err(NglError::HeapError(format!(
                "object {} (type {obj_type}) has lost its subobjects",
                obj.index
            )));
        }

        let n_entries = if has_subs {
            packed.len() as u8
        } else {
            obj.header.n_entries
        };
        let first_sub = subs.push(obj_type as usize, packed)?;
        let mut bytes = pack_object_n105(obj, &links, tempo_offsets);
        bytes[4..6].copy_from_slice(&first_sub.to_be_bytes());
        bytes[22] = n_entries;
        objects.extend_from_slice(&bytes);
    }

    let end = |list: &[&InterpretedObject]| list.last().map_or(NILINK, |o| links.convert(o.index));
    Ok(RebuiltHeaps {
        obj_count: (main.len() + master.len()) as u16,
        head: links.convert(head_l),
        tail: end(&main),
        master_head: links.convert(master_head),
        master_tail: end(&master),
        objects,
        sub_heaps: size.into_iter().zip(subs.data).collect(),
        links,
    })
}
