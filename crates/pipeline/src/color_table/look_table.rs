//! Decoding the hue/saturation/value table of a profile written as XMP (`crs:LookTable` naming a
//! `crs:Table_<id>` field), as opposed to its 3D colour table (`crs:RGBTable`, [`super::decode`]).
//!
//! The layout, worked out from the files' observable structure (no third-party code was used):
//!
//! 1. The same packing as a colour table: base-85 text ([`super::decode::base85`]), a `u32` (LE)
//!    uncompressed length, then a zlib stream of exactly that many bytes.
//! 2. Five `u32`: `0, 1`, then the hue, saturation and value divisions.
//! 3. `hue · saturation · value` entries of three `f32` (hue shift in degrees, saturation scale, value
//!    scale), value-major, hue-middle, saturation-minor: the order of a DNG profile's look table.
//! 4. One `u32`: the value axis' encoding as a DNG profile's `ProfileLookTableEncoding` has it
//!    (0 linear, 1 sRGB).
//!
//! The result is the table a DNG camera profile carries as its look table
//! ([`lightcraft_raw::profile::HsvTable`]), applied the same way (DNG chapter 6). Nothing here
//! ships table data: it is read from the user's own files at run time.

use lightcraft_color::transfer::{linear_to_srgb, srgb_to_linear};
use lightcraft_raw::profile::{HsvTable, HsvTableApply};

/// Bytes before the entries: five `u32`.
const HEADER: usize = 20;
/// Bytes after them: one `u32`.
const TAIL: usize = 4;
/// Most uncompressed bytes accepted (a 90 × 30 × 30 table is under 1 MB).
const MAX_BYTES: usize = 16 << 20;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s: [u8; 4] = b.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(s))
}

/// The hue/saturation/value table in `text` (the value of a `crs:Table_<id>` that `crs:LookTable`
/// names).
///
/// # Errors
/// When the text isn't such a table: not its encoding, damaged, of another kind, or its size not
/// what its header says.
pub fn decode(text: &str) -> Result<HsvTable, String> {
    let bytes = super::decode::base85(text)?;
    let len = u32_at(&bytes, 0).ok_or("it is too short to hold its length")? as usize;
    if len > MAX_BYTES {
        return Err(format!("its stated size ({len} bytes) is larger than any table"));
    }
    let data = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes.get(4..).unwrap_or(&[]), MAX_BYTES)
        .map_err(|e| format!("its compressed data is damaged ({:?})", e.status))?;
    if data.len() != len {
        return Err(format!("it holds {} bytes where it says {len}", data.len()));
    }
    let header: Vec<u32> = (0..5).filter_map(|i| u32_at(&data, i * 4)).collect();
    let [a, b, h, s, v] = header[..] else { return Err("it is too short to hold its header".into()) };
    if (a, b) != (0, 1) {
        return Err(format!("its header ({a}, {b}) is of a kind LightCraft doesn't know"));
    }
    let entries = (h as usize).checked_mul(s as usize).and_then(|n| n.checked_mul(v as usize)).ok_or("its size overflows")?;
    let need = entries.checked_mul(12).and_then(|n| n.checked_add(HEADER + TAIL)).ok_or("its size overflows")?;
    if data.len() != need {
        return Err(format!("it holds {} bytes where a {h} × {s} × {v} table needs {need}", data.len()));
    }
    let floats: Vec<f64> = (0..entries * 3)
        .map(|i| {
            let at = HEADER + i * 4;
            data.get(at..at + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).map_or(f64::NAN, |b| f64::from(f32::from_le_bytes(b)))
        })
        .collect();
    let encoding = u32_at(&data, HEADER + entries * 12).unwrap_or(u32::MAX);
    if encoding > 1 {
        return Err(format!("its value encoding ({encoding}) is one LightCraft doesn't know"));
    }
    HsvTable::from_tags(&[u64::from(h), u64::from(s), u64::from(v)], &floats, u64::from(encoding))
        .ok_or_else(|| format!("its {h} × {s} × {v} entries are not a table LightCraft can use"))
}

/// `base` (a camera profile's own look table) and then `look` (a profile XMP's table, which builds on that
/// camera profile) as one table, so a profile that carries one look table can carry both: the profile XMP's
/// table is the same for every camera and changes the camera profile's rendering, its own look table included.
///
/// The result is sampled on a grid twice as fine as the finer of the two along each axis (hue, saturation,
/// value), in `look`'s value encoding: at each grid colour it holds what `base` and then `look` do to it,
/// and between them it interpolates as any table does.
#[must_use]
pub fn stacked(base: &HsvTable, look: &HsvTable) -> HsvTable {
    let finer = |a: usize, b: usize| if a.max(b) <= 1 { 1 } else { 2 * (a.max(b) - 1) + 1 };
    let hues = 2 * base.hue_divisions.max(look.hue_divisions);
    let sats = finer(base.sat_divisions, look.sat_divisions);
    let vals = finer(base.val_divisions, look.val_divisions);
    let srgb = look.srgb_value && vals > 1;
    // a table's value coordinate for linear value `v`, and back
    let coord = |t: &HsvTable, v: f32| if t.srgb_value { linear_to_srgb(v.clamp(0.0, 1.0)) } else { v };
    let mut data = Vec::with_capacity(hues * sats * vals);
    for vi in 0..vals {
        let vc = if vals > 1 { vi as f32 / (vals - 1) as f32 } else { 0.0 };
        let v = if srgb { srgb_to_linear(vc) } else { vc };
        for hi in 0..hues {
            let h = hi as f32 * 360.0 / hues as f32;
            for si in 0..sats {
                let s = si as f32 / (sats - 1).max(1) as f32;
                let [h1, ss1, vs1] = base.lookup(h, s, coord(base, v));
                let (s1, v1) = ((s * ss1).min(1.0), (v * vs1).min(1.0));
                let [h2, ss2, vs2] = look.lookup(h + h1, s1, coord(look, v1));
                let v2 = if look.srgb_value { srgb_to_linear((coord(look, v1) * vs2).min(1.0)) } else { (v1 * vs2).min(1.0) };
                let sat_scale = if s > 0.0 { (s1 * ss2).min(1.0) / s } else { ss1 * ss2 };
                let val_scale = match (srgb, v > 0.0) {
                    (true, true) => linear_to_srgb(v2) / vc,
                    (false, true) => v2 / v,
                    _ => vs1 * vs2,
                };
                data.push([h1 + h2, sat_scale, val_scale]);
            }
        }
    }
    HsvTable { hue_divisions: hues, sat_divisions: sats, val_divisions: vals, data, srgb_value: srgb }
}

/// Test helpers: the text of a table of our own numbers.
pub mod encode {
    /// The text of a `hue` × `sat` × `val` table whose entry at (value, hue, saturation) index is `f`,
    /// with value encoding `encoding`.
    pub fn table(dims: [u32; 3], f: impl Fn(usize, usize, usize) -> [f32; 3], encoding: u32) -> String {
        let [h, s, v] = dims;
        let mut raw = Vec::new();
        for x in [0u32, 1, h, s, v] {
            raw.extend_from_slice(&x.to_le_bytes());
        }
        for vi in 0..v as usize {
            for hi in 0..h as usize {
                for si in 0..s as usize {
                    for x in f(vi, hi, si) {
                        raw.extend_from_slice(&x.to_le_bytes());
                    }
                }
            }
        }
        raw.extend_from_slice(&encoding.to_le_bytes());
        super::super::decode::encode::packed(&raw, raw.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::encode::table;
    use super::*;
    use crate::color_table::decode::encode::packed;
    use lightcraft_raw::profile::HsvTableApply;

    /// A table that turns hues by 10° more as the value rises and halves the saturation of the most saturated.
    fn ours(v: usize, _h: usize, s: usize) -> [f32; 3] {
        [10.0 * v as f32, if s == 3 { 0.5 } else { 1.0 }, 1.0]
    }

    #[test]
    fn a_look_table_reads_as_the_table_its_entries_make() {
        let t = decode(&table([6, 4, 3], ours, 0)).unwrap();
        assert_eq!((t.hue_divisions, t.sat_divisions, t.val_divisions, t.srgb_value), (6, 4, 3, false));
        // the entries in their order: value-major, hue, saturation
        assert_eq!(t.data[(2 * 6 + 1) * 4 + 3], [20.0, 0.5, 1.0]);
        assert!(decode(&table([6, 4, 3], ours, 1)).unwrap().srgb_value);
        // a saturated red at full value turns and pales; a grey stays grey
        let red = t.apply([1.0, 0.0, 0.0]);
        assert!(red[1] > 0.2 && red[1] > red[2], "{red:?}");
        let grey = t.apply([0.5, 0.5, 0.5]);
        assert!((grey[0] - grey[1]).abs() < 1e-6 && (grey[1] - grey[2]).abs() < 1e-6, "{grey:?}");
    }

    /// A smooth table of our own numbers: hue turned with value, saturation scaled by hue and value.
    fn smooth(dims: [usize; 3], srgb: bool, k: f32) -> HsvTable {
        let [h, s, v] = dims;
        let mut data = Vec::new();
        for vi in 0..v {
            for hi in 0..h {
                for _ in 0..s {
                    let a = hi as f32 / h as f32 * std::f32::consts::TAU;
                    data.push([k * 4.0 * vi as f32 / v as f32, 1.0 + k * 0.1 * a.sin(), 1.0 - 0.05 * k * (vi as f32 / v as f32)]);
                }
            }
        }
        HsvTable { hue_divisions: h, sat_divisions: s, val_divisions: v, data, srgb_value: srgb }
    }

    #[test]
    fn two_tables_stacked_do_what_they_do_one_after_the_other() {
        let base = smooth([36, 8, 16], false, 1.0);
        let look = smooth([36, 16, 16], false, -0.7);
        let both = stacked(&base, &look);
        for (i, rgb) in
            [[0.3, 0.1, 0.05], [0.05, 0.2, 0.25], [0.6, 0.6, 0.2], [0.02, 0.03, 0.08], [0.8, 0.3, 0.5], [0.4, 0.4, 0.4]].into_iter().enumerate()
        {
            let one = both.apply(rgb);
            let two = look.apply(base.apply(rgb));
            let d = one.iter().zip(&two).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(d < 0.01, "colour {i}: {one:?} against {two:?}");
        }
        // and not what either does alone
        let c = [0.3, 0.1, 0.05];
        assert!(both.apply(c).iter().zip(&base.apply(c)).any(|(a, b)| (a - b).abs() > 1e-3));
        // a look indexed through the sRGB curve keeps its encoding
        assert!(stacked(&base, &smooth([36, 16, 16], true, 1.0)).srgb_value);
    }

    #[test]
    fn what_is_no_look_table_is_refused_with_a_reason() {
        // a colour table's text (another header)
        let rgb = crate::color_table::decode::encode::table(2, |c| c, (0, 1, 0, 0.0, 2.0));
        assert!(decode(&rgb).unwrap_err().contains("header"));
        // cut short, or longer than its header says
        let mut raw = Vec::new();
        for x in [0u32, 1, 2, 2, 1] {
            raw.extend_from_slice(&x.to_le_bytes());
        }
        raw.extend_from_slice(&[0u8; 12]);
        assert!(decode(&packed(&raw, raw.len() as u32)).unwrap_err().contains("needs"));
        raw.extend_from_slice(&[0u8; 12 * 3 + 4]);
        raw.extend_from_slice(&[0u8; 8]);
        assert!(decode(&packed(&raw, raw.len() as u32)).unwrap_err().contains("needs"));
        // an encoding not known, a broken text, and nothing
        assert!(decode(&table([2, 2, 1], |_, _, _| [0.0, 1.0, 1.0], 7)).unwrap_err().contains("encoding"));
        assert!(decode("~~~~~").is_err());
        assert!(decode("").is_err());
        // entries that aren't numbers
        assert!(decode(&table([2, 2, 1], |_, _, _| [f32::NAN, 1.0, 1.0], 0)).is_err());
    }
}
