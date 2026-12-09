//! Reading harness scripts: `read_script` of ref/harness/dg_harness.c,
//! including the way its `fgets`/`sscanf` calls treat odd lines.

#![allow(dead_code)] // the game modes read these later

pub const MODES: [&str; 8] = ["game", "sim", "level", "view", "math", "wad", "patch", "texture"];

#[derive(Clone, Copy, Debug)]
pub struct KeyEv {
    pub tick: i32,
    pub pressed: bool,
    pub key: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct CallEv {
    pub tick: i32,
    pub secret: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Cmd {
    pub fwd: i32,
    pub side: i32,
    pub turn: i32,
    pub buttons: i32,
}

#[derive(Debug, Default)]
pub struct Script {
    /// Index into MODES.
    pub mode: usize,
    /// `<wad-dir>/<iwad>`.
    pub wadpath: Vec<u8>,
    pub args: Vec<Vec<u8>>,
    pub tics: i32,
    pub keys: Vec<KeyEv>,
    pub calls: Vec<CallEv>,
    pub cmds: Vec<Cmd>,
    /// Every other line, verbatim, for the data and view modes.
    pub ops: Vec<Vec<u8>>,
}

/// C `isspace` in the C locale.
pub fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// A cursor over one line that follows `sscanf` directives.
pub struct Scan<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> Scan<'a> {
    pub fn new(s: &'a [u8]) -> Self {
        Scan { s, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    /// A whitespace directive: skips any amount, including none.
    pub fn ws(&mut self) {
        while self.peek().is_some_and(is_space) {
            self.pos += 1;
        }
    }

    /// Ordinary characters must match exactly.
    pub fn lit(&mut self, l: &[u8]) -> bool {
        for &c in l {
            if self.peek() != Some(c) {
                return false;
            }
            self.pos += 1;
        }
        true
    }

    /// `%<width>s`.
    pub fn tok(&mut self, width: usize) -> Option<Vec<u8>> {
        self.ws();
        let start = self.pos;
        while self.pos - start < width && self.peek().is_some_and(|c| !is_space(c)) {
            self.pos += 1;
        }
        if self.pos == start {
            None
        } else {
            Some(self.s[start..self.pos].to_vec())
        }
    }

    /// `%d` (or `%lld`): optional sign and decimal digits.
    pub fn int(&mut self) -> Option<i64> {
        self.ws();
        let save = self.pos;
        let mut neg = false;
        if let Some(c @ (b'+' | b'-')) = self.peek() {
            neg = c == b'-';
            self.pos += 1;
        }
        let start = self.pos;
        let mut v: i64 = 0;
        let mut over = false;
        while let Some(c @ b'0'..=b'9') = self.peek() {
            match v.checked_mul(10).and_then(|x| x.checked_add(i64::from(c - b'0'))) {
                Some(x) => v = x,
                None => over = true,
            }
            self.pos += 1;
        }
        if self.pos == start {
            self.pos = save;
            return None;
        }
        if over {
            return Some(if neg { i64::MIN } else { i64::MAX });
        }
        Some(if neg { -v } else { v })
    }
}

/// `strtol(s, NULL, 0)` as a C `long` (64-bit).
pub fn strtol0(s: &[u8]) -> i64 {
    let mut i = 0;
    while i < s.len() && is_space(s[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut base = 10u32;
    if i < s.len() && s[i] == b'0' {
        if i + 1 < s.len()
            && (s[i + 1] == b'x' || s[i + 1] == b'X')
            && s.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit())
        {
            base = 16;
            i += 2;
        } else {
            base = 8;
        }
    }
    let mut v: u64 = 0;
    let mut over = false;
    while i < s.len() {
        let d = match (s[i] as char).to_digit(base) {
            Some(d) => d,
            None => break,
        };
        match v.checked_mul(u64::from(base)).and_then(|x| x.checked_add(u64::from(d))) {
            Some(x) => v = x,
            None => over = true,
        }
        i += 1;
    }
    if neg {
        if over || v > 1u64 << 63 {
            i64::MIN
        } else {
            0i64.wrapping_sub(v as i64)
        }
    } else if over || v > i64::MAX as u64 {
        i64::MAX
    } else {
        v as i64
    }
}

/// The lines `fgets(line, 512, f)` returns, each cut at its first CR, LF
/// or NUL (`line[strcspn(line, "\r\n")] = 0` on a C string).
fn fgets_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        let mut end = pos;
        while end < data.len() && end - pos < 511 {
            end += 1;
            if data[end - 1] == b'\n' {
                break;
            }
        }
        let chunk = &data[pos..end];
        let cut = chunk.iter().position(|&c| c == b'\r' || c == b'\n' || c == 0).unwrap_or(chunk.len());
        out.push(&chunk[..cut]);
        pos = end;
    }
    out
}

/// `read_script`. `Err` is the message `die()` prints (exit code 2, before
/// the trace file is opened).
pub fn read_script(data: &[u8], waddir: &[u8]) -> Result<Script, &'static str> {
    let mut sc = Script::default();
    let mut mode: i32 = -1;
    for (k, line) in fgets_lines(data).into_iter().enumerate() {
        if k == 0 {
            if line != b"doomrs-script 1" {
                return Err("first line must be 'doomrs-script 1'");
            }
            continue;
        }
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let w = match Scan::new(line).tok(63) {
            Some(w) => w,
            None => continue,
        };
        let after = |lit: &[u8]| -> Option<Scan> {
            let mut s = Scan::new(line);
            if s.lit(lit) {
                s.ws();
                Some(s)
            } else {
                None
            }
        };
        match &w[..] {
            b"mode" => {
                let a = after(b"mode").and_then(|mut s| s.tok(63)).unwrap_or_default();
                for (i, m) in MODES.iter().enumerate() {
                    if m.as_bytes() == &a[..] {
                        mode = i as i32;
                    }
                }
                if mode < 0 {
                    return Err("unknown mode");
                }
            }
            b"iwad" => {
                let a = after(b"iwad").and_then(|mut s| s.tok(63)).unwrap_or_default();
                if a.contains(&b'/') {
                    return Err("iwad must be a bare file name");
                }
                let mut p = waddir.to_vec();
                p.push(b'/');
                p.extend_from_slice(&a);
                p.truncate(4095);
                sc.wadpath = p;
            }
            b"arg" => {
                let a = after(b"arg").and_then(|mut s| s.tok(63)).unwrap_or_default();
                if sc.args.len() >= 60 {
                    return Err("too many args");
                }
                sc.args.push(a);
            }
            b"tics" => {
                if let Some(t) = after(b"tics").and_then(|mut s| s.int()) {
                    sc.tics = t as i32;
                }
            }
            b"key" => {
                let mut s = after(b"key").ok_or("bad key line")?;
                let t = s.int().ok_or("bad key line")?;
                let a = s.tok(63).ok_or("bad key line")?;
                let x = s.int().ok_or("bad key line")?;
                sc.keys.push(KeyEv { tick: t as i32, pressed: a == b"down", key: (x as i32) & 0xff });
            }
            b"call" => {
                let mut s = after(b"call").ok_or("bad call line")?;
                let t = s.int().ok_or("bad call line")?;
                let a = s.tok(63).ok_or("bad call line")?;
                sc.calls.push(CallEv { tick: t as i32, secret: a == b"secretexit" });
            }
            b"cmd" => {
                let mut s = after(b"cmd").ok_or("bad cmd line")?;
                let mut v = [0i32; 5];
                for x in v.iter_mut() {
                    *x = s.int().ok_or("bad cmd line")? as i32;
                }
                let t = v[0];
                if !(0..=1_000_000).contains(&t) {
                    return Err("cmd tic out of range");
                }
                let t = t as usize;
                if t >= sc.cmds.len() {
                    sc.cmds.resize(t + 1, Cmd::default());
                }
                sc.cmds[t] = Cmd { fwd: v[1], side: v[2], turn: v[3], buttons: v[4] };
            }
            _ => sc.ops.push(line.to_vec()),
        }
    }
    if mode < 0 {
        return Err("no mode line");
    }
    if sc.wadpath.is_empty() {
        return Err("no iwad line");
    }
    sc.mode = mode as usize;
    Ok(sc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strtol_bases() {
        assert_eq!(strtol0(b"42"), 42);
        assert_eq!(strtol0(b"-2"), -2);
        assert_eq!(strtol0(b"0x1f"), 31);
        assert_eq!(strtol0(b"010"), 8);
        assert_eq!(strtol0(b"0x"), 0);
        assert_eq!(strtol0(b"12ab"), 12);
        assert_eq!(strtol0(b"99999999999999999999"), i64::MAX);
    }

    #[test]
    fn scanning() {
        let s = read_script(b"doomrs-script 1\nmode wad\niwad x.wad\nname  PLAYPAL \n", b"/w").unwrap();
        assert_eq!(MODES[s.mode], "wad");
        assert_eq!(s.wadpath, b"/w/x.wad");
        assert_eq!(s.ops, vec![b"name  PLAYPAL ".to_vec()]);
        assert!(read_script(b"doomrs-script 1\n  mode wad\niwad x.wad\n", b"/w").is_err());
    }
}
