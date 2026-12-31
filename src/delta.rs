//! V2 delta packing. The first three bytes hold twelve 2-bit relative
//! widths in Y/U/V order. The last two hold direction, two width bases
//! and the high bits of the three initial predictors (3/4/4 bits).

use crate::chunk::{COMPACTED_SIZE, UNCOMPRESSED_SIZE};
use heapless::Vec;

pub const FLAG: u8 = 0x80;
const HEADER: usize = 5;
const PLANES: [(usize, usize); 3] = [(0, 8), (64, 4), (80, 4)];

/// First samples use the midpoint of the bin selected by the seed.
/// All later samples use a neighbor, including across group boundaries.
#[inline]
fn predict(plane: &[u8], i: usize, stride: usize, above: bool, seed: u8) -> u8 {
    if i == 0 {
        seed
    } else if i >= stride && (above || i.is_multiple_of(stride)) {
        plane[i - stride]
    } else {
        plane[i - 1]
    }
}

#[inline]
fn seeds(control: u8, uv: u8) -> [u8; 3] {
    [
        ((control >> 5) << 3) | 4,
        (uv & 15) << 2 | 2,
        (uv >> 4) << 2 | 2,
    ]
}

pub fn try_improve(src: &[u8; UNCOMPRESSED_SIZE], best: &mut Vec<u8, 128>) -> bool {
    let mut improved = false;
    for above in [false, true] {
        if best.len() <= HEADER {
            break;
        }
        if let Some(candidate) = pack(src, above, best.len()) {
            best.clear();
            best.extend_from_slice(&candidate).unwrap();
            improved = true;
        }
    }
    improved
}

fn pack(
    src: &[u8; UNCOMPRESSED_SIZE],
    above: bool,
    limit: usize,
) -> Option<Vec<u8, COMPACTED_SIZE>> {
    let control = ((src[0] >> 3) << 5) | above as u8;
    let uv = (src[64] >> 2) | ((src[80] >> 2) << 4);
    let mut codes = [0u8; UNCOMPRESSED_SIZE];
    for ((base, stride), seed) in PLANES.into_iter().zip(seeds(control, uv)) {
        let plane = &src[base..base + stride * stride];
        for (i, &sample) in plane.iter().enumerate() {
            let d = sample as i8 - predict(plane, i, stride, above, seed) as i8;
            codes[base + i] = ((d << 1) ^ (d >> 7)) as u8;
        }
    }

    let mut widths = [0u8; 12];
    for (group, width) in codes.chunks_exact(8).zip(&mut widths) {
        let max = group.iter().copied().max().unwrap();
        *width = (8 - max.leading_zeros() as u8).min(6);
    }

    // Raising narrow groups to max_width - 3 makes every offset fit in
    // two bits. Y has its own base, and U and V share the other one.
    let min_width = |w: &[u8]| w.iter().copied().max().unwrap().saturating_sub(3);
    let y_base = min_width(&widths[..8]);
    let uv_base = min_width(&widths[8..]);
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 0, control | (y_base << 1) | (uv_base << 3), uv])
        .ok()?;
    for (g, needed) in widths.into_iter().enumerate() {
        let base = if g < 8 { y_base } else { uv_base };
        let width = needed.max(base);
        out[g / 4] |= (width - base) << (2 * (g % 4));
        let width = width as usize;
        if out.len() + width >= limit {
            return None;
        }
        let values = if width == 6 { src } else { &codes };
        let mut bits = 0u64;
        for (j, &value) in values[g * 8..g * 8 + 8].iter().enumerate() {
            bits |= (value as u64) << (width * j);
        }
        out.extend_from_slice(&bits.to_le_bytes()[..width]).ok()?;
    }
    Some(out)
}

pub fn unpack(mut src: &[u8], out: &mut Vec<u8, UNCOMPRESSED_SIZE>) -> Option<()> {
    if !(HEADER..COMPACTED_SIZE).contains(&src.len()) {
        return None;
    }
    let mut widths = u32::from_le_bytes([src[0], src[1], src[2], 0]);
    let control = src[3];
    let above = control & 1 != 0;
    let initial = seeds(control, src[4]);
    src = &src[HEADER..];
    out.clear();
    for ((base, stride), seed) in PLANES.into_iter().zip(initial) {
        let width_base = if base == 0 {
            (control >> 1) & 3
        } else {
            (control >> 3) & 3
        };
        for start in (0..stride * stride).step_by(8) {
            let width = width_base as usize + (widths & 3) as usize;
            widths >>= 2;
            let mut bytes = [0; 8];
            bytes[..width].copy_from_slice(src.get(..width)?);
            src = &src[width..];
            let mut bits = u64::from_le_bytes(bytes);
            for i in start..start + 8 {
                let code = (bits & ((1 << width) - 1)) as u8;
                bits >>= width;
                let value = if width == 6 {
                    code
                } else {
                    let d = (code >> 1) as i8 ^ -((code & 1) as i8);
                    let v = predict(&out[base..], i, stride, above, seed) as i8 + d;
                    if !(0..64).contains(&v) {
                        return None;
                    }
                    v as u8
                };
                out.push(value).ok()?;
            }
        }
    }
    src.is_empty().then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(src: &[u8; 96], above: bool) -> Vec<u8, COMPACTED_SIZE> {
        let bytes = pack(src, above, COMPACTED_SIZE).unwrap();
        let mut out = Vec::new();
        unpack(&bytes, &mut out).unwrap();
        assert_eq!(out.as_slice(), src);
        bytes
    }

    #[test]
    fn documented_chunk() {
        // Y prediction starts at 20. The first deltas are -1, +1, -1.
        let mut src = [19; 96];
        src[1] = 20;
        src[64..].fill(34);
        assert_eq!(
            round_trip(&src, false).as_slice(),
            [2, 0, 0, 0x40, 0x88, 0x19, 0]
        );
    }

    #[test]
    fn zero_width_and_seed_bins() {
        let mut src = [60; 96];
        src[64..80].fill(2);
        src[80..].fill(62);
        assert_eq!(round_trip(&src, true).as_slice(), [0, 0, 0, 0xe1, 0xf0]);
        for first in 0..64 {
            src.fill(first);
            round_trip(&src, false);
            round_trip(&src, true);
        }
    }

    #[test]
    fn every_width_in_both_directions() {
        for above in [false, true] {
            for (width, step) in [0, -1, 1, 2, 4, 8, 16].into_iter().enumerate() {
                let mut src = [20; 96];
                src[64..].fill(34);
                for (base, stride) in PLANES {
                    let next = (src[base] as i8 + step) as u8;
                    src[base + 1..base + stride * stride].fill(next);
                }
                let bytes = round_trip(&src, above);
                assert_eq!(bytes[3] & 1, above as u8);
                assert_eq!((bytes[0] & 3) + ((bytes[3] >> 1) & 3), width as u8);
                assert_eq!((bytes[2] & 3) + ((bytes[3] >> 3) & 3), width as u8);
            }
        }
    }

    #[test]
    fn independent_bases_raise_narrow_groups() {
        let mut src = [20; 96];
        src[64..].fill(34);
        src[1] = 36; // Y width 6 raises the other seven groups to 3.
        src[81] = 38; // V width 4 raises both U groups and the last V group to 1.
        let bytes = round_trip(&src, false);
        assert_eq!(&bytes[..5], &[3, 0, 0x30, 0x4e, 0x88]);
        assert_eq!(bytes.len(), 5 + 6 + 7 * 3 + 4 + 3);
        assert!(pack(&src, false, bytes.len()).is_none());
    }

    #[test]
    fn incompressible_block_keeps_compaction() {
        let mut src = [0; 96];
        for (base, stride) in PLANES {
            for i in 0..stride * stride {
                src[base + i] = if (i + i / stride) % 2 == 0 { 0 } else { 63 };
            }
        }
        let mut best = Vec::new();
        crate::chunk::compact(&src, &mut best);
        assert!(!try_improve(&src, &mut best));
        assert_eq!(best.len(), COMPACTED_SIZE);
    }
}
