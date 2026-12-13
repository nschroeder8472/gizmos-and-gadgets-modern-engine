//! "RunSkipDump" delta frames (as in Deluxe Paint .ANM), applied to an 8-bit canvas.
//!
//! * `n` (1..=0x7F): copy n bytes
//! * `00 n v`: n copies of v
//! * `0x81..=0xFF`: skip (op & 0x7F)
//! * `80 w16`: 0 = end; bit 15 clear = skip w; bit 14 set = run (w & 0x3FFF) of next byte;
//!   otherwise copy (w & 0x3FFF) bytes

use crate::{u16le, Error};

pub fn apply_delta(canvas: &mut [u8], d: &[u8]) -> Result<(), Error> {
    let (mut p, mut pos) = (0usize, 0usize);
    let short = || Error::Corrupt("truncated delta frame");
    let put = |canvas: &mut [u8], pos: usize, src: &[u8]| -> Result<(), Error> {
        canvas
            .get_mut(pos..pos + src.len())
            .ok_or(Error::Corrupt("delta frame overruns canvas"))?
            .copy_from_slice(src);
        Ok(())
    };
    while p < d.len() {
        let op = d[p];
        p += 1;
        match op {
            1..=0x7F => {
                let n = op as usize;
                put(canvas, pos, d.get(p..p + n).ok_or_else(short)?)?;
                p += n;
                pos += n;
            }
            0 => {
                let (n, v) = (*d.get(p).ok_or_else(short)? as usize, *d.get(p + 1).ok_or_else(short)?);
                p += 2;
                put(canvas, pos, &vec![v; n])?;
                pos += n;
            }
            0x81..=0xFF => pos += (op & 0x7F) as usize,
            0x80 => {
                let w = u16le(d, p)? as usize;
                p += 2;
                if w == 0 {
                    break;
                } else if w & 0x8000 == 0 {
                    pos += w;
                } else if w & 0x4000 != 0 {
                    let n = w & 0x3FFF;
                    let v = *d.get(p).ok_or_else(short)?;
                    p += 1;
                    put(canvas, pos, &vec![v; n])?;
                    pos += n;
                } else {
                    let n = w & 0x3FFF;
                    put(canvas, pos, d.get(p..p + n).ok_or_else(short)?)?;
                    p += n;
                    pos += n;
                }
            }
        }
    }
    Ok(())
}
