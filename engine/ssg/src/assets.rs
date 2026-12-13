//! Asset access: original game data plus an optional HD override pack.
//!
//! The HD pack is a folder of PNGs named like the extraction pipeline output:
//! `<resid>.png` for a top-level picture, `<resid>_<nn>.png` for picture nn inside a group.
//! An HD image replaces the original one at the same logical (320x200-space) size.
//!
//! Many pictures are shown with more than one palette (the city at night and by day, sprites
//! whose colours come from the scene). A palette-specific variant `<stem>@<hash>.png` is
//! preferred over the plain `<stem>.png`; `hash` is [`palette_hash`] as 16 hex digits.
//! With a palette log enabled the engine records every (picture, palette) pair it draws,
//! so the pipeline can produce exactly those variants. A plain `<stem>.png` was upscaled
//! with a guessed palette, so it is recoloured to the real one when drawn (see
//! [`crate::recolor`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{palette, AnimDef, Image, Palette, PaletteFragment, Record, ResourceId, ResourceSet};

use crate::exe::Exe;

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
    pub fn sub(id: u16, sub: u16) -> Self {
        PicRef { id: ResourceId(id), sub: Some(sub) }
    }
    pub fn file_stem(&self) -> String {
        match self.sub {
            None => format!("{}", self.id),
            Some(s) => format!("{}_{:02}", self.id, s),
        }
    }
}

pub struct Assets {
    pub res: ResourceSet,
    pub exe: Exe,
    pub base_palette: Palette,
    hd_dir: Option<PathBuf>,
    pub use_hd: bool,
    /// Draws the key colour of unpacked pictures as transparent, as the sprite blitter
    /// does for the tube station's parts.
    pub keyed: bool,
    cache: HashMap<(PicRef, bool, bool, u64), Sprite>,
    anims: HashMap<ResourceId, Option<Rc<AnimDef>>>,
    frames: HashMap<ResourceId, Rc<Vec<usize>>>,
    /// Picture stem -> palettes it was drawn with (by hash).
    pub palette_log: Option<HashMap<String, HashMap<u64, Palette>>>,
    /// Set while a palette fade is in progress: transient palettes are not logged.
    pub log_suspended: bool,
}

/// Original-mode textures are cached per palette; palette fades create many, so the
/// cache is dropped when it grows past this.
const CACHE_LIMIT: usize = 1024;

/// FNV-1a 64 over the 768 colour bytes.
pub fn palette_hash(p: &Palette) -> u64 {
    p.colors.iter().flatten().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

impl Assets {
    pub fn open(game_dir: &Path, hd_dir: Option<PathBuf>) -> Result<Self, String> {
        let res = ResourceSet::open_dir(game_dir, "gizmo").map_err(|e| format!("{}: {e}", game_dir.display()))?;
        let exe = Exe::load(game_dir)?;
        let base_palette = palette::ssg_exe_default(&exe.raw).map_err(|e| e.to_string())?;
        let hd_dir = hd_dir.filter(|d| d.is_dir());
        Ok(Assets {
            res,
            exe,
            base_palette,
            use_hd: hd_dir.is_some(),
            keyed: false,
            hd_dir,
            cache: HashMap::new(),
            anims: HashMap::new(),
            frames: HashMap::new(),
            palette_log: None,
            log_suspended: false,
        })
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

    /// Applies the palette fragments (`P` sub-records) of a group, as its loader does.
    pub fn apply_group_palette(&self, pal: &mut Palette, group: ResourceId) {
        let Ok(subs) = self.res.get(group).and_then(|r| r.group()) else { return };
        for r in subs.iter().filter(|r| r.kind == b'P') {
            if let Ok(frag) = PaletteFragment::parse(&r.data) {
                pal.apply(&frag);
            }
        }
    }

    pub fn anim(&mut self, id: ResourceId) -> Option<Rc<AnimDef>> {
        if let Some(a) = self.anims.get(&id) {
            return a.clone();
        }
        let a = self.res.get(id).ok().and_then(|r| AnimDef::parse(&r.data).ok()).map(Rc::new);
        self.anims.insert(id, a.clone());
        a
    }

    /// Group sub-record index of each frame number of a sprite group.
    pub fn frame_indices(&mut self, group: ResourceId) -> Rc<Vec<usize>> {
        if let Some(f) = self.frames.get(&group) {
            return f.clone();
        }
        let f = Rc::new(self.res.get(group).and_then(|r| r.group()).map(|s| Record::frame_indices(&s)).unwrap_or_default());
        self.frames.insert(group, f.clone());
        f
    }

    /// Sub-records of a placement group: `I (x, y)` followed by the picture it places,
    /// until an `I` with x = -1 (`2c11:03a7`).
    pub fn placements(&self, group: u16) -> Vec<(PicRef, Vec2)> {
        let Ok(subs) = self.res.get(ResourceId(group)).and_then(|r| r.group()) else { return Vec::new() };
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < subs.len() {
            match tlc::actor::placement(&subs[i].data) {
                Ok(Some((x, y))) => out.push((PicRef::sub(group, i as u16 + 1), vec2(x as f32, y as f32))),
                _ => break,
            }
            i += 2;
        }
        out
    }

    fn decode(&self, pic: PicRef) -> Option<Image> {
        let rec = self.res.get(pic.id).ok()?;
        let data = match pic.sub {
            None => rec.data,
            Some(s) => rec.group().ok()?.into_iter().nth(s as usize)?.data,
        };
        let mut img = Image::parse(&data).ok()?;
        // Raw (version 0) pictures in groups, such as the force puzzle's balls, mark their
        // background with the key colour, as the extracted PNGs do; full-screen raw
        // backgrounds are left opaque.
        if pic.sub.is_some() && data.get(4..6) == Some(&[0, 0]) {
            let key = img.key as u8;
            for p in img.pixels.iter_mut() {
                if *p == Some(key) {
                    *p = None;
                }
            }
        }
        Some(img)
    }

    pub fn sprite(&mut self, pic: PicRef, pal: &Palette) -> Option<Sprite> {
        let hash = palette_hash(pal);
        if let Some(log) = self.palette_log.as_mut().filter(|_| !self.log_suspended) {
            log.entry(pic.file_stem()).or_default().entry(hash).or_insert_with(|| pal.clone());
        }
        let key = (pic, self.use_hd, self.keyed, hash);
        if let Some(s) = self.cache.get(&key) {
            return Some(s.clone());
        }
        let mut img = self.decode(pic)?;
        if self.keyed && img.pixels.iter().all(Option::is_some) {
            let key = img.key;
            img.pixels.iter_mut().filter(|p| p.is_some_and(|v| v as u16 == key)).for_each(|p| *p = None);
        }
        let logical = vec2(img.width as f32, img.height as f32);
        let mut sprite = None;
        if self.use_hd {
            if let Some(dir) = &self.hd_dir {
                let stem = pic.file_stem();
                let exact = dir.join(format!("{stem}@{hash:016x}.png"));
                let plain = dir.join(format!("{stem}.png"));
                let file = [(exact, true), (plain, false)].into_iter().find(|(p, _)| p.is_file());
                if let Some((bytes, exact)) = file.and_then(|(f, e)| std::fs::read(f).ok().map(|b| (b, e))) {
                    if let Ok(mut hd) = macroquad::texture::Image::from_file_with_format(&bytes, Some(ImageFormat::Png)) {
                        if !exact {
                            let (w, h) = (hd.width as usize, hd.height as usize);
                            crate::recolor::recolor(&mut hd.bytes, w, h, &img, pal);
                        }
                        let t = Texture2D::from_image(&hd);
                        t.set_filter(FilterMode::Linear);
                        sprite = Some(Sprite { texture: t, logical, hd: true });
                    }
                }
            }
        }
        let sprite = sprite.unwrap_or_else(|| {
            let t = Texture2D::from_rgba8(img.width, img.height, &img.to_rgba(pal));
            t.set_filter(FilterMode::Nearest);
            Sprite { texture: t, logical, hd: false }
        });
        if self.cache.len() >= CACHE_LIMIT {
            self.cache.clear();
        }
        self.cache.insert(key, sprite.clone());
        Some(sprite)
    }

    /// Writes the palette log as JSON: `{ "<stem>": { "<hash>": [[r,g,b] x256], ... }, ... }`.
    pub fn write_palette_log(&self, path: &Path) -> std::io::Result<()> {
        let Some(log) = &self.palette_log else { return Ok(()) };
        let mut stems: Vec<_> = log.iter().collect();
        stems.sort_by(|a, b| a.0.cmp(b.0));
        let mut out = String::from("{\n");
        for (i, (stem, pals)) in stems.iter().enumerate() {
            out += &format!("  \"{stem}\": {{");
            let mut hs: Vec<_> = pals.iter().collect();
            hs.sort_by_key(|(h, _)| **h);
            for (j, (h, p)) in hs.iter().enumerate() {
                let cols: Vec<String> = p.colors.iter().map(|c| format!("[{},{},{}]", c[0], c[1], c[2])).collect();
                out += &format!("{}\"{h:016x}\": [{}]", if j > 0 { ", " } else { "" }, cols.join(","));
            }
            out += if i + 1 < stems.len() { "},\n" } else { "}\n" };
        }
        out += "}\n";
        std::fs::write(path, out)
    }
}
