//! vis_contents on the wire.
//!
//! Stock dd.exe 516 sends a holder's visual contents in s2c `0x00d8` (Fugue
//! `proto/dec_s2c_00d8_cellrefresh.cpp`, checked against the stock captures in Fugue's
//! `tests/data/visanim-world`, `zas-world` and `dragout-world`):
//!
//! ```text
//! [count u16] then count records, each [tag u8] and
//!   tag 1, a turf:        [x u16][y u16][z u16][appid u32][n u16]   (0-based cell)
//!   tag 2 obj / 3 mob:    [ref u32][n u16]                          (record id in that table)
//! then n x [type u8][value u32]: type 1 a turf (value = flat cell index
//! x + y*maxx + z*maxx*maxy), 2 an obj record, 3 a mob record.
//! ```
//!
//! A turf record whose vis_contents is empty carries appid `0xffff` (the client keeps
//! the turf's appearance); otherwise it carries the turf's appearance. The obj/mob
//! table records (`0x0008`/`0x0007` array 9) carry the same item list per record.

use super::bytes::Writer;

/// The wire type of one vis_contents entry.
pub const VIS_TURF: u8 = 1;
pub const VIS_OBJ: u8 = 2;
pub const VIS_MOB: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisItem {
    pub kind: u8,
    pub value: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VisRecord {
    /// A turf holder at a 0-based cell.
    Turf { x: u16, y: u16, z: u16, appid: u32, items: Vec<VisItem> },
    /// An obj (`VIS_OBJ`) or mob (`VIS_MOB`) record holder.
    Atom { kind: u8, reference: u32, items: Vec<VisItem> },
}

pub(super) fn put_items(w: &mut Writer, items: &[VisItem]) {
    w.u16le(items.len().min(usize::from(u16::MAX)) as u16);
    for item in items.iter().take(usize::from(u16::MAX)) {
        w.u8(item.kind).u32le(item.value);
    }
}

/// `0x00d8` bodies for `records`, at most 65535 records each.
pub fn cell_refresh_bodies(records: &[VisRecord]) -> Vec<Vec<u8>> {
    records
        .chunks(usize::from(u16::MAX))
        .map(|chunk| {
            let mut w = Writer::new();
            w.u16le(chunk.len() as u16);
            for record in chunk {
                match record {
                    VisRecord::Turf { x, y, z, appid, items } => {
                        w.u8(VIS_TURF).u16le(*x).u16le(*y).u16le(*z).u32le(*appid);
                        put_items(&mut w, items);
                    }
                    VisRecord::Atom { kind, reference, items } => {
                        w.u8(*kind).u32le(*reference);
                        put_items(&mut w, items);
                    }
                }
            }
            w.into_vec()
        })
        .collect()
}

/// The turf record for a turf holder: appid `0xffff` when it holds nothing.
pub fn turf_record(x: u16, y: u16, z: u16, turf_appid: u32, items: Vec<VisItem>) -> VisRecord {
    let appid = if items.is_empty() { 0xffff } else { turf_appid };
    VisRecord::Turf { x, y, z, appid, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn obj(value: u32) -> VisItem {
        VisItem { kind: VIS_OBJ, value }
    }

    #[test]
    fn turf_records_match_the_visanim_capture() {
        // visanim-world phase 1: six turfs, each holding nullspace obj records.
        let records = vec![
            turf_record(6, 2, 0, 8, vec![obj(3)]),
            turf_record(3, 4, 0, 8, vec![obj(0)]),
            turf_record(5, 4, 0, 8, vec![obj(1)]),
            turf_record(7, 4, 0, 8, vec![obj(4), obj(5)]),
            turf_record(4, 5, 0, 8, vec![obj(2)]),
            turf_record(7, 5, 0, 8, vec![obj(5), obj(4)]),
        ];
        let expected = hex(concat!(
            "0600",
            "010600020000000800000001000203000000",
            "010300040000000800000001000200000000",
            "010500040000000800000001000201000000",
            "01070004000000080000000200020400000002050000",
            "00",
            "010400050000000800000001000202000000",
            "01070005000000080000000200020500000002040000",
            "00",
        ));
        assert_eq!(cell_refresh_bodies(&records), vec![expected]);
    }

    #[test]
    fn an_emptied_turf_sends_no_appearance() {
        // zas-world: a turf whose vis_contents was emptied.
        let body = cell_refresh_bodies(&[turf_record(3, 4, 0, 4, Vec::new())]);
        assert_eq!(body, vec![hex("010001030004000000ffff00000000")]);
    }

    #[test]
    fn an_obj_holder_with_turfs_matches_the_dragout_capture() {
        // dragout-world: a screen obj (record 1) showing a 5x5 block of turfs.
        let items: Vec<VisItem> = (0..5u32)
            .flat_map(|row| (0..5u32).map(move |col| VisItem { kind: VIS_TURF, value: 1189 + row * 40 + col }))
            .collect();
        let body = cell_refresh_bodies(&[VisRecord::Atom { kind: VIS_OBJ, reference: 1, items }]);
        let expected = hex(concat!(
            "01000201000000190001a504000001a604000001a704000001a804000001a904000001cd04000001ce04",
            "000001cf04000001d004000001d104000001f504000001f604000001f704000001f804000001f9040000",
            "011d050000011e050000011f0500000120050000012105000001450500000146050000014705000001",
            "480500000149050000",
        ));
        assert_eq!(body, vec![expected]);
    }
}
