//! doomrs: the playable program.
//!
//!   doomrs -iwad PATH [-file PWAD...] [-warp E M] [-skill N] [-nomusic]
//!          [-nosfx] [-nosound] [-window] [-scale N] [other Doom options]
//!
//! Runs the engine at 35 tics per second in an X11 window, full screen
//! unless `-window` or `-scale N` asks for a window of 320N x 200N (the
//! 320x200 screen is scaled by the largest whole number that fits and
//! centred on black), maps the keyboard
//! the way doomgeneric's SDL frontend does, and plays the sound effects and
//! the music through PulseAudio. Everything is safe std-only Rust: the X11
//! and PulseAudio protocols are spoken directly over their Unix sockets.
#![forbid(unsafe_code)]

mod audio;
mod music;
mod pulse;
mod x11;

use std::collections::{HashMap, HashSet, VecDeque};
use std::os::unix::ffi::OsStringExt;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use doomrs::display::Video;
use doomrs::game::Game;
use doomrs::mainloop::{Hooks, MainLoop};
use doomrs::sounds::S_SFX;
use doomrs::trace::Fnv64;
use doomrs::wad::Wad;

use audio::{Audio, Cmd};

const SCREENWIDTH: usize = 320;
const SCREENHEIGHT: usize = 200;

/// The frontend's side of the main loop: keys in, frames out.
struct Front {
    keys: VecDeque<(bool, u8)>,
    screen: Vec<u8>,
    pal: [[u8; 3]; 256],
    fresh: bool,
}

impl Hooks for Front {
    fn get_key(&mut self) -> Option<(bool, u8)> {
        self.keys.pop_front()
    }

    fn after_ticker(&mut self, _g: &mut Game, _ml: &MainLoop) {}

    fn frame(&mut self, _framecount: i32, screen: &[u8], pal: &[[u8; 3]; 256]) {
        self.screen.clear();
        self.screen.extend_from_slice(screen);
        self.pal = *pal;
        self.fresh = true;
    }
}

/// doomgeneric_sdl.c's `convertToDoomKey`, from X keysyms. Keys the SDL
/// frontend passes through as their SDL keycodes (Tab, Backspace, F1, F12,
/// Pause) get Doom's own codes for them here, so the help screen, the
/// save-name editor and pause work.
fn doom_key(sym: u32) -> Option<u8> {
    Some(match sym {
        0xff0d | 0xff8d => 13,          // Return, KP_Enter: KEY_ENTER
        0xff1b => 27,                   // Escape
        0xff51 => 0xac,                 // Left
        0xff52 => 0xad,                 // Up
        0xff53 => 0xae,                 // Right
        0xff54 => 0xaf,                 // Down
        0xffe3 | 0xffe4 => 0xa3,        // Control: KEY_FIRE
        0x20 => 0xa2,                   // space: KEY_USE
        0xffe1 | 0xffe2 => 0x80 + 0x36, // Shift: KEY_RSHIFT
        0xffe9 | 0xffea | 0xfe03 | 0xffe7 | 0xffe8 => 0x80 + 0x38, // Alt: KEY_LALT
        0xffbe..=0xffc7 => (0x80 + 0x3b + (sym - 0xffbe)) as u8, // F1..F10
        0xffc8 => 0x80 + 0x57,          // F11
        0xffc9 => 0x80 + 0x58,          // F12
        0x3d | 0x2b | 0xffab => 0x3d,   // = + KP_Add: KEY_EQUALS
        0x2d | 0xffad => 0x2d,          // - KP_Subtract: KEY_MINUS
        0xff09 => 9,                    // Tab
        0xff08 => 0x7f,                 // BackSpace
        0xff13 => 0xff,                 // Pause
        0x21..=0x7e => (sym as u8).to_ascii_lowercase(),
        _ => return None,
    })
}

fn arg_value<'a>(args: &'a [Vec<u8>], name: &str) -> Option<&'a [u8]> {
    let i = args.iter().position(|a| a.eq_ignore_ascii_case(name.as_bytes()))?;
    args.get(i + 1).map(Vec::as_slice)
}

fn has_arg(args: &[Vec<u8>], name: &str) -> bool {
    args.iter().any(|a| a.eq_ignore_ascii_case(name.as_bytes()))
}

/// `D_FindIWAD` without `-iwad`: the usual IWAD names in `$DOOMWADDIR`
/// and the current directory.
fn find_iwad() -> Option<Vec<u8>> {
    let mut dirs = Vec::new();
    if let Ok(d) = std::env::var("DOOMWADDIR") {
        dirs.push(d);
    }
    dirs.push(".".to_string());
    for d in dirs {
        for n in ["doom2.wad", "plutonia.wad", "tnt.wad", "doom.wad", "doom1.wad", "freedoom2.wad", "freedoom1.wad"] {
            let p = format!("{d}/{n}");
            if std::path::Path::new(&p).is_file() {
                return Some(p.into_bytes());
            }
        }
    }
    None
}

fn lump(g: &mut Game, name: &[u8]) -> Option<Vec<u8>> {
    let n = g.wad.check_num_for_name(name);
    if n < 0 {
        return None;
    }
    g.wad.cache_lump_num(n).ok().map(<[u8]>::to_vec)
}

/// Passes the sound and music device's calls (the lines the engine logs
/// for the harness, `spec/HARNESS.md`) to the sound thread.
struct SoundRouter {
    music_by_hash: Option<HashMap<u64, i32>>,
}

impl SoundRouter {
    fn route(&mut self, g: &mut Game, audio: &mut Audio) {
        let lines: Vec<String> = g.world.snd.out.drain(..).collect();
        if !audio.enabled() {
            return;
        }
        for l in lines {
            let f: Vec<&str> = l.split(' ').collect();
            let num = |i: usize| f.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            match (f.first().copied(), f.get(1).copied()) {
                (Some("S"), Some("start")) => {
                    let name = f.get(2).copied().unwrap_or("");
                    let (ch, vol, sep) = (num(3), num(4), num(5));
                    // GetSfxLumpName: a linked sound plays its link's lump.
                    let lumpname = match S_SFX.iter().find(|s| s.name == name) {
                        Some(s) if s.link >= 0 => S_SFX[s.link as usize].name,
                        _ => name,
                    };
                    let ds = format!("ds{lumpname}");
                    if let Some(data) = audio.sound(&ds, || lump(g, ds.as_bytes())) {
                        let (left, right) = audio::gains(vol, sep);
                        audio.send(Cmd::Start { ch: ch as usize, data, left, right });
                    }
                }
                (Some("S"), Some("param")) => {
                    let (left, right) = audio::gains(num(3), num(4));
                    audio.send(Cmd::Param { ch: num(2) as usize, left, right });
                }
                (Some("S"), Some("stop")) => audio.send(Cmd::Stop { ch: num(2) as usize }),
                (Some("M"), Some("volume")) => audio.send(Cmd::MusicVolume(num(2))),
                (Some("M"), Some("register")) => {
                    let hash = f.get(3).and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0);
                    let map = self.music_by_hash.get_or_insert_with(|| {
                        let mut m = HashMap::new();
                        for i in 0..g.wad.num_lumps() as i32 {
                            let name = g.wad.lumps[i as usize].name_str().to_ascii_uppercase();
                            if name.starts_with(b"D_") {
                                if let Ok(d) = g.wad.cache_lump_num(i) {
                                    m.insert(Fnv64::hash(d), i);
                                }
                            }
                        }
                        m
                    });
                    if let Some(&i) = map.get(&hash) {
                        if let Ok(d) = g.wad.cache_lump_num(i) {
                            audio.send(Cmd::MusicRegister(d.to_vec()));
                        }
                    }
                }
                (Some("M"), Some("unregister")) => audio.send(Cmd::MusicUnregister),
                (Some("M"), Some("play")) => audio.send(Cmd::MusicPlay(num(2) != 0)),
                (Some("M"), Some("stop")) => audio.send(Cmd::MusicStop),
                (Some("M"), Some("pause")) => audio.send(Cmd::MusicPause),
                (Some("M"), Some("resume")) => audio.send(Cmd::MusicResume),
                _ => {}
            }
        }
    }
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("doomrs: {msg}");
    ExitCode::from(1)
}

fn main() -> ExitCode {
    let args: Vec<Vec<u8>> = std::env::args_os().map(OsStringExt::into_vec).collect();
    if has_arg(&args, "-h") || has_arg(&args, "--help") {
        println!("usage: doomrs -iwad PATH [-file PWAD...] [-warp E M | -warp M] [-skill N] [-nomusic] [-nosfx] [-nosound] [-window] [-scale N]");
        return ExitCode::SUCCESS;
    }
    let iwad = match arg_value(&args, "-iwad").map(<[u8]>::to_vec).or_else(find_iwad) {
        Some(p) => p,
        None => return fail("no IWAD: give one with -iwad PATH"),
    };
    let mut wad = Wad::new();
    match wad.add_file(&iwad) {
        Ok(true) => {}
        Ok(false) => return fail("Game mode indeterminate."),
        Err(e) => return fail(e),
    }
    // W_ParseCommandLine: -file PWADs after the IWAD.
    if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case(b"-file")) {
        for p in args[i + 1..].iter().take_while(|a| !a.starts_with(b"-")) {
            if let Err(e) = wad.add_file(p) {
                return fail(e);
            }
        }
    }
    wad.generate_hash_table();
    let mut g = match Game::boot(wad, &iwad, &args) {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    let mut ml = MainLoop::new();
    match Video::new(&mut g) {
        Ok(v) => ml.video = Some(Box::new(v)),
        Err(e) => return fail(e),
    }

    let nosound = has_arg(&args, "-nosound");
    let sfx = !nosound && !has_arg(&args, "-nosfx");
    let music = !nosound && !has_arg(&args, "-nomusic");
    let genmidi = lump(&mut g, b"genmidi");
    let mut audio = Audio::start(genmidi, sfx, music);
    let mut router = SoundRouter { music_by_hash: None };

    // Full screen unless -window (or -scale N) asks for a window.
    let scale = arg_value(&args, "-scale").and_then(|s| std::str::from_utf8(s).ok()?.parse::<u16>().ok());
    let size = if has_arg(&args, "-window") || scale.is_some() {
        let k = scale.unwrap_or(3).clamp(1, 8);
        Some((SCREENWIDTH as u16 * k, SCREENHEIGHT as u16 * k))
    } else {
        None
    };
    let mut win = match x11::Display::open("doomrs", size) {
        Ok(w) => w,
        Err(e) => return fail(e),
    };

    let started = if g.opts.autostart {
        let (skill, episode, map) = (g.opts.startskill, g.opts.startepisode, g.opts.startmap);
        ml.init_new(&mut g, skill, episode, map)
    } else {
        ml.start_title(&mut g);
        Ok(())
    };
    if let Err(e) = started {
        return fail(e);
    }
    let mut front = Front { keys: VecDeque::new(), screen: vec![0; SCREENWIDTH * SCREENHEIGHT], pal: [[0; 3]; 256], fresh: false };
    let t0 = Instant::now();
    let clock = |t0: Instant| 1000u32.wrapping_add(t0.elapsed().as_millis() as u32);
    g.world.snd.vclock = clock(t0);
    if let Err(e) = ml.start(&mut g, &mut front) {
        return fail(e);
    }
    let mut held: HashSet<u8> = HashSet::new();
    loop {
        // The window's events, in order; autorepeat (a release and a press
        // with the same timestamp) is a repeated key-down, as SDL sends.
        let evs = win.events();
        let mut redraw = false;
        for (i, e) in evs.iter().enumerate() {
            match *e {
                x11::Event::Key { down, keycode, time } => {
                    if !down {
                        if let Some(x11::Event::Key { down: true, keycode: k2, time: t2 }) = evs.get(i + 1) {
                            if *k2 == keycode && *t2 == time {
                                continue;
                            }
                        }
                    }
                    if let Some(k) = doom_key(win.keysym(keycode)) {
                        if down {
                            held.insert(k);
                        } else if !held.remove(&k) {
                            continue;
                        }
                        front.keys.push_back((down, k));
                    }
                }
                x11::Event::FocusOut => {
                    for k in held.drain() {
                        front.keys.push_back((false, k));
                    }
                }
                x11::Event::Redraw { .. } => redraw = true,
                x11::Event::Close | x11::Event::Gone => return ExitCode::SUCCESS,
                x11::Event::MappingChanged => {}
            }
        }
        let now = clock(t0);
        if g.world.snd.vclock < now {
            g.world.snd.vclock = now;
        }
        if let Err(e) = ml.tick(&mut g, &mut front) {
            return fail(e);
        }
        router.route(&mut g, &mut audio);
        if g.world.quit {
            return ExitCode::SUCCESS;
        }
        if let Some(what) = &g.world.unimplemented {
            return fail(format!("not ported yet: {what}"));
        }
        if redraw {
            let _ = win.clear();
        }
        if front.fresh || redraw {
            front.fresh = false;
            if let Err(e) = win.present(&front.screen, &front.pal) {
                return fail(format!("the X server connection failed: {e}"));
            }
        }
        // Wait until real time catches up with the game's clock.
        let ahead = g.world.snd.vclock.wrapping_sub(clock(t0)) as i32;
        if ahead > 0 {
            std::thread::sleep(Duration::from_millis(ahead as u64));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_like_the_sdl_frontend() {
        assert_eq!(doom_key(0xff52), Some(0xad));
        assert_eq!(doom_key(0xffe3), Some(0xa3));
        assert_eq!(doom_key(0x20), Some(0xa2));
        assert_eq!(doom_key(0x41), Some(b'a'));
        assert_eq!(doom_key(0x31), Some(b'1'));
        assert_eq!(doom_key(0xffbf), Some(0x80 + 0x3c));
        assert_eq!(doom_key(0xffc8), Some(0x80 + 0x57));
        assert_eq!(doom_key(0xffe1), Some(0x80 + 0x36));
        assert_eq!(doom_key(0x10000), None);
    }
}
