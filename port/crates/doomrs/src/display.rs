//! What `D_Display` draws with: the screen (`I_VideoBuffer`, the
//! renderer's), the palette `I_SetPalette` last set (gamma-corrected as
//! i_video.c does), the status bar, the heads-up text, the flat and
//! texture animations, and the screen melt of f_wipe.c with its pixels.

use crate::game::Game;
use crate::hud::Hud;
use crate::random::Random;
use crate::render::{init_pic_anims, Anim, Renderer};
use crate::stbar::StatusBar;
use crate::video::{SCREENHEIGHT, SCREENWIDTH};
use crate::wad::WadError;

/// `gammatable[usegamma]` for `usegamma` 0 (the default).
fn gamma0(c: u8) -> u8 {
    if c < 128 {
        c + 1
    } else {
        c
    }
}

/// The display's state.
pub struct Video {
    pub r: Renderer,
    pub anims: Vec<Anim>,
    pub st: StatusBar,
    pub hu: Hud,
    playpal: Vec<u8>,
    /// The colours of the palette last set, as the harness hashes them.
    pub pal: [[u8; 3]; 256],
    // statics of D_Display
    pub setsizeneeded: bool,
    pub fullscreen: bool,
    pub oldgamestate: i32,
    /// `wipe_scr_start` and `wipe_scr_end`.
    pub wipe_start: Vec<u8>,
    pub wipe_end: Vec<u8>,
}

impl Video {
    /// `R_Init`'s tables, `P_InitPicAnims`, `ST_Init`, `HU_Init` and the
    /// PLAYPAL lump.
    pub fn new(g: &mut Game) -> Result<Video, WadError> {
        let anims = init_pic_anims(&g.rd, &g.wad)?;
        let r = Renderer::new(&g.rd);
        let hu = Hud::init(&mut g.wad)?;
        let st = StatusBar::init(&mut g.wad, g.world.consoleplayer)?;
        let n = g.wad.get_num_for_name(b"PLAYPAL")?;
        let playpal = g.wad.cache_lump_num(n)?.to_vec();
        Ok(Video {
            r,
            anims,
            st,
            hu,
            playpal,
            pal: [[0; 3]; 256],
            setsizeneeded: true,
            fullscreen: false,
            oldgamestate: -1,
            wipe_start: Vec::new(),
            wipe_end: Vec::new(),
        })
    }

    /// `I_SetPalette(PLAYPAL + 768 * n)`.
    pub fn set_palette(&mut self, n: i32) {
        let base = 768 * n.max(0) as usize;
        for i in 0..256 {
            for c in 0..3 {
                // A short PLAYPAL reads the zone's zero padding.
                let b = self.playpal.get(base + i * 3 + c).copied().unwrap_or(0);
                self.pal[i][c] = gamma0(b);
            }
        }
    }

    /// The frame as the harness hashes it: RGB triples, row-major.
    pub fn rgb(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SCREENWIDTH * SCREENHEIGHT * 3);
        for &c in &self.r.screen {
            out.extend_from_slice(&self.pal[c as usize]);
        }
        out
    }
}

/// The melt of f_wipe.c: `wipe_initMelt`, `wipe_doMelt` and
/// `wipe_exitMelt`, on the screen as 16-bit pairs of pixels.
#[derive(Default)]
pub struct Melt {
    go: bool,
    y: Vec<i32>,
    /// `wipe_scr_start` and `wipe_scr_end`, column-major (as shorts).
    start: Vec<u16>,
    end: Vec<u16>,
}

fn to_shorts(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect()
}

/// `wipe_shittyColMajorXform`.
fn col_major(a: &[u16], width: usize, height: usize) -> Vec<u16> {
    let mut dest = vec![0u16; width * height];
    for y in 0..height {
        for x in 0..width {
            dest[x * height + y] = a[y * width + x];
        }
    }
    dest
}

impl Melt {
    /// `wipe_ScreenWipe(wipe_Melt, ...)`: one step of `ticks`; the screen
    /// is `scr`. Returns true when the wipe is done. `start`/`end` are the
    /// screens `wipe_StartScreen`/`wipe_EndScreen` read.
    pub fn screen_wipe(
        &mut self,
        rnd: &mut Random,
        scr: &mut [u8],
        start: &[u8],
        end: &[u8],
        ticks: i32,
    ) -> bool {
        let width = SCREENWIDTH;
        let height = SCREENHEIGHT as i32;
        if !self.go {
            self.go = true;
            // wipe_initMelt
            scr.copy_from_slice(start);
            self.start = col_major(&to_shorts(start), width / 2, height as usize);
            self.end = col_major(&to_shorts(end), width / 2, height as usize);
            // setup initial column positions
            // (y<0 => not ready to scroll yet)
            self.y = vec![0; width];
            self.y[0] = -(rnd.m_random() % 16);
            for i in 1..width {
                let r = (rnd.m_random() % 3) - 1;
                self.y[i] = self.y[i - 1] + r;
                if self.y[i] > 0 {
                    self.y[i] = 0;
                } else if self.y[i] == -16 {
                    self.y[i] = -15;
                }
            }
        }
        // wipe_doMelt
        let mut s16 = to_shorts(scr);
        let mut done = true;
        let w2 = width / 2;
        let mut ticks = ticks;
        while ticks > 0 {
            ticks -= 1;
            for i in 0..w2 {
                let yi = self.y[i];
                if yi < 0 {
                    self.y[i] += 1;
                    done = false;
                } else if yi < height {
                    let mut dy = if yi < 16 { yi + 1 } else { 8 };
                    if yi + dy >= height {
                        dy = height - yi;
                    }
                    let h = height as usize;
                    let mut s = i * h + yi as usize;
                    let mut d = yi as usize * w2 + i;
                    for _ in 0..dy {
                        s16[d] = self.end[s];
                        s += 1;
                        d += w2;
                    }
                    self.y[i] += dy;
                    let yi = self.y[i];
                    let mut s = i * h;
                    let mut d = yi as usize * w2 + i;
                    for _ in 0..(height - yi) {
                        s16[d] = self.start[s];
                        s += 1;
                        d += w2;
                    }
                    done = false;
                }
            }
        }
        for (k, v) in s16.iter().enumerate() {
            let b = v.to_le_bytes();
            scr[2 * k] = b[0];
            scr[2 * k + 1] = b[1];
        }
        if done {
            // wipe_exitMelt
            self.go = false;
            self.y.clear();
            self.start.clear();
            self.end.clear();
        }
        !self.go
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_row0() {
        assert_eq!((gamma0(0), gamma0(127), gamma0(128), gamma0(255)), (1, 128, 128, 255));
    }

    #[test]
    fn melt_ends_on_end_screen() {
        let start = vec![1u8; SCREENWIDTH * SCREENHEIGHT];
        let end: Vec<u8> = (0..SCREENWIDTH * SCREENHEIGHT).map(|i| (i % 251) as u8).collect();
        let mut scr = start.clone();
        let mut m = Melt::default();
        let mut r = Random::new();
        let mut frames = 0;
        while !m.screen_wipe(&mut r, &mut scr, &start, &end, 1) {
            frames += 1;
            assert!(frames < 1000);
        }
        assert_eq!(scr, end);
    }
}
