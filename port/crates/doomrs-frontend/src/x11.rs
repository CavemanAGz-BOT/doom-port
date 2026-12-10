//! A small X11 client written against the core protocol over the X
//! server's Unix socket: one window, `PutImage` for the picture, key
//! presses and releases translated to keysyms. Std only, no Xlib.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

/// What the window tells the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A key went down (`true`) or up, as a keysym; `time` is the server
    /// timestamp (autorepeat sends a release and a press with the same one).
    Key { down: bool, keycode: u8, time: u32 },
    /// The window was resized or uncovered: draw everything again.
    Redraw { width: u16, height: u16 },
    /// The window lost the keyboard focus: every key is up.
    FocusOut,
    /// The window manager asked the window to close.
    Close,
    /// The keyboard mapping changed.
    MappingChanged,
    /// The connection is gone.
    Gone,
}

enum Packet {
    Event(Event),
    Reply(Vec<u8>),
    Error(Vec<u8>),
}

pub struct Display {
    sock: UnixStream,
    rx: Receiver<Packet>,
    pending: Vec<Event>,
    id_base: u32,
    next_id: u32,
    root: u32,
    depth: u8,
    bpp: u8,
    msb_first: bool,
    masks: [u32; 3],
    max_request_bytes: usize,
    min_keycode: u8,
    max_keycode: u8,
    keysyms: HashMap<u8, Vec<u32>>,
    wm_delete: u32,
    pub window: u32,
    gc: u32,
    pub width: u16,
    pub height: u16,
    image: Vec<u8>,
}

fn pad4(n: usize) -> usize {
    (4 - n % 4) % 4
}

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Other, msg.into())
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Request builder (little-endian: we open the connection as 'l').
struct Req(Vec<u8>);

impl Req {
    fn new(opcode: u8, data: u8) -> Req {
        Req(vec![opcode, data, 0, 0])
    }
    fn u8(mut self, v: u8) -> Req {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Req {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i16(self, v: i16) -> Req {
        self.u16(v as u16)
    }
    fn u32(mut self, v: u32) -> Req {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bytes(mut self, b: &[u8]) -> Req {
        self.0.extend_from_slice(b);
        let p = pad4(b.len());
        self.0.extend(std::iter::repeat(0).take(p));
        self
    }
    fn done(mut self) -> Vec<u8> {
        let p = pad4(self.0.len());
        self.0.extend(std::iter::repeat(0).take(p));
        let words = (self.0.len() / 4) as u16;
        self.0[2..4].copy_from_slice(&words.to_le_bytes());
        self.0
    }
}

/// `DISPLAY` as (socket path, screen number, display number).
fn parse_display() -> io::Result<(String, usize, String)> {
    let d = std::env::var("DISPLAY").map_err(|_| err("DISPLAY is not set: no X server to open a window on"))?;
    let (host, rest) = d.rsplit_once(':').ok_or_else(|| err(format!("cannot parse DISPLAY={d}")))?;
    if !host.is_empty() && host != "unix" && !host.starts_with('/') {
        return Err(err(format!("DISPLAY={d}: only local X servers (Unix sockets) are supported")));
    }
    let (num, screen) = match rest.split_once('.') {
        Some((n, s)) => (n.to_string(), s.parse().unwrap_or(0)),
        None => (rest.to_string(), 0),
    };
    if host.starts_with('/') {
        // launchd-style DISPLAY=/path/to/socket:0
        return Ok((format!("{host}:{num}"), screen, num));
    }
    Ok((format!("/tmp/.X11-unix/X{num}"), screen, num))
}

/// MIT-MAGIC-COOKIE-1 for this display from the Xauthority file, if any.
fn xauth(display_num: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let path = std::env::var("XAUTHORITY")
        .ok()
        .or_else(|| std::env::var("HOME").ok().map(|h| format!("{h}/.Xauthority")))?;
    let data = std::fs::read(path).ok()?;
    let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let hostname = hostname.trim().as_bytes().to_vec();
    let mut pos = 0;
    let field = |pos: &mut usize| -> Option<Vec<u8>> {
        let n = u16::from_be_bytes([*data.get(*pos)?, *data.get(*pos + 1)?]) as usize;
        let v = data.get(*pos + 2..*pos + 2 + n)?.to_vec();
        *pos += 2 + n;
        Some(v)
    };
    let mut fallback = None;
    while pos + 2 <= data.len() {
        let family = u16::from_be_bytes([data[pos], data[pos + 1]]);
        pos += 2;
        let addr = field(&mut pos)?;
        let num = field(&mut pos)?;
        let name = field(&mut pos)?;
        let cookie = field(&mut pos)?;
        if name != b"MIT-MAGIC-COOKIE-1" || (!num.is_empty() && num != display_num.as_bytes()) {
            continue;
        }
        // FamilyLocal (256) with our host name, or FamilyWild (65535).
        if (family == 256 && addr == hostname) || family == 65535 {
            return Some((name, cookie));
        }
        if family == 256 && fallback.is_none() {
            fallback = Some((name, cookie));
        }
    }
    fallback
}

fn reader(mut sock: UnixStream, tx: mpsc::Sender<Packet>, wm_protocols_delete: u32) {
    let mut buf = [0u8; 32];
    loop {
        if sock.read_exact(&mut buf).is_err() {
            let _ = tx.send(Packet::Event(Event::Gone));
            return;
        }
        let p = match buf[0] & 0x7f {
            0 => Packet::Error(buf.to_vec()),
            1 => {
                let extra = u32le(&buf, 4) as usize * 4;
                let mut v = buf.to_vec();
                v.resize(32 + extra, 0);
                if sock.read_exact(&mut v[32..]).is_err() {
                    let _ = tx.send(Packet::Event(Event::Gone));
                    return;
                }
                Packet::Reply(v)
            }
            2 | 3 => Packet::Event(Event::Key { down: buf[0] & 0x7f == 2, keycode: buf[1], time: u32le(&buf, 4) }),
            10 => Packet::Event(Event::FocusOut),
            12 => Packet::Event(Event::Redraw { width: 0, height: 0 }),
            22 => Packet::Event(Event::Redraw { width: u16le(&buf, 20), height: u16le(&buf, 22) }),
            33 => {
                // ClientMessage: WM_DELETE_WINDOW (format 32, data[0])
                if buf[1] == 32 && u32le(&buf, 12) == wm_protocols_delete {
                    Packet::Event(Event::Close)
                } else {
                    continue;
                }
            }
            34 => Packet::Event(Event::MappingChanged),
            _ => continue,
        };
        if tx.send(p).is_err() {
            return;
        }
    }
}

impl Display {
    /// Connects to `$DISPLAY` and opens a window titled `title`: as large
    /// as the screen (and asking the window manager for full screen) when
    /// `size` is `None`, else `size`.
    pub fn open(title: &str, size: Option<(u16, u16)>) -> io::Result<Display> {
        let (path, screen_num, num) = parse_display()?;
        let mut sock = UnixStream::connect(&path).map_err(|e| err(format!("cannot connect to the X server at {path}: {e}")))?;
        let (aname, adata) = xauth(&num).unwrap_or_default();
        let mut setup = vec![b'l', 0];
        setup.extend_from_slice(&11u16.to_le_bytes());
        setup.extend_from_slice(&0u16.to_le_bytes());
        setup.extend_from_slice(&(aname.len() as u16).to_le_bytes());
        setup.extend_from_slice(&(adata.len() as u16).to_le_bytes());
        setup.extend_from_slice(&[0, 0]);
        setup.extend_from_slice(&aname);
        setup.extend(std::iter::repeat(0).take(pad4(aname.len())));
        setup.extend_from_slice(&adata);
        setup.extend(std::iter::repeat(0).take(pad4(adata.len())));
        sock.write_all(&setup)?;
        let mut head = [0u8; 8];
        sock.read_exact(&mut head)?;
        let mut s = vec![0u8; u16le(&head, 6) as usize * 4];
        sock.read_exact(&mut s)?;
        if head[0] != 1 {
            let n = (head[1] as usize).min(s.len());
            return Err(err(format!("the X server refused the connection: {}", String::from_utf8_lossy(&s[..n]))));
        }
        let id_base = u32le(&s, 4);
        let vendor_len = u16le(&s, 16) as usize;
        let max_request_bytes = u16le(&s, 18) as usize * 4;
        let nscreens = s[20] as usize;
        let nformats = s[21] as usize;
        let msb_first = s[22] == 1;
        let min_keycode = s[26];
        let max_keycode = s[27];
        let mut o = 32 + vendor_len + pad4(vendor_len);
        let mut formats = Vec::new();
        for _ in 0..nformats {
            formats.push((s[o], s[o + 1]));
            o += 8;
        }
        if screen_num >= nscreens {
            return Err(err(format!("the X server has no screen {screen_num}")));
        }
        let mut screen = None;
        for i in 0..nscreens {
            let root = u32le(&s, o);
            let root_size = (u16le(&s, o + 20), u16le(&s, o + 22));
            let root_visual = u32le(&s, o + 32);
            let root_depth = s[o + 38];
            let ndepths = s[o + 39] as usize;
            o += 40;
            let mut masks = None;
            for _ in 0..ndepths {
                let depth = s[o];
                let nvis = u16le(&s, o + 2) as usize;
                o += 8;
                for _ in 0..nvis {
                    if depth == root_depth && u32le(&s, o) == root_visual {
                        masks = Some((s[o + 4], [u32le(&s, o + 8), u32le(&s, o + 12), u32le(&s, o + 16)]));
                    }
                    o += 24;
                }
            }
            if i == screen_num {
                screen = Some((root, root_size, root_visual, root_depth, masks));
            }
        }
        let (root, root_size, _root_visual, depth, masks) = screen.ok_or_else(|| err("no X screen"))?;
        let (class, masks) = masks.ok_or_else(|| err("cannot find the root visual"))?;
        if class != 4 && class != 5 {
            return Err(err("the X screen's visual is not TrueColor"));
        }
        let bpp = formats.iter().find(|f| f.0 == depth).map_or(32, |f| f.1);
        if bpp != 32 && bpp != 16 {
            return Err(err(format!("unsupported X pixel format: depth {depth}, {bpp} bits per pixel")));
        }
        let (width, height) = size.unwrap_or(root_size);
        let rsock = sock.try_clone()?;
        let (tx, rx) = mpsc::channel();
        let mut d = Display {
            sock,
            rx,
            pending: Vec::new(),
            id_base,
            next_id: 1,
            root,
            depth,
            bpp,
            msb_first,
            masks,
            max_request_bytes: if max_request_bytes == 0 { 262_140 } else { max_request_bytes },
            min_keycode,
            max_keycode,
            keysyms: HashMap::new(),
            wm_delete: 0,
            window: 0,
            gc: 0,
            width,
            height,
            image: Vec::new(),
        };
        // Atoms first (synchronously, before the event reader runs).
        let wm_protocols = d.intern_atom_sync(&rsock_ref(&rsock), "WM_PROTOCOLS")?;
        let wm_state = d.intern_atom_sync(&rsock_ref(&rsock), "_NET_WM_STATE")?;
        let wm_fullscreen = d.intern_atom_sync(&rsock_ref(&rsock), "_NET_WM_STATE_FULLSCREEN")?;
        d.wm_delete = d.intern_atom_sync(&rsock_ref(&rsock), "WM_DELETE_WINDOW")?;
        let keymap = d.keyboard_mapping_sync(&rsock_ref(&rsock), min_keycode, max_keycode)?;
        d.keysyms = keymap;
        let wm_delete = d.wm_delete;
        thread::spawn(move || reader(rsock, tx, wm_delete));

        let win = d.new_id();
        d.window = win;
        // CreateWindow: background-pixel 0 (black), event-mask.
        let ev_mask = 0x1 | 0x2 | 0x8000 | 0x20000 | 0x200000; // keys, exposure, structure, focus
        let r = Req::new(1, 0)
            .u32(win)
            .u32(d.root)
            .i16(0)
            .i16(0)
            .u16(width)
            .u16(height)
            .u16(0)
            .u16(1)
            .u32(0)
            .u32(0x2 | 0x800)
            .u32(0)
            .u32(ev_mask)
            .done();
        d.send(&r)?;
        d.set_property(39, 31, 8, title.as_bytes())?; // WM_NAME, STRING
        d.set_property(67, 31, 8, b"doomrs\0doomrs\0")?; // WM_CLASS
        d.set_property(wm_protocols, 4, 32, &wm_delete.to_le_bytes())?; // ATOM
        if size.is_none() {
            d.set_property(wm_state, 4, 32, &wm_fullscreen.to_le_bytes())?;
        }
        let gc = d.new_id();
        d.gc = gc;
        let r = Req::new(55, 0).u32(gc).u32(win).u32(0x10000).u32(0).done(); // graphics-exposures off
        d.send(&r)?;
        d.send(&Req::new(8, 0).u32(win).done())?; // MapWindow
        d.sock.flush()?;
        Ok(d)
    }

    fn new_id(&mut self) -> u32 {
        let id = self.id_base | self.next_id;
        self.next_id += 1;
        id
    }

    fn send(&mut self, r: &[u8]) -> io::Result<()> {
        self.sock.write_all(r)
    }

    /// Reads packets straight from the socket until a reply comes (only
    /// before the reader thread starts).
    fn reply_sync(&mut self, sock: &UnixStream) -> io::Result<Vec<u8>> {
        let mut s = sock;
        loop {
            let mut buf = [0u8; 32];
            s.read_exact(&mut buf)?;
            match buf[0] {
                0 => return Err(err(format!("X error {} during setup", buf[1]))),
                1 => {
                    let extra = u32le(&buf, 4) as usize * 4;
                    let mut v = buf.to_vec();
                    v.resize(32 + extra, 0);
                    s.read_exact(&mut v[32..])?;
                    return Ok(v);
                }
                _ => continue,
            }
        }
    }

    fn intern_atom_sync(&mut self, sock: &UnixStream, name: &str) -> io::Result<u32> {
        let r = Req::new(16, 0).u16(name.len() as u16).u16(0).bytes(name.as_bytes()).done();
        self.send(&r)?;
        let v = self.reply_sync(sock)?;
        Ok(u32le(&v, 8))
    }

    fn keyboard_mapping_sync(&mut self, sock: &UnixStream, min: u8, max: u8) -> io::Result<HashMap<u8, Vec<u32>>> {
        let count = max - min + 1;
        let r = Req::new(101, 0).u8(min).u8(count).u16(0).done();
        self.send(&r)?;
        let v = self.reply_sync(sock)?;
        Ok(parse_keymap(&v, min, count))
    }

    fn set_property(&mut self, prop: u32, ty: u32, format: u8, data: &[u8]) -> io::Result<()> {
        let units = data.len() / (format as usize / 8);
        let r = Req::new(18, 0).u32(self.window).u32(prop).u32(ty).u8(format).u8(0).u16(0).u32(units as u32).bytes(data).done();
        self.send(&r)
    }

    /// The keysym (unshifted) of a keycode.
    pub fn keysym(&self, keycode: u8) -> u32 {
        self.keysyms.get(&keycode).and_then(|v| v.first().copied()).unwrap_or(0)
    }

    /// Events that arrived since the last call, in order.
    pub fn events(&mut self) -> Vec<Event> {
        let mut out = std::mem::take(&mut self.pending);
        loop {
            match self.rx.try_recv() {
                Ok(Packet::Event(e)) => out.push(e),
                Ok(Packet::Reply(v)) => {
                    // only GetKeyboardMapping is asked for after setup
                    if v.len() >= 32 && v[1] > 0 {
                        let n = (v.len() - 32) / 4 / v[1] as usize;
                        self.keysyms = parse_keymap(&v, self.min_keycode, n as u8);
                    }
                }
                Ok(Packet::Error(e)) => eprintln!("doomrs: X error {} (request {})", e[1], e[10]),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    out.push(Event::Gone);
                    break;
                }
            }
        }
        for e in &out {
            if let Event::Redraw { width, height } = *e {
                if width > 0 && height > 0 {
                    self.width = width;
                    self.height = height;
                }
            }
        }
        if out.contains(&Event::MappingChanged) {
            let count = (self.max_keycode - self.min_keycode).saturating_add(1);
            let r = Req::new(101, 0).u8(self.min_keycode).u8(count).u16(0).done();
            let _ = self.send(&r);
        }
        out
    }

    fn pixel(&self, rgb: [u8; 3]) -> u32 {
        let mut p = 0u32;
        for (i, &m) in self.masks.iter().enumerate() {
            if m == 0 {
                continue;
            }
            let shift = m.trailing_zeros();
            let bits = (m >> shift).count_ones();
            let v = u32::from(rgb[i]) >> (8u32.saturating_sub(bits));
            p |= (v << shift) & m;
        }
        p
    }

    /// Clears the window to black.
    pub fn clear(&mut self) -> io::Result<()> {
        let r = Req::new(61, 0).u32(self.window).i16(0).i16(0).u16(0).u16(0).done();
        self.send(&r)?;
        self.sock.flush()
    }

    /// Shows a 320x200 paletted screen, scaled by the largest whole number
    /// that fits the window, centred on black.
    pub fn present(&mut self, screen: &[u8], pal: &[[u8; 3]; 256]) -> io::Result<()> {
        const W: usize = 320;
        const H: usize = 200;
        let k = ((self.width as usize / W).min(self.height as usize / H)).max(1);
        let (iw, ih) = (W * k, H * k);
        let ox = (self.width as i32 - iw as i32) / 2;
        let oy = (self.height as i32 - ih as i32) / 2;
        let bytes = self.bpp as usize / 8;
        let mut lut = [[0u8; 4]; 256];
        for (i, c) in pal.iter().enumerate() {
            let p = self.pixel(*c);
            let b = if self.msb_first { p.to_be_bytes() } else { p.to_le_bytes() };
            lut[i] = if bytes == 4 {
                b
            } else if self.msb_first {
                [b[2], b[3], 0, 0]
            } else {
                [b[0], b[1], 0, 0]
            };
        }
        let row_bytes = iw * bytes; // multiple of 4: 320k * {2,4}
        let mut image = std::mem::take(&mut self.image);
        image.clear();
        image.reserve(row_bytes * ih);
        let mut row = Vec::with_capacity(row_bytes);
        for y in 0..H {
            row.clear();
            for &c in &screen[y * W..y * W + W] {
                let px = &lut[c as usize][..bytes];
                for _ in 0..k {
                    row.extend_from_slice(px);
                }
            }
            for _ in 0..k {
                image.extend_from_slice(&row);
            }
        }
        let rows_per_req = ((self.max_request_bytes - 24) / row_bytes).max(1);
        let mut y = 0;
        while y < ih {
            let n = rows_per_req.min(ih - y);
            let data = &image[y * row_bytes..(y + n) * row_bytes];
            let mut r = Req::new(72, 2)
                .u32(self.window)
                .u32(self.gc)
                .u16(iw as u16)
                .u16(n as u16)
                .i16(ox as i16)
                .i16((oy + y as i32) as i16)
                .u8(0)
                .u8(self.depth)
                .u16(0)
                .0;
            r.extend_from_slice(data);
            let words = (r.len() / 4) as u16;
            r[2..4].copy_from_slice(&words.to_le_bytes());
            self.send(&r)?;
            y += n;
        }
        self.image = image;
        self.sock.flush()
    }
}

fn rsock_ref(s: &UnixStream) -> UnixStream {
    // A second handle for synchronous reads during setup.
    s.try_clone().expect("cloning the X socket")
}

fn parse_keymap(v: &[u8], min: u8, count: u8) -> HashMap<u8, Vec<u32>> {
    let per = v[1] as usize;
    let mut m = HashMap::new();
    if per == 0 {
        return m;
    }
    for i in 0..count as usize {
        let mut syms = Vec::new();
        for j in 0..per {
            let o = 32 + (i * per + j) * 4;
            if o + 4 <= v.len() {
                syms.push(u32le(v, o));
            }
        }
        m.insert(min.wrapping_add(i as u8), syms);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_padded_and_sized() {
        let r = Req::new(16, 0).u16(3).u16(0).bytes(b"abc").done();
        assert_eq!(r.len(), 12);
        assert_eq!(u16le(&r, 2), 3);
    }

    #[test]
    fn keymap_parse() {
        let mut v = vec![1u8, 2, 0, 0];
        v.resize(32, 0);
        for s in [0x61u32, 0x41, 0xff0d, 0] {
            v.extend_from_slice(&s.to_le_bytes());
        }
        let m = parse_keymap(&v, 8, 2);
        assert_eq!(m[&8], vec![0x61, 0x41]);
        assert_eq!(m[&9][0], 0xff0d);
    }
}
