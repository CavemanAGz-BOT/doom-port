//! Music: MUS and MIDI lumps played through an FM synth of the port's own,
//! an OPL2-style two-operator voice per note driven by the GENMIDI
//! instrument bank the way chocolate-doom's i_oplmusic.c drives the OPL
//! chip (instruments, fixed-pitch percussion, double voices, fine tuning,
//! the DMX volume curve, pitch bend), mixed in software at the output rate.

use std::f64::consts::PI;

/// Voices the synth plays at once (OPL3 mode of i_oplmusic.c has 18).
const NVOICES: usize = 18;
const NINSTR: usize = 175;
/// Frames rendered between event checks (under 1 ms at 44100 Hz).
const BLOCK: usize = 32;
/// Envelope attenuation steps (0.1875 dB each); 511 is silence.
const ATT_MAX: f32 = 511.0;
const GENMIDI_FLAG_FIXED: u16 = 0x0001;
const GENMIDI_FLAG_2VOICE: u16 = 0x0004;
const PERCUSSION: u8 = 9;

#[derive(Clone, Copy, Default)]
struct OpDef {
    reg20: u8,
    reg60: u8,
    reg80: u8,
    wave: u8,
    level: u8,
}

#[derive(Clone, Copy, Default)]
struct VoiceDef {
    m: OpDef,
    fb: u8,
    c: OpDef,
    base: i16,
}

#[derive(Clone, Copy, Default)]
struct Instr {
    flags: u16,
    fine: u8,
    fixed: u8,
    v: [VoiceDef; 2],
}

fn opdef(b: &[u8]) -> OpDef {
    // genmidi_op_t: tremolo, attack, sustain, waveform, scale, level
    OpDef { reg20: b[0], reg60: b[1], reg80: b[2], wave: b[3], level: b[5] }
}

fn voicedef(b: &[u8]) -> VoiceDef {
    VoiceDef { m: opdef(&b[0..6]), fb: b[6], c: opdef(&b[7..13]), base: i16::from_le_bytes([b[14], b[15]]) }
}

/// A plain organ-like patch for when there is no usable GENMIDI lump.
fn fallback_instr() -> Instr {
    let m = OpDef { reg20: 0x21, reg60: 0xf2, reg80: 0x54, wave: 0, level: 0x24 };
    let c = OpDef { reg20: 0x21, reg60: 0xf3, reg80: 0x46, wave: 0, level: 0x00 };
    Instr { flags: 0, fine: 128, fixed: 0, v: [VoiceDef { m, fb: 0x08, c, base: 0 }; 2] }
}

fn parse_genmidi(d: Option<&[u8]>) -> Vec<Instr> {
    match d {
        Some(d) if d.len() >= 8 + NINSTR * 36 && &d[..8] == b"#OPL_II#" => (0..NINSTR)
            .map(|i| {
                let b = &d[8 + i * 36..8 + (i + 1) * 36];
                Instr {
                    flags: u16::from_le_bytes([b[0], b[1]]),
                    fine: b[2],
                    fixed: b[3],
                    v: [voicedef(&b[4..20]), voicedef(&b[20..36])],
                }
            })
            .collect(),
        _ => vec![fallback_instr(); NINSTR],
    }
}

/// A channel event, MIDI numbering (MUS is converted on registration).
#[derive(Clone, Copy, Debug)]
enum Ev {
    On(u8, u8, u8),
    Off(u8, u8),
    Prog(u8, u8),
    Ctl(u8, u8, u8),
    /// Pitch bend, -8192..=8191.
    Bend(u8, i32),
}

/// A parsed song: events with their time in output frames.
struct Song {
    events: Vec<(u64, Ev)>,
    end: u64,
}

fn us_to_frames(us: f64, rate: u32) -> u64 {
    (us * f64::from(rate) / 1e6) as u64
}

fn parse_mus(d: &[u8], rate: u32) -> Option<Song> {
    if d.len() < 16 || &d[..4] != b"MUS\x1a" {
        return None;
    }
    let start = usize::from(u16::from_le_bytes([d[6], d[7]]));
    let mut p = start;
    let mut tick: u64 = 0;
    let mut events = Vec::new();
    let mut lastvol = [127u8; 16];
    let byte = |p: &mut usize| -> Option<u8> {
        let b = *d.get(*p)?;
        *p += 1;
        Some(b)
    };
    let us = |t: u64| us_to_frames(t as f64 * 1e6 / 140.0, rate);
    loop {
        let Some(desc) = byte(&mut p) else { break };
        let mch = desc & 15;
        let ch = match mch {
            15 => PERCUSSION,
            9 => 15,
            c => c,
        };
        let t = us(tick);
        let ev = match (desc >> 4) & 7 {
            0 => Some(Ev::Off(ch, byte(&mut p)? & 0x7f)),
            1 => {
                let n = byte(&mut p)?;
                if n & 0x80 != 0 {
                    lastvol[usize::from(mch)] = byte(&mut p)? & 0x7f;
                }
                Some(Ev::On(ch, n & 0x7f, lastvol[usize::from(mch)]))
            }
            2 => Some(Ev::Bend(ch, i32::from(byte(&mut p)?) * 64 - 8192)),
            3 => {
                let c = byte(&mut p)?;
                let m = match c {
                    10 => 120,
                    11 => 123,
                    12 => 126,
                    13 => 127,
                    14 => 121,
                    _ => 0,
                };
                (m != 0).then_some(Ev::Ctl(ch, m, 0))
            }
            4 => {
                let c = byte(&mut p)?;
                let v = byte(&mut p)?.min(127);
                const MAP: [u8; 10] = [0, 0, 1, 7, 10, 11, 91, 93, 64, 67];
                match c {
                    0 => Some(Ev::Prog(ch, v)),
                    1..=9 => Some(Ev::Ctl(ch, MAP[usize::from(c)], v)),
                    _ => None,
                }
            }
            5 => None,
            _ => break, // score end (6) or the unused type 7
        };
        if let Some(e) = ev {
            events.push((t, e));
        }
        if desc & 0x80 != 0 {
            let mut delay: u64 = 0;
            loop {
                let b = byte(&mut p)?;
                delay = (delay << 7) | u64::from(b & 0x7f);
                if b & 0x80 == 0 {
                    break;
                }
            }
            tick += delay;
        }
    }
    Some(Song { events, end: us(tick) })
}

fn varlen(d: &[u8], p: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    for _ in 0..4 {
        let b = *d.get(*p)?;
        *p += 1;
        v = (v << 7) | u32::from(b & 0x7f);
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    Some(v)
}

fn parse_midi(d: &[u8], rate: u32) -> Option<Song> {
    if d.len() < 14 || &d[..4] != b"MThd" {
        return None;
    }
    let hlen = u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as usize;
    let ntracks = usize::from(u16::from_be_bytes([d[10], d[11]]));
    let division = u16::from_be_bytes([d[12], d[13]]);
    // (tick, order, Some(event) or None for a tempo change carrying its tempo)
    let mut raw: Vec<(u64, usize, Option<Ev>, u32)> = Vec::new();
    let mut p = 8 + hlen;
    for _ in 0..ntracks {
        if p + 8 > d.len() {
            break;
        }
        let len = u32::from_be_bytes([d[p + 4], d[p + 5], d[p + 6], d[p + 7]]) as usize;
        let is_trk = &d[p..p + 4] == b"MTrk";
        let (s, e) = (p + 8, (p + 8 + len).min(d.len()));
        p = p + 8 + len;
        if !is_trk {
            continue;
        }
        let t = &d[..e];
        let mut q = s;
        let mut tick: u64 = 0;
        let mut status = 0u8;
        while q < e {
            let Some(delta) = varlen(t, &mut q) else { break };
            tick += u64::from(delta);
            let Some(&b0) = t.get(q) else { break };
            if b0 & 0x80 != 0 {
                q += 1;
                if b0 < 0xf0 {
                    status = b0;
                }
                if b0 == 0xff {
                    let Some(&ty) = t.get(q) else { break };
                    q += 1;
                    let Some(l) = varlen(t, &mut q) else { break };
                    let l = l as usize;
                    if ty == 0x51 && l == 3 && q + 3 <= e {
                        let tempo = u32::from_be_bytes([0, t[q], t[q + 1], t[q + 2]]);
                        raw.push((tick, raw.len(), None, tempo));
                    }
                    if ty == 0x2f {
                        raw.push((tick, raw.len(), Some(Ev::Ctl(0, 0, 0)), 0)); // end marker, harmless
                        break;
                    }
                    q += l;
                    continue;
                }
                if b0 == 0xf0 || b0 == 0xf7 {
                    let Some(l) = varlen(t, &mut q) else { break };
                    q += l as usize;
                    continue;
                }
                if b0 >= 0xf0 {
                    continue;
                }
            }
            if status == 0 {
                break;
            }
            let ch = status & 15;
            let nargs = if matches!(status >> 4, 0xc | 0xd) { 1 } else { 2 };
            if q + nargs > e {
                break;
            }
            let a = t[q] & 0x7f;
            let b = if nargs == 2 { t[q + 1] & 0x7f } else { 0 };
            q += nargs;
            let ev = match status >> 4 {
                0x8 => Some(Ev::Off(ch, a)),
                0x9 if b == 0 => Some(Ev::Off(ch, a)),
                0x9 => Some(Ev::On(ch, a, b)),
                0xb => Some(Ev::Ctl(ch, a, b)),
                0xc => Some(Ev::Prog(ch, a)),
                0xe => Some(Ev::Bend(ch, ((i32::from(b) << 7) | i32::from(a)) - 8192)),
                _ => None,
            };
            if let Some(ev) = ev {
                raw.push((tick, raw.len(), Some(ev), 0));
            }
        }
    }
    raw.sort_by_key(|r| (r.0, r.1));
    let smpte = division & 0x8000 != 0;
    let tick_us = |tempo: u32| -> f64 {
        if smpte {
            let fps = f64::from(-((division >> 8) as u8 as i8));
            1e6 / (fps * f64::from(division & 0xff).max(1.0))
        } else {
            f64::from(tempo) / f64::from(division.max(1))
        }
    };
    let (mut tempo, mut last, mut us) = (500_000u32, 0u64, 0f64);
    let mut events = Vec::new();
    for (tick, _, ev, tp) in raw {
        us += (tick - last) as f64 * tick_us(tempo);
        last = tick;
        match ev {
            None => tempo = tp.max(1),
            Some(Ev::Ctl(_, 0, 0)) => {}
            Some(e) => events.push((us_to_frames(us, rate), e)),
        }
    }
    Some(Song { events, end: us_to_frames(us, rate) })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Off,
}

/// One FM operator: phase generator, envelope generator, waveform.
#[derive(Clone, Copy)]
struct Op {
    phase: u32,
    mult: f32,
    inc: u32,
    wave: u8,
    /// Total level in envelope steps.
    tl: i32,
    att: f32,
    stage: Stage,
    ac: f32,
    dr: f32,
    sl: f32,
    rr: f32,
    hold: bool,
    trem: bool,
    vib: bool,
}

const MULT: [f32; 16] = [0.5, 1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 10., 12., 12., 15., 15.];

impl Op {
    fn new(d: &OpDef, rate: f32) -> Op {
        // attack 0-100%: 2826 ms at rate 1, halving with every rate step;
        // decay/release 0-96 dB: 39280 ms at rate 1.
        let attack = |r: u8| match r {
            0 => 0.0,
            15 => 1.0,
            r => (6.3 / (2.826 / f32::powi(2.0, i32::from(r) - 1) * rate)).min(1.0),
        };
        let decay = |r: u8| match r {
            0 => 0.0,
            r => 512.0 / (39.28 / f32::powi(2.0, i32::from(r) - 1) * rate),
        };
        let sl = d.reg80 >> 4;
        Op {
            phase: 0,
            mult: MULT[usize::from(d.reg20 & 15)],
            inc: 0,
            wave: d.wave & 3,
            tl: 0,
            att: ATT_MAX,
            stage: Stage::Attack,
            ac: attack(d.reg60 >> 4),
            dr: decay(d.reg60 & 15),
            sl: if sl == 15 { 496.0 } else { f32::from(sl) * 16.0 },
            rr: decay(d.reg80 & 15),
            hold: d.reg20 & 0x20 != 0,
            trem: d.reg20 & 0x80 != 0,
            vib: d.reg20 & 0x40 != 0,
        }
    }

    #[inline]
    fn env(&mut self) {
        match self.stage {
            Stage::Attack => {
                self.att -= self.att * self.ac;
                if self.att < 0.5 {
                    self.att = 0.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.att += self.dr;
                if self.att >= self.sl {
                    self.att = self.sl;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => {
                if !self.hold {
                    self.att += self.rr;
                }
            }
            Stage::Release => self.att += self.rr,
            Stage::Off => {}
        }
        if self.att >= ATT_MAX {
            self.att = ATT_MAX;
            if self.stage != Stage::Attack {
                self.stage = Stage::Off;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Voice {
    ops: [Op; 2],
    fbshift: u32,
    additive: bool,
    fb: [i32; 2],
    on: bool,
    keyon: bool,
    ch: u8,
    key: u8,
    /// The note played, before bend and fine tuning.
    note: i32,
    fine: f32,
    vel: u8,
    age: u64,
    /// MOD level register of the instrument voice (for additive volume).
    mod_level: u8,
}

#[derive(Clone, Copy)]
struct Channel {
    instr: u8,
    volume: u8,
    expr: u8,
    pan: u8,
    bend: f32,
}

impl Default for Channel {
    fn default() -> Self {
        Channel { instr: 0, volume: 100, expr: 127, pan: 64, bend: 0.0 }
    }
}

pub struct Music {
    rate: u32,
    instrs: Vec<Instr>,
    song: Option<Song>,
    idx: usize,
    pos: u64,
    playing: bool,
    looping: bool,
    paused: bool,
    volume: i32,
    chans: [Channel; 16],
    voices: Vec<Voice>,
    age: u64,
    sin: Vec<i32>,
    gain: Vec<i32>,
    vmap: [u8; 128],
    lfo_t: u64,
    buf: Vec<i32>,
}

impl Music {
    /// `genmidi`: the GENMIDI lump (None or malformed: a built-in patch).
    pub fn new(genmidi: Option<&[u8]>, rate: u32) -> Music {
        let sin = (0..1024).map(|i| ((i as f64 + 0.5) * 2.0 * PI / 1024.0).sin() * 4096.0).map(|x| x as i32).collect();
        let gain = (0..1024)
            .map(|a| if a >= 511 { 0 } else { (4096.0 * 10f64.powf(-(a as f64 * 0.1875) / 20.0)) as i32 })
            .collect();
        let mut vmap = [0u8; 128];
        for (v, m) in vmap.iter_mut().enumerate() {
            // shaped like DMX's volume_mapping_table: steep at first
            *m = (127.0 * (v as f64 / 127.0).powf(0.7)).round() as u8;
        }
        let blank = Voice {
            ops: [Op::new(&OpDef::default(), rate as f32); 2],
            fbshift: 0,
            additive: false,
            fb: [0; 2],
            on: false,
            keyon: false,
            ch: 0,
            key: 0,
            note: 0,
            fine: 0.0,
            vel: 0,
            age: 0,
            mod_level: 0,
        };
        Music {
            rate,
            instrs: parse_genmidi(genmidi),
            song: None,
            idx: 0,
            pos: 0,
            playing: false,
            looping: false,
            paused: false,
            volume: 127,
            chans: [Channel::default(); 16],
            voices: vec![blank; NVOICES],
            age: 0,
            sin,
            gain,
            vmap,
            lfo_t: 0,
            buf: Vec::new(),
        }
    }

    /// A MUS or MIDI lump; anything else is silent.
    pub fn register(&mut self, mus: &[u8]) {
        self.stop();
        self.song = parse_mus(mus, self.rate).or_else(|| parse_midi(mus, self.rate));
    }

    pub fn unregister(&mut self) {
        self.stop();
        self.song = None;
    }

    pub fn play(&mut self, looping: bool) {
        self.stop();
        self.chans = [Channel::default(); 16];
        self.idx = 0;
        self.pos = 0;
        self.looping = looping;
        self.playing = self.song.is_some();
        self.paused = false;
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
        for v in self.voices.iter_mut() {
            v.on = false;
        }
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// 0..=127.
    pub fn set_volume(&mut self, v: i32) {
        self.volume = v.clamp(0, 127);
        for i in 0..self.voices.len() {
            if self.voices[i].on {
                self.set_levels(i);
            }
        }
    }

    /// chocolate-doom's SetVoiceVolume: carrier level from the note and
    /// channel volumes, modulator level too in additive mode.
    fn set_levels(&mut self, i: usize) {
        let v = &self.voices[i];
        let ch = &self.chans[usize::from(v.ch)];
        let chvol = u32::from(ch.volume) * u32::from(ch.expr) / 127 * self.volume as u32 / 127;
        let midi_volume = 2 * (u32::from(self.vmap[chvol as usize]) + 1);
        let full = (u32::from(self.vmap[usize::from(v.vel)]) * midi_volume) >> 9;
        let car = 0x3f - full.min(0x3f) as i32;
        let modl = if v.additive && v.mod_level != 0x3f { i32::from(v.mod_level).max(car) } else { i32::from(v.mod_level) };
        let v = &mut self.voices[i];
        v.ops[1].tl = car * 4;
        v.ops[0].tl = modl * 4;
    }

    fn set_freq(&mut self, i: usize) {
        let v = &self.voices[i];
        let semis = v.note as f32 + self.chans[usize::from(v.ch)].bend + v.fine;
        let f = 440.0 * f32::powf(2.0, (semis - 69.0) / 12.0);
        let k = 4294967296.0 / self.rate as f32;
        let v = &mut self.voices[i];
        for op in v.ops.iter_mut() {
            op.inc = (f * op.mult * k).min(4.0e9) as u32;
        }
    }

    fn alloc_voice(&mut self) -> usize {
        if let Some(i) = self.voices.iter().position(|v| !v.on) {
            return i;
        }
        // steal the oldest released voice, else the oldest
        let key = |v: &Voice| (v.keyon, v.age);
        (0..self.voices.len()).min_by_key(|&i| key(&self.voices[i])).unwrap_or(0)
    }

    fn note_on(&mut self, ch: u8, key: u8, vel: u8) {
        let instr = if ch == PERCUSSION {
            if !(35..=81).contains(&key) {
                return;
            }
            128 + usize::from(key) - 35
        } else {
            usize::from(self.chans[usize::from(ch)].instr)
        };
        let ins = self.instrs[instr.min(NINSTR - 1)];
        let nv = if ins.flags & GENMIDI_FLAG_2VOICE != 0 { 2 } else { 1 };
        for k in 0..nv {
            let d = ins.v[k];
            let mut note = if ins.flags & GENMIDI_FLAG_FIXED != 0 { i32::from(ins.fixed) } else { i32::from(key) };
            note += i32::from(d.base);
            while note < 0 {
                note += 12;
            }
            while note > 95 {
                note -= 12;
            }
            let fine = if k == 1 { (f32::from(ins.fine) / 2.0 - 64.0) / 32.0 } else { 0.0 };
            let i = self.alloc_voice();
            self.age += 1;
            let r = self.rate as f32;
            let fb = (d.fb >> 1) & 7;
            self.voices[i] = Voice {
                ops: [Op::new(&d.m, r), Op::new(&d.c, r)],
                fbshift: if fb == 0 { 0 } else { 9 - u32::from(fb) },
                additive: d.fb & 1 != 0,
                fb: [0; 2],
                on: true,
                keyon: true,
                ch,
                key,
                note,
                fine,
                vel,
                age: self.age,
                mod_level: d.m.level & 0x3f,
            };
            self.set_levels(i);
            self.set_freq(i);
        }
    }

    fn note_off(&mut self, ch: u8, key: u8) {
        for v in self.voices.iter_mut().filter(|v| v.on && v.keyon && v.ch == ch && v.key == key) {
            v.keyon = false;
            for op in v.ops.iter_mut() {
                op.stage = Stage::Release;
            }
        }
    }

    fn channel_voices(&self, ch: u8) -> Vec<usize> {
        (0..self.voices.len()).filter(|&i| self.voices[i].on && self.voices[i].ch == ch).collect()
    }

    fn event(&mut self, e: Ev) {
        match e {
            Ev::On(ch, k, v) => self.note_on(ch, k, v),
            Ev::Off(ch, k) => self.note_off(ch, k),
            Ev::Prog(ch, p) => self.chans[usize::from(ch)].instr = p & 0x7f,
            Ev::Bend(ch, b) => {
                // i_oplmusic.c: (bend >> 7) - 64 in 1/32 semitones, +-2 semitones
                self.chans[usize::from(ch)].bend = ((b + 8192) as f32 / 128.0 - 64.0) / 32.0;
                for i in self.channel_voices(ch) {
                    self.set_freq(i);
                }
            }
            Ev::Ctl(ch, c, v) => {
                let chan = &mut self.chans[usize::from(ch)];
                match c {
                    7 => chan.volume = v,
                    10 => chan.pan = v,
                    11 => chan.expr = v,
                    120 => {
                        for i in self.channel_voices(ch) {
                            self.voices[i].on = false;
                        }
                    }
                    121 => {
                        chan.expr = 127;
                        chan.bend = 0.0;
                    }
                    123 => {
                        for i in self.channel_voices(ch) {
                            let k = self.voices[i].key;
                            self.note_off(ch, k);
                        }
                    }
                    _ => {}
                }
                if matches!(c, 7 | 11 | 121) {
                    for i in self.channel_voices(ch) {
                        self.set_levels(i);
                        self.set_freq(i);
                    }
                }
            }
        }
    }

    fn run_events(&mut self) {
        loop {
            let Some(song) = self.song.as_ref() else { return };
            let (len, end) = (song.events.len(), song.end);
            if self.idx < len {
                let (t, e) = song.events[self.idx];
                if t > self.pos {
                    return;
                }
                self.idx += 1;
                self.event(e);
                continue;
            }
            if self.pos < end {
                return;
            }
            if self.looping && len > 0 {
                for v in self.voices.iter_mut().filter(|v| v.keyon) {
                    v.keyon = false;
                    for op in v.ops.iter_mut() {
                        op.stage = Stage::Release;
                    }
                }
                self.chans = [Channel::default(); 16];
                self.idx = 0;
                self.pos = 0;
            } else {
                self.playing = false;
            }
            return;
        }
    }

    /// Adds the music into interleaved stereo i32 samples (i16 scale).
    pub fn render(&mut self, out: &mut [i32]) {
        let frames = out.len() / 2;
        let mut buf = std::mem::take(&mut self.buf);
        buf.resize(BLOCK * 2, 0);
        let mut f = 0;
        while f < frames {
            if self.playing {
                self.run_events();
            }
            let n = BLOCK.min(frames - f);
            if self.paused {
                break;
            }
            if self.volume > 0 && self.voices.iter().any(|v| v.on) {
                buf[..n * 2].fill(0);
                self.render_block(&mut buf[..n * 2]);
                for (o, b) in out[f * 2..(f + n) * 2].iter_mut().zip(buf.iter()) {
                    *o += *b;
                }
            }
            if self.playing {
                self.pos += n as u64;
            }
            self.lfo_t += n as u64;
            f += n;
        }
        self.buf = buf;
    }

    fn render_block(&mut self, buf: &mut [i32]) {
        let t = self.lfo_t as f64 / f64::from(self.rate);
        // OPL tremolo: 1 dB at 3.7 Hz; vibrato: 7 cents at 6.1 Hz
        let trem = ((0.5 + 0.5 * (2.0 * PI * 3.7 * t).sin()) * (1.0 / 0.1875)) as i32;
        let vib = 2f64.powf(0.07 / 12.0 * (2.0 * PI * 6.1 * t).sin());
        let n = buf.len() / 2;
        let (sin, gain) = (&self.sin, &self.gain);
        let wave = |w: u8, p: i32| -> i32 {
            let i = (p & 1023) as usize;
            match w {
                0 => sin[i],
                1 => {
                    if i < 512 {
                        sin[i]
                    } else {
                        0
                    }
                }
                2 => sin[i].abs(),
                _ => {
                    if i & 256 == 0 {
                        sin[i & 255]
                    } else {
                        0
                    }
                }
            }
        };
        for v in self.voices.iter_mut().filter(|v| v.on) {
            let pan = i32::from(self.chans[usize::from(v.ch)].pan);
            let gl = if pan <= 64 { 256 } else { (127 - pan) * 256 / 63 };
            let gr = if pan >= 64 { 256 } else { pan * 256 / 64 };
            let incs: Vec<u32> = v.ops.iter().map(|o| if o.vib { (f64::from(o.inc) * vib) as u32 } else { o.inc }).collect();
            let tls: Vec<i32> = v.ops.iter().map(|o| o.tl + if o.trem { trem } else { 0 }).collect();
            let [m, c] = &mut v.ops;
            for s in 0..n {
                m.env();
                c.env();
                let fbm = if v.fbshift != 0 { (v.fb[0] + v.fb[1]) >> v.fbshift } else { 0 };
                let mg = gain[((m.att as i32) + tls[0]).min(1023) as usize];
                let mo = (wave(m.wave, (m.phase >> 22) as i32 + fbm) * mg) >> 12;
                v.fb = [v.fb[1], mo];
                let cg = gain[((c.att as i32) + tls[1]).min(1023) as usize];
                let co = (wave(c.wave, (c.phase >> 22) as i32 + if v.additive { 0 } else { mo }) * cg) >> 12;
                let o = if v.additive { mo + co } else { co };
                m.phase = m.phase.wrapping_add(incs[0]);
                c.phase = c.phase.wrapping_add(incs[1]);
                buf[2 * s] += (o * gl) >> 8;
                buf[2 * s + 1] += (o * gr) >> 8;
            }
            if c.stage == Stage::Off && (!v.additive || m.stage == Stage::Off) {
                v.on = false;
            }
        }
        // overall level: a few voices at full volume stay below clipping
        for x in buf.iter_mut() {
            *x = (*x * 3) >> 1;
        }
    }
}
