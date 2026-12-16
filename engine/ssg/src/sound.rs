//! Sound and music: BMF records played through a port of the game's AdLib driver
//! (`tlc::bmf::Driver`) and an emulated OPL2 (`oplon`), as on a Sound Blaster.
//!
//! As in the original every sound shares one chip, so the driver's channel priorities
//! work as they did: music plays at priority 0, the game's sounds above it, and a channel
//! a sound takes returns to the music when the sound ends. The chip runs on the audio
//! thread (`cpal`), driven by the driver's 72.8 Hz tick. Without an audio device (tests,
//! captures) the driver still runs, on the game's clock, so sounds end when they should.
//!
//! The game loads sounds in three ways, each record id plus DS:0x5b88, which is 1 for FM
//! cards:
//! - `1cdd:012d` and `3924:0000`: an x01 group of sounds, played by index ([`Group`]);
//! - `1cdd:0024`: a piece of music, an x01 group of settings followed by the record
//!   ([`Music`]);
//! - `1cdd:01e0`: one sound.
//!
//! The current screen's group is the *scene* group (DS:0x34f4): animation and entity
//! scripts play its sounds by index (`1cdd:03c9`, priority + 0x3f).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use tlc::bmf::{init_opl, Action, Bmf, Callback, Driver, Handle, OplWrite, TICK_HZ};
use tlc::ResourceId;

use crate::assets::Assets;

/// Sample rate of WAV dumps.
const WAV_RATE: u32 = 44_100;
/// Longest release tail kept after a dumped sound's last event, in seconds.
const TAIL: f64 = 2.0;
/// OPL output is about ±4084 per operator; this keeps a few voices inside 16 bits.
const GAIN: i32 = 2;
/// `1cdd:03c9` adds this to the priority the game asks for.
const SCENE_PRIORITY: u8 = 0x3f;

struct Chip(Option<oplon::Opl2>);

impl OplWrite for Chip {
    fn write(&mut self, reg: u8, val: u8) {
        if let Some(c) = self.0.as_mut() {
            c.write_reg(reg, val);
        }
    }
}

impl Chip {
    fn sample(&mut self) -> i16 {
        let Some(c) = self.0.as_mut() else { return 0 };
        let (l, _) = c.render_frame();
        (l * GAIN).clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

/// The driver and the chip it plays on.
struct Core {
    driver: Driver,
    chip: Chip,
    /// Output samples per driver tick, and samples left until the next tick.
    per_tick: f64,
    due: f64,
    /// Ticks owed on the game's clock (no audio device).
    owed: f64,
}

impl Core {
    fn next_sample(&mut self) -> i16 {
        self.due -= 1.0;
        while self.due <= 0.0 {
            self.driver.tick(&mut self.chip);
            self.due += self.per_tick;
        }
        self.chip.sample()
    }
}

/// An audio device is open: it drives the driver.
static STREAMING: AtomicBool = AtomicBool::new(false);

/// The Options menu's "Sound and Music" off (DGROUP 0x7c): the driver runs, unheard.
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
}

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

static CORE: LazyLock<Mutex<Core>> =
    LazyLock::new(|| Mutex::new(Core { driver: Driver::new(), chip: Chip(None), per_tick: 1.0, due: 0.0, owed: 0.0 }));

fn with<R>(f: impl FnOnce(&mut Driver, &mut Chip) -> R) -> R {
    let mut core = CORE.lock().unwrap_or_else(|e| e.into_inner());
    let Core { driver, chip, .. } = &mut *core;
    f(driver, chip)
}

thread_local! {
    static LOG: Cell<bool> = const { Cell::new(false) };
    static SCENE: RefCell<Option<Group>> = const { RefCell::new(None) };
    static MENU_MUSIC: RefCell<Option<Music>> = const { RefCell::new(None) };
}

fn log(what: impl FnOnce() -> String) {
    if LOG.try_with(|l| l.get()).unwrap_or(false) {
        eprintln!("{}", what());
    }
}

/// Opens the audio device when `on` (after the window is up); otherwise the driver runs
/// silently on the game's clock.
pub fn enable(on: bool) {
    LOG.with(|l| l.set(std::env::var_os("SSG_SOUND_LOG").is_some()));
    if !on || STREAMING.load(Ordering::Relaxed) {
        return;
    }
    match open_stream() {
        Ok(stream) => {
            // the stream plays until the process ends
            std::mem::forget(stream);
            STREAMING.store(true, Ordering::Relaxed);
        }
        Err(e) => eprintln!("no sound: {e}"),
    }
}

fn open_stream() -> Result<cpal::Stream, String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let rate = config.sample_rate;
    {
        let mut core = CORE.lock().unwrap_or_else(|e| e.into_inner());
        let mut chip = Chip(Some(oplon::Opl2::new(rate)));
        init_opl(&mut chip);
        core.chip = chip;
        core.per_tick = rate as f64 / TICK_HZ;
        core.due = core.per_tick;
    }
    let channels = config.channels as usize;
    let err = |e: cpal::Error| eprintln!("sound: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| fill(data, channels, |s| s as f32 / 32768.0),
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| fill(data, channels, |s| s),
            err,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _: &cpal::OutputCallbackInfo| fill(data, channels, |s| (s as i32 + 32768) as u16),
            err,
            None,
        ),
        f => return Err(format!("sample format {f} is not supported")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn fill<T: Copy>(data: &mut [T], channels: usize, convert: impl Fn(i16) -> T) {
    let mut core = CORE.lock().unwrap_or_else(|e| e.into_inner());
    let muted = muted();
    for frame in data.chunks_mut(channels.max(1)) {
        let s = core.next_sample();
        frame.fill(convert(if muted { 0 } else { s }));
    }
}

/// Runs the driver on the game's clock when there is no audio device.
pub fn update(dt: f64) {
    if STREAMING.load(Ordering::Relaxed) {
        return;
    }
    let mut core = CORE.lock().unwrap_or_else(|e| e.into_inner());
    core.owed += dt.min(0.25) * TICK_HZ;
    while core.owed >= 1.0 {
        core.owed -= 1.0;
        let Core { driver, chip, .. } = &mut *core;
        driver.tick(chip);
    }
}

/// The FM records of an x01 group (`id + 1`), one per sub-record.
fn group_records(assets: &Assets, id: u16) -> Vec<(u8, Vec<u8>)> {
    assets
        .res
        .get(ResourceId(id + 1))
        .and_then(|r| r.group())
        .map(|subs| subs.into_iter().map(|s| (s.kind, s.data.to_vec())).collect())
        .unwrap_or_default()
}

/// The FM records of a sound group.
pub fn load_group(assets: &Assets, id: u16) -> Vec<Option<Bmf>> {
    group_records(assets, id).iter().map(|(_, d)| Bmf::parse(d).ok()).collect()
}

/// A group of sounds played by index (`1cdd:012d`, `3924:0000`).
pub struct Group {
    pub id: u16,
    handles: Vec<Option<Handle>>,
}

impl Group {
    pub fn load(assets: &Assets, id: u16) -> Self {
        let bmfs = load_group(assets, id);
        let handles = with(|d, _| bmfs.into_iter().map(|b| b.map(|b| d.load(Arc::new(b)))).collect());
        Group { id, handles }
    }

    /// One sound resource (`1cdd:01e0`): the FM record is the one after `id`.
    pub fn single(assets: &Assets, id: u16) -> Self {
        let bmf = assets.res.get(ResourceId(id + 1)).ok().and_then(|r| Bmf::parse(&r.data).ok());
        let handles = with(|d, _| vec![bmf.map(|b| d.load(Arc::new(b)))]);
        Group { id, handles }
    }

    fn handle(&self, index: usize) -> Option<Handle> {
        self.handles.get(index).copied().flatten()
    }

    /// `1bb4:10c1` through `3924:00ae` / `00cb` (the priority as given) or `1cdd:03c9`
    /// (the caller adds 0x3f).
    pub fn play(&self, index: usize, priority: u8, looping: bool) {
        log(|| format!("sound {:04x}[{index}] priority {priority}{}", self.id, if looping { " looped" } else { "" }));
        if let Some(h) = self.handle(index) {
            with(|d, c| d.play(h, 0, priority, looping, c));
        }
    }

    pub fn stop(&self, index: usize) {
        if let Some(h) = self.handle(index) {
            with(|d, c| d.stop(h, c));
        }
    }

    /// `3924:00fc`, `1cdd:0521`.
    pub fn stop_all(&self) {
        with(|d, c| self.handles.iter().flatten().for_each(|&h| d.stop(h, c)));
    }

    pub fn playing(&self, index: usize) -> bool {
        self.handle(index).is_some_and(|h| with(|d, _| d.playing(h)))
    }

    /// `3924:0124`: section 0's transpose.
    pub fn set_transpose(&self, index: usize, value: u8) {
        if let Some(h) = self.handle(index) {
            with(|d, _| d.set_transpose(h, 0, value));
        }
    }
}

impl Drop for Group {
    /// Loops stop with the screen; a sound already started plays out.
    fn drop(&mut self) {
        with(|d, c| self.handles.iter().flatten().for_each(|&h| d.release(h, c)));
    }
}

/// A piece of music (`1cdd:0024`): settings records, an empty record, then the BMF.
/// Settings start with their type: 1 a list of channels to mute (`1cdd:0423` picks the
/// n-th), 3 the priority (`1cdd:031a`, else 0), 4 a callback period (the word at +2).
pub struct Music {
    pub id: u16,
    handle: Option<Handle>,
    mutes: Vec<Vec<u8>>,
    priority: u8,
    /// The period of the type-4 record, read as the original reads it.
    pub period: Option<u16>,
}

impl Music {
    pub fn load(assets: &Assets, id: u16) -> Self {
        let recs = group_records(assets, id);
        let mut music = Music { id, handle: None, mutes: Vec::new(), priority: 0, period: None };
        let mut i = 0;
        while let Some((_, data)) = recs.get(i) {
            // a byte past the record's end is the next record's header (its kind letter)
            let next = recs.get(i + 1).map_or(0, |r| r.0);
            let at = |k: usize| data.get(k).copied().unwrap_or(if k == data.len() { next } else { 0 });
            match at(0) {
                0 => break,
                1 => music.mutes.push(data[1..].iter().copied().take_while(|&c| c != 0xff).collect()),
                3 => music.priority = at(1),
                4 => music.period = Some(at(2) as u16 | (at(3) as u16) << 8),
                _ => {}
            }
            i += 1;
        }
        if let Some(bmf) = music_record(assets, id) {
            music.handle = Some(with(|d, _| d.load(Arc::new(bmf))));
        }
        music
    }

    pub fn playing(&self) -> bool {
        self.handle.is_some_and(|h| with(|d, _| d.playing(h)))
    }

    /// `1cdd:031a`: starts the music unless it is playing.
    pub fn play(&self, looping: bool) {
        let Some(h) = self.handle else { return };
        if !self.playing() {
            log(|| format!("music {:04x}", self.id));
            with(|d, c| d.play(h, 0, self.priority, looping, c));
        }
    }

    /// `1bb4:0c0c`: driver ticks since the music's section started.
    pub fn ticks(&self) -> u16 {
        self.handle.map_or(u16::MAX, |h| with(|d, _| d.ticks(h)))
    }

    /// `1cdd:03ef`.
    pub fn stop(&self) {
        if let Some(h) = self.handle {
            with(|d, c| d.stop(h, c));
        }
    }

    /// The `n`-th mute list (1 is the first; 0 unmutes every channel).
    pub fn mute_list(&self, n: usize) -> Vec<u8> {
        n.checked_sub(1).and_then(|k| self.mutes.get(k)).cloned().unwrap_or_default()
    }

    /// `1cdd:0423`.
    pub fn layers(&self, n: usize) {
        if let Some(h) = self.handle {
            let list = self.mute_list(n);
            with(|d, c| d.mutes(h, &list, c));
        }
    }

    /// `1cdd:04ef`.
    pub fn mute(&self, ch: usize) {
        if let Some(h) = self.handle {
            with(|d, c| d.mute(h, ch, c));
        }
    }

    /// `1cdd:0508`.
    pub fn unmute(&self, ch: usize) {
        if let Some(h) = self.handle {
            with(|d, _| d.unmute(h, ch));
        }
    }

    /// `1bb4:0d26`.
    pub fn set_transpose(&self, section: u8, value: u8) {
        if let Some(h) = self.handle {
            with(|d, _| d.set_transpose(h, section, value));
        }
    }

    /// `1bb4:0be5`.
    pub fn set_callback(&self, period: u16, callback: Callback) {
        if let Some(h) = self.handle {
            with(|d, _| d.set_callback(h, period, callback));
        }
    }
}

impl Drop for Music {
    /// `1cdd:0237`.
    fn drop(&mut self) {
        if let Some(h) = self.handle {
            with(|d, c| d.unload(h, c));
        }
    }
}

/// Makes `group` the scene group (DS:0x34f4), letting go of the last one.
pub fn set_scene(group: Option<Group>) {
    // the scene can already be gone when the program ends
    let old = SCENE.try_with(|s| std::mem::replace(&mut *s.borrow_mut(), group)).ok().flatten();
    drop(old);
}

/// The scene group's id.
pub fn scene_id() -> Option<u16> {
    SCENE.try_with(|s| s.borrow().as_ref().map(|g| g.id)).ok().flatten()
}

/// `1cdd:03c9`: plays sound `index` of the scene group.
pub fn scene_play(index: usize, looping: bool, priority: u8) {
    SCENE.with(|s| {
        if let Some(g) = s.borrow().as_ref() {
            g.play(index, priority.saturating_add(SCENE_PRIORITY), looping);
        }
    });
}

/// `1cdd:0409`.
pub fn scene_stop(index: usize) {
    SCENE.with(|s| s.borrow().as_ref().map(|g| g.stop(index)));
}

/// `1cdd:056d`.
pub fn scene_playing(index: usize) -> bool {
    SCENE.with(|s| s.borrow().as_ref().is_some_and(|g| g.playing(index)))
}

/// `1cdd:0521`.
pub fn scene_stop_all() {
    SCENE.with(|s| s.borrow().as_ref().map(|g| g.stop_all()));
}

/// The title and sign-in music (x01 0x1020, DS:0x98): the sign-in screen starts it with
/// its first mute list (`2caa:1382`); it plays until a building is entered (`12e0:0820`).
pub fn menu_music(assets: &Assets) {
    MENU_MUSIC.with(|m| {
        let mut m = m.borrow_mut();
        let music = m.get_or_insert_with(|| Music::load(assets, 0x1020));
        music.play(true);
        music.layers(1);
    });
}

pub fn stop_menu_music() {
    let old = MENU_MUSIC.try_with(|m| m.borrow_mut().take()).ok().flatten();
    drop(old);
}

/// Renders `bmf` (one pass of a loop) to 16-bit mono at 44100 Hz, with the time the
/// driver keeps it playing.
pub struct Rendered {
    pub samples: Vec<i16>,
    /// Checked by the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub busy: f64,
}

pub fn render(bmf: &Bmf, transpose: Option<u8>, looping: bool) -> Rendered {
    let mut chip = Chip(Some(oplon::Opl2::new(WAV_RATE)));
    init_opl(&mut chip);
    let mut d = Driver::new();
    let h = d.load(Arc::new(bmf.clone()));
    if let Some(t) = transpose {
        d.set_transpose(h, 0, t);
    }
    d.play(h, 0, 0, false, &mut chip);
    let per_tick = WAV_RATE as f64 / TICK_HZ;
    let mut samples = Vec::new();
    let mut due = 0.0;
    let mut ticks = 0u32;
    // at most a minute of events
    while d.playing(h) && ticks < 60 * 73 {
        d.tick(&mut chip);
        ticks += 1;
        due += per_tick;
        while (samples.len() as f64) < due {
            samples.push(chip.sample());
        }
    }
    let busy = samples.len() as f64 / WAV_RATE as f64;
    if !looping {
        let end = samples.len() + (TAIL * WAV_RATE as f64) as usize;
        while samples.len() < end && chip.0.as_ref().is_some_and(|c| c.any_active()) {
            samples.push(chip.sample());
        }
    }
    Rendered { samples, busy }
}

/// 16-bit mono PCM in a WAV container.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&WAV_RATE.to_le_bytes());
    w.extend_from_slice(&(WAV_RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// The sound groups of the puzzles, by DOS module: balance, gear, simple machines and
/// jigsaw, electricity, force, magnet, energy.
pub const PUZZLE_GROUPS: [u16; 7] = [0x11c6, 0x11c8, 0x11ca, 0x11cc, 0x11ce, 0x11d0, 0x11d2];
/// The other sound groups: global, intro, sign-in, warehouse rooms, tube station.
pub const OTHER_GROUPS: [u16; 5] = [0x105b, 0x1022, 0x102f, 0x1039, 0x29];

/// The pieces of music: title, tube station, the three buildings, Morty's race movie.
pub const MUSIC: [u16; 6] = [0x1020, 0x27, 0x35f, 0x361, 0x363, 0x30ca];

/// The BMF record of a piece of music: the record after the first empty settings record.
pub fn music_record(assets: &Assets, id: u16) -> Option<Bmf> {
    let recs = group_records(assets, id);
    let end = recs.iter().position(|(_, d)| d.first() == Some(&0))?;
    recs.get(end + 1).and_then(|(_, d)| Bmf::parse(d).ok())
}

/// Writes `<group>_<index>.wav` for every puzzle and screen sound, and one pass of each
/// piece of music as `music_<id>.wav`.
pub fn dump_sounds(assets: &Assets, dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    for id in MUSIC {
        if let Some(b) = music_record(assets, id) {
            let _ = std::fs::write(dir.join(format!("music_{id:04x}.wav")), wav(&render(&b, None, true).samples));
        }
    }
    for group in PUZZLE_GROUPS.into_iter().chain(OTHER_GROUPS) {
        for (i, b) in load_group(assets, group).iter().enumerate() {
            if let Some(b) = b {
                let _ = std::fs::write(dir.join(format!("{group:04x}_{i:02}.wav")), wav(&render(b, None, false).samples));
            }
        }
    }
}

/// One puzzle's sounds (`3924`): played by index at the priority given.
pub struct Sounds {
    group: Group,
}

impl Sounds {
    pub fn new(assets: &Assets, group: u16) -> Self {
        Sounds { group: Group::load(assets, group) }
    }

    pub fn tick(&mut self, _dt: f64) {}

    /// `3924:00ae`: plays sound `index` once.
    pub fn play(&mut self, index: usize, priority: u8) {
        self.group.play(index, priority, false);
    }

    /// `3924:00cb`: plays sound `index` over and over.
    pub fn play_looped(&mut self, index: usize, priority: u8) {
        self.group.play(index, priority, true);
    }

    /// `3924:00e8`.
    pub fn stop(&mut self, index: usize) {
        self.group.stop(index);
    }

    /// `3924:00fc`.
    pub fn stop_all(&mut self) {
        self.group.stop_all();
    }

    /// `3924:0124`: section 0's transpose for later plays of `index`.
    pub fn set_transpose(&mut self, index: usize, transpose: u8) {
        self.group.set_transpose(index, transpose);
    }

    /// `3924:005b` waits for this.
    pub fn is_playing(&self, index: usize) -> bool {
        self.group.playing(index)
    }
}

/// The sounds every puzzle module plays at the same moments, by index in its group.
#[derive(Clone, Copy, Debug)]
pub struct Cues {
    /// The HINT button (priority 5).
    pub hint: usize,
    /// Leaving the puzzle without solving it (priority 5).
    pub exit: usize,
    /// The first of four fanfares; `38e2:0299` plays one at random when the puzzle is
    /// solved.
    pub fanfare: usize,
    /// `38e2:03bf`: four times, each after the last has ended, while 100 points at a time
    /// go on the score.
    pub score: usize,
}

/// A puzzle's sounds and the cues they share.
pub struct PuzzleSounds {
    pub sounds: Sounds,
    cues: Cues,
    score_left: u8,
    rng: crate::anim::Rng,
}

impl PuzzleSounds {
    pub fn new(assets: &Assets, group: u16, cues: Cues) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() | 1);
        PuzzleSounds { sounds: Sounds::new(assets, group), cues, score_left: 0, rng: crate::anim::Rng::new(seed) }
    }

    pub fn tick(&mut self, dt: f64) {
        self.sounds.tick(dt);
        if self.score_left > 0 && !self.sounds.is_playing(self.cues.score) {
            self.score_left -= 1;
            self.sounds.play(self.cues.score, 5);
        }
    }

    pub fn play(&mut self, index: usize, priority: u8) {
        self.sounds.play(index, priority);
    }

    pub fn hint(&mut self) {
        self.sounds.play(self.cues.hint, 5);
    }

    pub fn leave(&mut self) {
        self.sounds.play(self.cues.exit, 5);
    }

    /// `38e2:0299` passes no priority; the word the stack holds there makes it 0.
    pub fn solved(&mut self) {
        let k = self.rng.next() as usize % 4;
        self.sounds.play(self.cues.fanfare + k, 0);
        self.score_left = 4;
    }
}

/// Which mute lists the warehouse music uses in each room, and what the tube station
/// music does. Building music: x01 0x35f + 2 * building (`1622:0085`).
pub struct WarehouseMusic {
    building: usize,
    music: Music,
    /// The tube station's music and sounds while the player is there (`2dee:1a90`).
    station: Option<Music>,
    room_group: Option<u16>,
}

/// Bytes of the exe's data segment the warehouse music reads.
pub struct MusicTables {
    /// DS:0x10e: transposes, 12 bytes per building.
    pub transposes: Vec<u8>,
    /// DS:0xa06: the callback period per building.
    pub periods: Vec<u16>,
}

impl WarehouseMusic {
    pub fn new(assets: &Assets, building: usize) -> Self {
        stop_menu_music();
        WarehouseMusic {
            building,
            music: Music::load(assets, 0x35f + 2 * building as u16),
            station: None,
            room_group: None,
        }
    }

    /// `1622:0411`: the player enters `room` (0 is the tube station), where `chimps` chimps
    /// are; `level` is the level within the building (DS:0x44).
    pub fn enter_room(&mut self, assets: &Assets, room: usize, chimps: usize, level: usize) {
        if room == 0 {
            self.music.stop();
            // 12e0:0619 frees the room sounds (1cdd:027d) before the station opens, which
            // stops them (1bb4:0d8f): the pipe's sound does not play on under the tube's
            scene_stop_all();
            self.enter_station(assets);
            return;
        }
        if self.station.take().is_some() {
            // 2dee:1a90 frees the station's sounds the same way when the player leaves
            scene_stop_all();
        }
        if self.room_group.is_none() {
            // 12e0:0619: the room loop loads its sounds
            set_scene(Some(Group::load(assets, 0x1039)));
            self.room_group = Some(0x1039);
        }
        // 1622:03b6
        self.music.layers(room.min(4));
        self.music.mute(4);
        self.music.mute(5);
        if chimps > 0 {
            self.music.unmute(if level > 2 { 5 } else { 4 });
        }
        self.start(assets);
    }

    /// `1622:0346`: starts the building music unless it plays, with the transposes cycling
    /// at the end of every pass (`12e0:007f`).
    fn start(&self, assets: &Assets) {
        if self.music.playing() {
            return;
        }
        self.music.play(true);
        let t = music_tables(assets);
        let b = self.building;
        let first = t.transposes.get(b * 6).copied().unwrap_or(0);
        self.music.set_transpose(0, first);
        let cycle: Vec<u8> = (0..6).map(|i| t.transposes.get(b * 12 + i * 2).copied().unwrap_or(0)).collect();
        let mut i = 0;
        let period = t.periods.get(b).copied().unwrap_or(0);
        self.music.set_callback(
            period,
            Box::new(move || {
                i = (i + 1) % 6;
                vec![Action::Transpose { section: 0, value: cycle[i] }]
            }),
        );
    }

    /// `2dee:1a90`: the tube station's sounds (x01 0x29) and music (x01 0x27, first mute
    /// list; the second after two passes of `12e0:00bd`, whose period never comes).
    fn enter_station(&mut self, assets: &Assets) {
        set_scene(Some(Group::load(assets, 0x29)));
        self.room_group = None;
        let music = Music::load(assets, 0x27);
        music.layers(1);
        music.play(true);
        if let Some(period) = music.period {
            let second = music.mute_list(2);
            let mut passes = 0;
            music.set_callback(
                period,
                Box::new(move || {
                    passes += 1;
                    if passes == 2 {
                        vec![Action::Mutes(second.clone())]
                    } else {
                        vec![]
                    }
                }),
            );
        }
        self.station = Some(music);
        scene_play(10, false, 5);
    }

    /// Leaving the tube station for the race: its music stops.
    pub fn leave_station(&mut self) {
        self.station = None;
    }

    /// `1cdd:0423` on the tube station's music: list 3 while its terminal is open, else 1.
    pub fn station_layers(&self, n: usize) {
        if let Some(m) = &self.station {
            m.layers(n);
        }
    }

    /// `12e0:09aa`: going into a puzzle stops the music.
    pub fn pause(&self) {
        self.music.stop();
    }
}

impl Drop for WarehouseMusic {
    fn drop(&mut self) {
        if self.room_group.is_some() || self.station.is_some() {
            set_scene(None);
        }
    }
}

/// The warehouse music tables from the exe.
pub fn music_tables(assets: &Assets) -> MusicTables {
    let byte = |o: u16| assets.exe.ds_word(o).map(|w| w as u8);
    MusicTables {
        transposes: (0..36u16).map_while(|i| byte(0x10e + i)).collect(),
        periods: (0..3u16).map_while(|i| assets.exe.ds_word(0xa06 + 2 * i)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets() -> Option<Assets> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        Assets::open(&dir, None).ok()
    }

    #[test]
    fn every_puzzle_sound_renders() {
        let Some(a) = assets() else { return };
        for group in PUZZLE_GROUPS {
            let bmfs = load_group(&a, group);
            assert!(!bmfs.is_empty(), "group {group:04x}");
            for (i, b) in bmfs.iter().enumerate() {
                let b = b.as_ref().unwrap_or_else(|| panic!("{group:04x}[{i}] does not parse"));
                let r = render(b, None, false);
                assert!(r.busy > 0.0 && r.busy < 10.0, "{group:04x}[{i}] lasts {}", r.busy);
                let peak = r.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                assert!(peak > 300, "{group:04x}[{i}] is silent ({peak})");
            }
        }
    }

    #[test]
    fn music_settings_parse() {
        let Some(a) = assets() else { return };
        let station = Music::load(&a, 0x27);
        assert!(station.handle.is_some());
        assert_eq!(station.mute_list(1), vec![5, 7, 8]);
        assert_eq!(station.mute_list(2), vec![5]);
        // the word the original reads runs into the next record's header
        assert_eq!(station.period, Some(0x4905));
        for b in 0..3u16 {
            let m = Music::load(&a, 0x35f + 2 * b);
            assert!(m.handle.is_some() && m.mutes.len() >= 3, "building {b}");
        }
        for id in MUSIC {
            let b = music_record(&a, id).unwrap_or_else(|| panic!("music {id:04x}"));
            let r = render(&b, None, true);
            let peak = r.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(r.busy > 5.0 && peak > 1000, "music {id:04x}: {} s, peak {peak}", r.busy);
        }
        let t = music_tables(&a);
        assert_eq!(t.periods, vec![1260, 3555, 2119]);
        assert_eq!(&t.transposes[..12], &[0, 0, 0, 0, 2, 0, 2, 0, 1, 0, 1, 0]);
    }
}
