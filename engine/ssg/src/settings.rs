//! The engine's own settings, kept next to `players.dat` in `settings.txt` (one `key=value`
//! per line) so they survive between runs. The original game had no such file; it is kept
//! apart from `players.dat`, which stays in the original layout.

use std::path::{Path, PathBuf};

use crate::present::Mode;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The picture mode (the H key).
    pub picture: Mode,
    /// Sharp mode's softness, 0-1 (the [ and ] keys).
    pub softness: f32,
    /// The window fills the screen (F11 or Alt+Enter).
    pub fullscreen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { picture: Mode::Sharp, softness: 0.3, fullscreen: false }
    }
}

impl Settings {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("settings.txt")
    }

    /// Reads the settings; a missing file, unknown key or bad value keeps the default.
    pub fn load(dir: &Path) -> Settings {
        std::fs::read_to_string(Self::path(dir)).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "picture" => s.picture = Mode::parse(value).unwrap_or(s.picture),
                "softness" => s.softness = value.parse::<f32>().map(|v| v.clamp(0.0, 1.0)).unwrap_or(s.softness),
                "fullscreen" => s.fullscreen = matches!(value, "1" | "true" | "yes"),
                _ => {}
            }
        }
        s
    }

    pub fn text(&self) -> String {
        format!("picture={}\nsoftness={:.1}\nfullscreen={}\n", self.picture.name().to_ascii_lowercase(), self.softness, self.fullscreen as u8)
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(Self::path(dir), self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings { picture: Mode::Smooth, softness: 0.3, fullscreen: true };
        assert_eq!(Settings::parse(&s.text()), s);
    }

    #[test]
    fn bad_lines_keep_defaults() {
        let s = Settings::parse("picture=blurry\nsoftness=7\nnoise\n");
        assert_eq!(s, Settings { picture: Mode::Sharp, softness: 1.0, fullscreen: false });
    }
}
