//! MR archives: `MR<n>\x1a`, a u32 offset table, then records `u8 type, u8 compressed, payload`.
//! Record i starts at `offs[i] + 4`. The engine names resources `(archive << 12) | index`.

use std::collections::HashMap;
use std::path::Path;

use crate::{codec, u16le, u32le, Error};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResourceId(pub u16);

impl ResourceId {
    pub fn archive(self) -> u16 {
        self.0 >> 12
    }
    pub fn index(self) -> u16 {
        self.0 & 0xFFF
    }
}

impl std::fmt::Display for ResourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04x}", self.0)
    }
}

/// One decoded record: type tag and (decompressed) payload.
#[derive(Clone, Debug)]
pub struct Record {
    pub kind: u8,
    pub data: Vec<u8>,
}

impl Record {
    /// Sub-records of a group record (type 0x01): u16 offset table, each entry `type, 0, payload`.
    pub fn group(&self) -> Result<Vec<Record>, Error> {
        if self.kind != 0x01 {
            return Err(Error::Corrupt("not a group record"));
        }
        let d = &self.data;
        let first = u16le(d, 0)? as usize;
        let mut offs: Vec<usize> = (0..first / 2).map(|i| u16le(d, i * 2).map(|v| v as usize)).collect::<Result<_, _>>()?;
        if *offs.last().unwrap_or(&0) != d.len() {
            offs.push(d.len());
        }
        offs.windows(2)
            .map(|w| {
                let rec = d.get(w[0]..w[1]).ok_or(Error::Corrupt("group offset out of range"))?;
                Ok(Record { kind: *rec.first().unwrap_or(&0), data: rec.get(2..).unwrap_or(&[]).to_vec() })
            })
            .collect()
    }
}

pub struct Archive {
    pub number: u16,
    raw: Vec<u8>,
    offsets: Vec<usize>,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let raw = std::fs::read(path)?;
        if raw.len() < 8 || &raw[0..2] != b"MR" || raw[3] != 0x1A {
            return Err(Error::Corrupt("not an MR archive"));
        }
        let number = (raw[2] as char).to_digit(10).ok_or(Error::Corrupt("bad archive number"))? as u16;
        let first = u32le(&raw, 4)? as usize;
        let n = (first - 4) / 4;
        let offsets = (0..n).map(|i| u32le(&raw, 4 + i * 4).map(|v| v as usize)).collect::<Result<_, _>>()?;
        Ok(Archive { number, raw, offsets })
    }

    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    pub fn record(&self, index: usize) -> Result<Record, Error> {
        let start = *self.offsets.get(index).ok_or(Error::Corrupt("index out of range"))? + 4;
        let end = self.offsets.get(index + 1).map(|o| o + 4).unwrap_or(self.raw.len());
        let rec = self.raw.get(start..end).ok_or(Error::Corrupt("record out of range"))?;
        if rec.len() < 2 {
            return Ok(Record { kind: 0, data: Vec::new() });
        }
        let data = if rec[1] != 0 { codec::decompress(&rec[2..])? } else { rec[2..].to_vec() };
        Ok(Record { kind: rec[0], data })
    }
}

/// All archives of a game, addressed by resource id.
pub struct ResourceSet {
    archives: HashMap<u16, Archive>,
}

impl ResourceSet {
    /// Opens every `<prefix>00N.dat` (N = 0..=9) found in `dir`, matching case-insensitively.
    pub fn open_dir(dir: &Path, prefix: &str) -> Result<Self, Error> {
        let mut archives = HashMap::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            if name.starts_with(prefix) && name.ends_with(".dat") {
                if let Ok(a) = Archive::open(&path) {
                    archives.insert(a.number, a);
                }
            }
        }
        if archives.is_empty() {
            return Err(Error::Corrupt("no MR archives found"));
        }
        Ok(ResourceSet { archives })
    }

    pub fn get(&self, id: ResourceId) -> Result<Record, Error> {
        self.archives
            .get(&id.archive())
            .ok_or(Error::Missing(id))?
            .record(id.index() as usize)
    }

    pub fn ids(&self) -> Vec<ResourceId> {
        let mut v: Vec<ResourceId> = self
            .archives
            .values()
            .flat_map(|a| (0..a.len() as u16).map(move |i| ResourceId(a.number << 12 | i)))
            .collect();
        v.sort();
        v
    }
}

impl Record {
    /// Indices of the drawable sub-records of a group, as the sprite loader (`15df:023b`)
    /// numbers them: palette fragments (`P` without a picture) are skipped and a sub-record whose payload
    /// starts with a zero byte ends the list.
    pub fn frame_indices(subs: &[Record]) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, r) in subs.iter().enumerate() {
            if r.data.first().copied().unwrap_or(0) == 0 {
                break;
            }
            // `P` sub-records are palette fragments, except in groups whose pictures are
            // stored under that kind (the force puzzle's balls, plunger and inclines)
            if r.kind != b'P' || r.data.starts_with(b"LPX\x1a") {
                out.push(i);
            }
        }
        out
    }
}
