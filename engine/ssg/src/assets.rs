//! Asset access: original game data plus an optional HD override pack.
//!
//! The HD pack is a folder of PNGs named like the extraction pipeline output:
//! `<resid>.png` for a top-level picture, `<resid>_<nn>.png` for picture nn inside a group.
//! An HD image replaces the original one at the same logical (320x200-space) size.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use macroquad::prelude::*;
use tlc::{palette, Image, Palette, PaletteFragment, ResourceId, ResourceSet};

/// A drawable picture: texture plus its size in original 320x200 pixels.
#[derive(Clone)]
pub struct Sprite {
    pub texture: Texture2D,
    pub logical: Vec2,
    #[allow(dead_code)] // used by upcoming debug overlays
    pub hd: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PicRef {
    pub id: ResourceId,
    pub sub: Option<u16>,
}

impl PicRef {
    pub fn top(id: u16) -> Self {
        PicRef { id: ResourceId(id), sub: None }
    }
    fn file_stem(&self) -> String {
        match self.sub {
            None => format!("{}", self.id),
            Some(s) => format!("{}_{:02}", self.id, s),
        }
    }
}

pub struct Assets {
    pub res: ResourceSet,
    pub base_palette: Palette,
    hd_dir: Option<PathBuf>,
    pub use_hd: bool,
    cache: HashMap<(PicRef, bool, u64), Sprite>,
}

fn palette_key(p: &Palette) -> u64 {
    // FNV-1a over the colours: cache original textures per palette
    p.colors.iter().flatten().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

impl Assets {
    pub fn open(game_dir: &Path, hd_dir: Option<PathBuf>) -> Result<Self, String> {
        let res = ResourceSet::open_dir(game_dir, "gizmo").map_err(|e| format!("{}: {e}", game_dir.display()))?;
        let exe = std::fs::read(game_dir.join("ssg.exe"))
            .or_else(|_| std::fs::read(game_dir.join("SSG.EXE")))
            .map_err(|e| format!("ssg.exe: {e}"))?;
        let base_palette = palette::ssg_exe_default(&exe).map_err(|e| e.to_string())?;
        let hd_dir = hd_dir.filter(|d| d.is_dir());
        Ok(Assets { res, base_palette, use_hd: hd_dir.is_some(), hd_dir, cache: HashMap::new() })
    }

    pub fn has_hd(&self) -> bool {
        self.hd_dir.is_some()
    }

    /// Palette = power-on palette with the given fragment resources applied in order.
    pub fn palette(&self, fragments: &[u16]) -> Palette {
        let mut p = self.base_palette.clone();
        for &f in fragments {
            if let Ok(rec) = self.res.get(ResourceId(f)) {
                if let Ok(frag) = PaletteFragment::parse(&rec.data) {
                    p.apply(&frag);
                }
            }
        }
        p
    }

    fn decode(&self, pic: PicRef) -> Option<Image> {
        let rec = self.res.get(pic.id).ok()?;
        let data = match pic.sub {
            None => rec.data,
            Some(s) => rec.group().ok()?.into_iter().nth(s as usize)?.data,
        };
        Image::parse(&data).ok()
    }

    pub fn sprite(&mut self, pic: PicRef, pal: &Palette) -> Option<Sprite> {
        let key = (pic, self.use_hd, if self.use_hd { 0 } else { palette_key(pal) });
        if let Some(s) = self.cache.get(&key) {
            return Some(s.clone());
        }
        let img = self.decode(pic)?;
        let logical = vec2(img.width as f32, img.height as f32);
        let mut sprite = None;
        if self.use_hd {
            if let Some(dir) = &self.hd_dir {
                if let Ok(bytes) = std::fs::read(dir.join(format!("{}.png", pic.file_stem()))) {
                    let t = Texture2D::from_file_with_format(&bytes, Some(ImageFormat::Png));
                    t.set_filter(FilterMode::Linear);
                    sprite = Some(Sprite { texture: t, logical, hd: true });
                }
            }
        }
        let sprite = sprite.unwrap_or_else(|| {
            let t = Texture2D::from_rgba8(img.width, img.height, &img.to_rgba(pal));
            t.set_filter(FilterMode::Nearest);
            Sprite { texture: t, logical, hd: false }
        });
        self.cache.insert(key, sprite.clone());
        Some(sprite)
    }
}
