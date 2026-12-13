//! Readers for The Learning Company's DOS resource formats, as used by
//! *Super Solvers: Gizmos & Gadgets* (1993). See the project README for the
//! reverse-engineering notes behind each format.

pub mod actor;
pub mod anim;
pub mod area;
pub mod eseq;
pub mod archive;
pub mod bmf;
pub mod codec;
pub mod font;
pub mod lpx;
pub mod palette;

pub use actor::{AnimDef, Op, Step};
pub use area::Area;
pub use eseq::Eseq;
pub use archive::{Archive, Record, ResourceId, ResourceSet};
pub use font::Font;
pub use lpx::Image;
pub use palette::{Palette, PaletteFragment};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Corrupt(&'static str),
    Missing(ResourceId),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Corrupt(m) => write!(f, "corrupt data: {m}"),
            Error::Missing(id) => write!(f, "missing resource {id}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn u16le(d: &[u8], o: usize) -> Result<u16, Error> {
    d.get(o..o + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or(Error::Corrupt("read past end"))
}

pub(crate) fn u32le(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(Error::Corrupt("read past end"))
}
