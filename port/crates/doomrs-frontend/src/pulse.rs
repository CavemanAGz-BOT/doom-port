//! A small PulseAudio client speaking the native protocol over the
//! server's Unix socket (PulseAudio itself, or PipeWire's pulse server):
//! one playback stream of 16-bit stereo, fed as the server asks for data.
//! Std only, no libpulse.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const PROTOCOL_VERSION: u32 = 13;
const CMD_ERROR: u32 = 0;
const CMD_REPLY: u32 = 2;
const CMD_CREATE_PLAYBACK_STREAM: u32 = 3;
const CMD_AUTH: u32 = 8;
const CMD_SET_CLIENT_NAME: u32 = 9;
const CMD_REQUEST: u32 = 61;
const CMD_PLAYBACK_STREAM_KILLED: u32 = 64;
const CONTROL: u32 = 0xffff_ffff;
const SAMPLE_S16LE: u8 = 3;

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Other, msg.into())
}

/// A tagstruct being written.
struct Tags(Vec<u8>);

impl Tags {
    fn command(cmd: u32, tag: u32) -> Tags {
        Tags(Vec::new()).u32(cmd).u32(tag)
    }
    fn u32(mut self, v: u32) -> Tags {
        self.0.push(b'L');
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn boolean(mut self, v: bool) -> Tags {
        self.0.push(if v { b'1' } else { b'0' });
        self
    }
    fn string_null(mut self) -> Tags {
        self.0.push(b'N');
        self
    }
    fn arbitrary(mut self, b: &[u8]) -> Tags {
        self.0.push(b'x');
        self.0.extend_from_slice(&(b.len() as u32).to_be_bytes());
        self.0.extend_from_slice(b);
        self
    }
    fn sample_spec(mut self, format: u8, channels: u8, rate: u32) -> Tags {
        self.0.push(b'a');
        self.0.push(format);
        self.0.push(channels);
        self.0.extend_from_slice(&rate.to_be_bytes());
        self
    }
    fn channel_map(mut self, map: &[u8]) -> Tags {
        self.0.push(b'm');
        self.0.push(map.len() as u8);
        self.0.extend_from_slice(map);
        self
    }
    fn cvolume(mut self, vols: &[u32]) -> Tags {
        self.0.push(b'v');
        self.0.push(vols.len() as u8);
        for v in vols {
            self.0.extend_from_slice(&v.to_be_bytes());
        }
        self
    }
    fn proplist(mut self, props: &[(&str, &str)]) -> Tags {
        self.0.push(b'P');
        for (k, v) in props {
            self.0.push(b't');
            self.0.extend_from_slice(k.as_bytes());
            self.0.push(0);
            let mut val = v.as_bytes().to_vec();
            val.push(0);
            self = self.u32(val.len() as u32).arbitrary(&val);
        }
        self.0.push(b'N');
        self
    }
}

/// A tagstruct being read.
struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn u32(&mut self) -> io::Result<u32> {
        if self.b.get(self.pos) != Some(&b'L') || self.pos + 5 > self.b.len() {
            return Err(err("bad tagstruct from the sound server"));
        }
        let v = u32::from_be_bytes([self.b[self.pos + 1], self.b[self.pos + 2], self.b[self.pos + 3], self.b[self.pos + 4]]);
        self.pos += 5;
        Ok(v)
    }
}

fn packet(channel: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(20 + payload.len());
    p.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    p.extend_from_slice(&channel.to_be_bytes());
    p.extend_from_slice(&[0; 12]);
    p.extend_from_slice(payload);
    p
}

/// Where the server listens.
fn socket_paths() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(s) = std::env::var("PULSE_SERVER") {
        for part in s.split_whitespace() {
            if let Some(p) = part.strip_prefix("unix:") {
                v.push(p.to_string());
            } else if part.starts_with('/') {
                v.push(part.to_string());
            }
        }
    }
    if let Ok(d) = std::env::var("XDG_RUNTIME_DIR") {
        v.push(format!("{d}/pulse/native"));
    }
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        if let Some(uid) = st.lines().find_map(|l| l.strip_prefix("Uid:")).and_then(|l| l.split_whitespace().next()) {
            v.push(format!("/run/user/{uid}/pulse/native"));
        }
    }
    v.push("/var/run/pulse/native".to_string());
    v
}

fn cookie() -> Vec<u8> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("PULSE_COOKIE") {
        paths.push(p);
    }
    if let Ok(h) = std::env::var("XDG_CONFIG_HOME") {
        paths.push(format!("{h}/pulse/cookie"));
    }
    if let Ok(h) = std::env::var("HOME") {
        paths.push(format!("{h}/.config/pulse/cookie"));
        paths.push(format!("{h}/.pulse-cookie"));
    }
    for p in paths {
        if let Ok(c) = std::fs::read(&p) {
            if c.len() >= 256 {
                return c[..256].to_vec();
            }
        }
    }
    vec![0; 256]
}

/// A connected playback stream.
pub struct Stream {
    sock: UnixStream,
    channel: u32,
    tag: u32,
    /// Bytes the server asked for and has not got yet.
    requested: Arc<AtomicUsize>,
    /// The connection is gone.
    dead: Arc<AtomicBool>,
}

impl Stream {
    /// Connects and creates a 16-bit stereo playback stream at `rate` Hz
    /// with about `latency_ms` of buffering.
    pub fn open(app: &str, rate: u32, latency_ms: u32) -> io::Result<Stream> {
        let mut last = err("no PulseAudio server socket found");
        let mut sock = None;
        for p in socket_paths() {
            match UnixStream::connect(&p) {
                Ok(s) => {
                    sock = Some(s);
                    break;
                }
                Err(e) => last = err(format!("{p}: {e}")),
            }
        }
        let sock = sock.ok_or(last)?;
        sock.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut s = Stream { sock, channel: 0, tag: 0, requested: Arc::new(AtomicUsize::new(0)), dead: Arc::new(AtomicBool::new(false)) };
        let t = s.next_tag();
        s.send_control(Tags::command(CMD_AUTH, t).u32(PROTOCOL_VERSION).arbitrary(&cookie()))?;
        s.reply(t)?;
        let t = s.next_tag();
        s.send_control(Tags::command(CMD_SET_CLIENT_NAME, t).proplist(&[("application.name", app), ("application.process.binary", "doomrs")]))?;
        s.reply(t)?;
        let bytes_per_sec = rate * 4;
        let tlength = bytes_per_sec * latency_ms / 1000 / 4 * 4;
        let t = s.next_tag();
        let cmd = Tags::command(CMD_CREATE_PLAYBACK_STREAM, t)
            .sample_spec(SAMPLE_S16LE, 2, rate)
            .channel_map(&[1, 2])
            .u32(CONTROL) // sink index: any
            .string_null() // sink name: default
            .u32(u32::MAX) // maxlength
            .boolean(false) // corked
            .u32(tlength)
            .u32(u32::MAX) // prebuf: default
            .u32(u32::MAX) // minreq: default
            .u32(0) // sync id
            .cvolume(&[0x10000, 0x10000])
            .boolean(false) // no_remap
            .boolean(false) // no_remix
            .boolean(false) // fix_format
            .boolean(false) // fix_rate
            .boolean(false) // fix_channels
            .boolean(false) // dont_move
            .boolean(false) // variable_rate
            .boolean(false) // start muted
            .boolean(true) // adjust_latency
            .proplist(&[("media.name", "doomrs"), ("media.role", "game")]);
        s.send_control(cmd)?;
        let r = s.reply(t)?;
        let mut rd = Reader { b: &r, pos: 0 };
        s.channel = rd.u32()?;
        let _sink_input = rd.u32()?;
        s.requested.store(rd.u32()? as usize, Ordering::SeqCst);
        // From now on a thread reads what the server sends.
        s.sock.set_read_timeout(None)?;
        let mut r = Stream {
            sock: s.sock.try_clone()?,
            channel: s.channel,
            tag: 0,
            requested: Arc::clone(&s.requested),
            dead: Arc::clone(&s.dead),
        };
        thread::spawn(move || loop {
            let ok = match r.read_packet() {
                Ok((CONTROL, p)) => r.handle(&p, None).is_ok(),
                Ok(_) => true,
                Err(_) => false,
            };
            if !ok {
                r.dead.store(true, Ordering::SeqCst);
                return;
            }
        });
        Ok(s)
    }

    fn next_tag(&mut self) -> u32 {
        self.tag += 1;
        self.tag
    }

    fn send_control(&mut self, t: Tags) -> io::Result<()> {
        self.sock.write_all(&packet(CONTROL, &t.0))
    }

    /// Reads one packet: (channel, payload).
    fn read_packet(&mut self) -> io::Result<(u32, Vec<u8>)> {
        let mut d = [0u8; 20];
        self.sock.read_exact(&mut d)?;
        let len = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as usize;
        let ch = u32::from_be_bytes([d[4], d[5], d[6], d[7]]);
        if len > 16 << 20 {
            return Err(err("oversized packet from the sound server"));
        }
        let mut p = vec![0u8; len];
        self.sock.read_exact(&mut p)?;
        Ok((ch, p))
    }

    /// Handles a command from the server; returns its reply payload if it
    /// is the reply to `want`.
    fn handle(&mut self, p: &[u8], want: Option<u32>) -> io::Result<Option<Vec<u8>>> {
        let mut rd = Reader { b: p, pos: 0 };
        let cmd = rd.u32()?;
        let tag = rd.u32()?;
        match cmd {
            CMD_REPLY if Some(tag) == want => return Ok(Some(p[rd.pos..].to_vec())),
            CMD_ERROR if Some(tag) == want => {
                let code = rd.u32().unwrap_or(0);
                return Err(err(format!("the sound server refused the request (error {code})")));
            }
            CMD_REQUEST => {
                let ch = rd.u32()?;
                let n = rd.u32()?;
                if ch == self.channel {
                    self.requested.fetch_add(n as usize, Ordering::SeqCst);
                }
            }
            CMD_PLAYBACK_STREAM_KILLED => return Err(err("the sound server killed the stream")),
            _ => {}
        }
        Ok(None)
    }

    fn reply(&mut self, tag: u32) -> io::Result<Vec<u8>> {
        loop {
            let (ch, p) = self.read_packet()?;
            if ch != CONTROL {
                continue;
            }
            if let Some(r) = self.handle(&p, Some(tag))? {
                return Ok(r);
            }
        }
    }

    /// Bytes the server has asked for and not got yet.
    pub fn requested(&self) -> usize {
        self.requested.load(Ordering::SeqCst)
    }

    /// The connection is gone.
    pub fn dead(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }

    /// Sends interleaved stereo samples.
    pub fn write(&mut self, samples: &[i16]) -> io::Result<()> {
        let mut b = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            b.extend_from_slice(&s.to_le_bytes());
        }
        let n = b.len();
        // Only the reader thread adds to it, so this cannot go below zero.
        self.requested.fetch_sub(n.min(self.requested.load(Ordering::SeqCst)), Ordering::SeqCst);
        self.sock.write_all(&packet(self.channel, &b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagstruct_encoding() {
        let t = Tags::command(9, 1).proplist(&[("a", "b")]);
        assert_eq!(
            t.0,
            [b'L', 0, 0, 0, 9, b'L', 0, 0, 0, 1, b'P', b't', b'a', 0, b'L', 0, 0, 0, 2, b'x', 0, 0, 0, 2, b'b', 0, b'N']
        );
        let p = packet(CONTROL, &[1, 2]);
        assert_eq!(&p[..8], &[0, 0, 0, 2, 0xff, 0xff, 0xff, 0xff]);
        assert_eq!(p.len(), 22);
    }
}
