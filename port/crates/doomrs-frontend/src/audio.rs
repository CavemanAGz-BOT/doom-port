//! Sound output: the sound effect mixer of i_sdlsound.c (16 channels,
//! DMX sounds expanded to the mixing rate with its low-pass filter, the
//! volume and separation turned into left/right gains) and the music synth,
//! mixed on a thread that feeds a PulseAudio stream.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::music::Music;
use crate::pulse;

/// The mixing rate (`snd_samplerate`).
pub const RATE: u32 = 44100;
/// `NUM_CHANNELS` of i_sdlsound.c.
const NUM_CHANNELS: usize = 16;

/// What the game asks the sound thread to do.
pub enum Cmd {
    /// Start a sound on a channel with left and right gains (0..255).
    Start { ch: usize, data: Arc<Vec<i16>>, left: i32, right: i32 },
    Param { ch: usize, left: i32, right: i32 },
    Stop { ch: usize },
    MusicVolume(i32),
    MusicRegister(Vec<u8>),
    MusicUnregister,
    MusicPlay(bool),
    MusicStop,
    MusicPause,
    MusicResume,
}

/// `I_SDL_UpdateSoundParams`'s gains for a volume (0..127) and separation
/// (0..254).
pub fn gains(vol: i32, sep: i32) -> (i32, i32) {
    let left = ((254 - sep) * vol / 127).clamp(0, 255);
    let right = (sep * vol / 127).clamp(0, 255);
    (left, right)
}

/// `CacheSFX` + `ExpandSoundData_SDL`: a DMX sound lump as mono 16-bit
/// samples at `RATE`, or `None` for lumps DMX would not play.
pub fn expand_dmx(lump: &[u8]) -> Option<Vec<i16>> {
    if lump.len() < 8 || lump[0] != 0x03 || lump[1] != 0x00 {
        return None;
    }
    let samplerate = u32::from(lump[2]) | (u32::from(lump[3]) << 8);
    let length = u32::from_le_bytes([lump[4], lump[5], lump[6], lump[7]]) as usize;
    if length > lump.len() - 8 || length <= 48 || samplerate == 0 {
        return None;
    }
    // DMX skips the first and last 16 bytes.
    let data = &lump[8 + 16..8 + length - 16];
    let length = data.len();
    let expanded_length = ((length as u64 * u64::from(RATE)) / u64::from(samplerate)) as usize;
    if expanded_length == 0 {
        return None;
    }
    let expand_ratio = (length << 8) / expanded_length;
    let mut out = Vec::with_capacity(expanded_length);
    for i in 0..expanded_length {
        let src = ((i * expand_ratio) >> 8).min(length - 1);
        let d = i32::from(data[src]);
        out.push(((d | (d << 8)) - 32768) as i16);
    }
    // LOW_PASS_FILTER: to half the sound's own rate.
    let dt = 1.0f32 / RATE as f32;
    let rc = 1.0f32 / (3.14 * samplerate as f32);
    let alpha = dt / (rc + dt);
    for i in 1..out.len() {
        out[i] = (alpha * f32::from(out[i]) + (1.0 - alpha) * f32::from(out[i - 1])) as i16;
    }
    Some(out)
}

#[derive(Default)]
struct Voice {
    data: Option<Arc<Vec<i16>>>,
    pos: usize,
    left: i32,
    right: i32,
}

/// The mixer state the sound thread owns.
struct Mixer {
    voices: Vec<Voice>,
    music: Music,
    sfx_on: bool,
    music_on: bool,
}

impl Mixer {
    fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Start { ch, data, left, right } if self.sfx_on && ch < NUM_CHANNELS => {
                self.voices[ch] = Voice { data: Some(data), pos: 0, left, right };
            }
            Cmd::Param { ch, left, right } if ch < NUM_CHANNELS => {
                self.voices[ch].left = left;
                self.voices[ch].right = right;
            }
            Cmd::Stop { ch } if ch < NUM_CHANNELS => self.voices[ch].data = None,
            Cmd::MusicVolume(v) => self.music.set_volume(v),
            Cmd::MusicRegister(d) if self.music_on => self.music.register(&d),
            Cmd::MusicUnregister => self.music.unregister(),
            Cmd::MusicPlay(l) if self.music_on => self.music.play(l),
            Cmd::MusicStop => self.music.stop(),
            Cmd::MusicPause => self.music.pause(),
            Cmd::MusicResume => self.music.resume(),
            _ => {}
        }
    }

    /// Mixes `frames` stereo frames.
    fn render(&mut self, frames: usize) -> Vec<i16> {
        let mut acc = vec![0i32; frames * 2];
        for v in self.voices.iter_mut() {
            let Some(d) = v.data.clone() else { continue };
            let n = (d.len() - v.pos.min(d.len())).min(frames);
            for (i, &s) in d[v.pos..v.pos + n].iter().enumerate() {
                let s = i32::from(s);
                acc[i * 2] += s * v.left / 255;
                acc[i * 2 + 1] += s * v.right / 255;
            }
            v.pos += n;
            if v.pos >= d.len() {
                v.data = None;
            }
        }
        if self.music_on {
            self.music.render(&mut acc);
        }
        acc.iter().map(|&s| s.clamp(-32768, 32767) as i16).collect()
    }
}

/// The game's handle on the sound thread.
pub struct Audio {
    tx: Option<Sender<Cmd>>,
    /// Expanded sound effects by lump name.
    cache: HashMap<String, Option<Arc<Vec<i16>>>>,
}

impl Audio {
    /// Starts the sound thread. With `sfx` and `music` both off, or when no
    /// sound server answers, the game runs silent.
    pub fn start(genmidi: Option<Vec<u8>>, sfx: bool, music: bool) -> Audio {
        let mut audio = Audio { tx: None, cache: HashMap::new() };
        if !sfx && !music {
            return audio;
        }
        let stream = match pulse::Stream::open("doomrs", RATE, 60) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("doomrs: no sound: {e}");
                return audio;
            }
        };
        let (tx, rx) = mpsc::channel();
        let mixer = Mixer {
            voices: (0..NUM_CHANNELS).map(|_| Voice::default()).collect(),
            music: Music::new(genmidi.as_deref(), RATE),
            sfx_on: sfx,
            music_on: music,
        };
        thread::spawn(move || run(stream, mixer, rx));
        audio.tx = Some(tx);
        audio
    }

    pub fn send(&mut self, c: Cmd) {
        if let Some(tx) = &self.tx {
            if tx.send(c).is_err() {
                self.tx = None;
            }
        }
    }

    pub fn enabled(&self) -> bool {
        self.tx.is_some()
    }

    /// The expanded sound for a `DS` lump, loaded once.
    pub fn sound(&mut self, name: &str, load: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<Vec<i16>>> {
        self.cache
            .entry(name.to_string())
            .or_insert_with(|| load().and_then(|l| expand_dmx(&l)).map(Arc::new))
            .clone()
    }
}

fn run(mut stream: pulse::Stream, mut mixer: Mixer, rx: Receiver<Cmd>) {
    // Mix in small blocks so that sounds start soon after the game asks.
    const BLOCK: usize = 512;
    loop {
        loop {
            match rx.try_recv() {
                Ok(c) => mixer.command(c),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if stream.dead() {
            eprintln!("doomrs: the sound server closed the stream");
            return;
        }
        let want = stream.requested() / 4;
        if want == 0 {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let frames = want.min(BLOCK);
        let out = mixer.render(frames);
        if let Err(e) = stream.write(&out) {
            eprintln!("doomrs: sound output failed: {e}");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_match_i_sdlsound() {
        assert_eq!(gains(127, 128), (126, 128));
        assert_eq!(gains(64, 0), (128, 0));
        assert_eq!(gains(127, 254), (0, 254));
    }

    #[test]
    fn dmx_expansion() {
        let mut lump = vec![3, 0, 0x11, 0x2b, 100, 0, 0, 0];
        lump.extend((0..100).map(|i| if i < 50 { 255u8 } else { 0 }));
        let s = expand_dmx(&lump).unwrap();
        assert_eq!(s.len(), 68 * 4);
        assert!(s[10] > 30000);
        assert!(s[s.len() - 1] < -30000);
        assert!(expand_dmx(&lump[..60]).is_none());
    }
}
