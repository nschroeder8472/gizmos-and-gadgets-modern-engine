//! LZ77 + canonical Huffman codec used by TLC MR archives (ssg.exe seg 0xB48:0x2AA).
//!
//! Payload: u32 LE decompressed size (top two bits are flags), then an MSB-first bitstream:
//! * 1 bit: window flag. window_bits = 12 + bit; distance symbols = 1 << (window_bits - 6)
//! * 16 bits: ignored
//! * 286 literal/length code lengths: 1 presence bit, then 4 bits (length - 1)
//! * 1 bit: explicit distance lengths (4 bits each) or the built-in table
//! * symbols until the output is full. 0..255 are literals; 285 adds the next 8 bits;
//!   >= 256 is a match with length sym-253 and distance ((dist_sym << 6) | 6 bits) + 1.

use crate::Error;

const NUM_LITLEN: usize = 0x11E;

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize, // in bits
}

impl<'a> BitReader<'a> {
    fn bit(&mut self) -> u32 {
        let byte = self.data.get(self.pos >> 3).copied().unwrap_or(0);
        let b = (byte >> (7 - (self.pos & 7))) & 1;
        self.pos += 1;
        b as u32
    }
    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| (v << 1) | self.bit())
    }
}

/// Canonical Huffman decoder (shorter codes first, ties by symbol order, bit 0 first).
struct Huffman {
    counts: [u16; 17],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0u16; 17];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut symbols = Vec::new();
        for len in 1..=16u8 {
            for (s, &l) in lengths.iter().enumerate() {
                if l == len {
                    symbols.push(s as u16);
                }
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, br: &mut BitReader) -> Result<u16, Error> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..=16 {
            code |= br.bit() as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                return Ok(self.symbols[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(Error::Corrupt("invalid Huffman code"))
    }
}

/// Built-in distance code length tables (DGROUP:0x13D0), one per window size.
fn default_dist_lengths(window_bits: u32, count: usize) -> Vec<u8> {
    let words: &[u16] = if window_bits == 12 {
        &[2, 1, 2, 4, 7, 17, 34]
    } else {
        &[2, 1, 1, 3, 6, 13, 31, 78]
    };
    let w = |i: usize| words.get(i).copied().unwrap_or(0) as usize;
    let mut cur = w(0) as u8;
    let mut idx = 1;
    (0..count)
        .map(|sym| {
            while w(idx) == sym && idx < words.len() {
                cur += 1;
                idx += 1;
            }
            cur
        })
        .collect()
}

pub fn decompress(payload: &[u8]) -> Result<Vec<u8>, Error> {
    if payload.len() < 4 {
        return Err(Error::Corrupt("short compressed payload"));
    }
    let size = (u32::from_le_bytes(payload[0..4].try_into().unwrap()) & 0x3FFF_FFFF) as usize;
    let mut br = BitReader { data: &payload[4..], pos: 0 };
    let window_bits = 12 + br.bit();
    let ndist = 1usize << (window_bits - 6);
    br.bits(16);
    let lit_lengths: Vec<u8> = (0..NUM_LITLEN)
        .map(|_| if br.bit() == 1 { br.bits(4) as u8 + 1 } else { 0 })
        .collect();
    let dist_lengths: Vec<u8> = if br.bit() == 1 {
        (0..ndist).map(|_| br.bits(4) as u8).collect()
    } else {
        default_dist_lengths(window_bits, ndist)
    };
    let lit = Huffman::new(&lit_lengths);
    let dist = Huffman::new(&dist_lengths);

    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let mut sym = lit.decode(&mut br)? as usize;
        if sym == 0x11D {
            sym += br.bits(8) as usize;
        }
        if sym < 0x100 {
            out.push(sym as u8);
            continue;
        }
        let length = sym - 0x100 + 3;
        let d = ((dist.decode(&mut br)? as usize) << 6 | br.bits(6) as usize) + 1;
        if d > out.len() {
            return Err(Error::Corrupt("match distance before start"));
        }
        let src = out.len() - d;
        for i in 0..length {
            let b = out[src + i];
            out.push(b);
        }
    }
    out.truncate(size);
    Ok(out)
}
