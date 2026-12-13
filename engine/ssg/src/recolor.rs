//! Recolours a plain HD picture to the palette it is drawn with.
//!
//! The HD pack's plain `<stem>.png` pictures were upscaled from renders whose palette was
//! only guessed, picture by picture (and frame by frame), so their colours can be far
//! from the game's: a chimp in black, a grey door in dark blue, an animation whose
//! colours jump between frames. The original picture says which palette index each pixel
//! is, so the colour the upscale gave an index can be measured on the HD picture itself
//! (the mean over the middle of that index's pixels). Every HD pixel is then moved by
//! (real colour - measured colour), blending the moves of the four nearest original
//! pixels so edges between two colours stay smooth. The upscale's shading survives; only
//! the colours change. Pictures whose measured colours already match are left alone.

use tlc::{Image, Palette};

/// Measured colours within this distance of the real ones count as a match.
const TOLERANCE: i32 = 6;

/// Recolours `hd` (RGBA, `hw` x `hh`), an upscale of `sd`, to `pal`. True if it changed.
pub fn recolor(hd: &mut [u8], hw: usize, hh: usize, sd: &Image, pal: &Palette) -> bool {
    let (w, h) = (sd.width as usize, sd.height as usize);
    if w == 0 || h == 0 || hw < w || hh < h || hd.len() < hw * hh * 4 {
        return false;
    }
    let (sx, sy) = (hw as f32 / w as f32, hh as f32 / h as f32);
    let index = |x: i32, y: i32| -> Option<u8> {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return None;
        }
        sd.pixels[y as usize * w + x as usize]
    };
    // the colour each index came out as: the middle of its cells first, else all of them
    let mut inner = vec![[0i64; 4]; 256];
    let mut all = vec![[0i64; 4]; 256];
    for y in 0..hh {
        let v = (y as f32 + 0.5) / sy;
        let (cy, fy) = (v.floor() as i32, v.fract());
        for x in 0..hw {
            let p = (y * hw + x) * 4;
            if hd[p + 3] < 128 {
                continue;
            }
            let u = (x as f32 + 0.5) / sx;
            let (cx, fx) = (u.floor() as i32, u.fract());
            let Some(i) = index(cx, cy) else { continue };
            let sums = if (0.25..=0.75).contains(&fx) && (0.25..=0.75).contains(&fy) { &mut inner } else { &mut all };
            for c in 0..3 {
                sums[i as usize][c] += hd[p + c] as i64;
            }
            sums[i as usize][3] += 1;
        }
    }
    let mut delta = [[0i32; 3]; 256];
    let mut changed = false;
    for i in 0..256 {
        let s = if inner[i][3] > 0 { inner[i] } else { all[i] };
        if s[3] == 0 {
            continue;
        }
        let real = pal.colors[i];
        for c in 0..3 {
            delta[i][c] = real[c] as i32 - (s[c] / s[3]) as i32;
            changed |= delta[i][c].abs() > TOLERANCE;
        }
    }
    if !changed {
        return false;
    }
    for y in 0..hh {
        let v = (y as f32 + 0.5) / sy - 0.5;
        let (y0, fy) = (v.floor() as i32, v - v.floor());
        for x in 0..hw {
            let p = (y * hw + x) * 4;
            if hd[p + 3] == 0 {
                continue;
            }
            let u = (x as f32 + 0.5) / sx - 0.5;
            let (x0, fx) = (u.floor() as i32, u - u.floor());
            let mut d = [0f32; 3];
            let mut wsum = 0f32;
            for (dx, dy, wt) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                let Some(i) = index(x0 + dx, y0 + dy) else { continue };
                if wt <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    d[c] += wt * delta[i as usize][c] as f32;
                }
                wsum += wt;
            }
            if wsum <= 0.0 {
                // a soft edge of the upscale beyond the original's opaque pixels
                let (cx, cy) = (((x as f32 + 0.5) / sx) as i32, ((y as f32 + 0.5) / sy) as i32);
                let near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).find_map(|(dx, dy)| index(cx + dx, cy + dy));
                let Some(i) = near else { continue };
                d = delta[i as usize].map(|c| c as f32);
                wsum = 1.0;
            }
            for c in 0..3 {
                hd[p + c] = (hd[p + c] as f32 + d[c] / wsum).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(colors: &[(u8, [u8; 3])]) -> Palette {
        let mut p = Palette { colors: [[0; 3]; 256] };
        for &(i, c) in colors {
            p.colors[i as usize] = c;
        }
        p
    }

    #[test]
    fn moves_each_index_to_its_real_colour() {
        // two indices side by side, upscaled 4x with the wrong colours and some shading
        let sd = Image { width: 2, height: 1, key: 0xffff, pixels: vec![Some(1), Some(2)] };
        let (hw, hh) = (8, 4);
        let mut hd = vec![0u8; hw * hh * 4];
        for y in 0..hh {
            for x in 0..hw {
                let base = if x < 4 { 10 } else { 200 };
                let p = (y * hw + x) * 4;
                hd[p..p + 4].copy_from_slice(&[base + (y as u8), base, base, 255]);
            }
        }
        let pal = palette(&[(1, [100, 50, 0]), (2, [0, 0, 250])]);
        assert!(recolor(&mut hd, hw, hh, &sd, &pal));
        // the middle of the left cell is the real colour, shading kept
        let p = (1 * hw + 1) * 4;
        assert!((hd[p] as i32 - 100).abs() <= 2 && hd[p + 1] == 50 && hd[p + 2] == 0);
        let p = (2 * hw + 6) * 4;
        assert!(hd[p] < 3 && hd[p + 1] < 3 && hd[p + 2] >= 248);
    }

    #[test]
    fn matching_colours_are_left_alone() {
        let sd = Image { width: 1, height: 1, key: 0xffff, pixels: vec![Some(3)] };
        let mut hd = [20, 30, 40, 255].repeat(16);
        let pal = palette(&[(3, [21, 29, 40])]);
        assert!(!recolor(&mut hd, 4, 4, &sd, &pal));
    }
}
