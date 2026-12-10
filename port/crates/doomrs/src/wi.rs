//! The intermission's drawing (wi_stuff.c `WI_Drawer` and the patches of
//! `WI_loadData`), single player. The state it draws is the intermission
//! of finish.rs.

use crate::finish::{Intermission, WiState};
use crate::game::Game;
use crate::stbar::Patch;
use crate::video::{SCREENHEIGHT, SCREENWIDTH};
use crate::wad::WadError;
use crate::world::GameMode;

const WI_TITLEY: i32 = 2;
const SP_STATSX: i32 = 50;
const SP_STATSY: i32 = 50;
const SP_TIMEX: i32 = 16;
const SP_TIMEY: i32 = SCREENHEIGHT as i32 - 32;
const SW: i32 = SCREENWIDTH as i32;
const NUMMAPS: usize = 9;
const NUMCMAPS: i32 = 32;

/// `lnodes`: where each level is on the episode maps.
const LNODES: [[(i32, i32); NUMMAPS]; 3] = [
    [(185, 164), (148, 143), (69, 122), (209, 102), (116, 89), (166, 55), (71, 56), (135, 29), (71, 24)],
    [(254, 25), (97, 50), (188, 64), (128, 78), (214, 92), (133, 130), (208, 136), (148, 140), (235, 158)],
    [(156, 168), (48, 154), (174, 95), (265, 75), (130, 48), (279, 23), (198, 48), (140, 25), (281, 136)],
];

/// The `loc` of every animation of `epsd0animinfo` .. `epsd2animinfo`.
const ANIM_LOC: [&[(i32, i32)]; 3] = [
    &[(224, 104), (184, 160), (112, 136), (72, 112), (88, 96), (64, 48), (192, 40), (136, 16), (80, 16), (64, 24)],
    &[(128, 136), (128, 136), (128, 136), (128, 136), (128, 136), (128, 136), (128, 136), (192, 144), (128, 136)],
    &[(104, 168), (40, 136), (160, 96), (104, 80), (120, 32), (40, 0)],
];

/// The patches `WI_loadData` loads.
struct Pics {
    lnames: Vec<Patch>,
    yah: Vec<Patch>,
    splat: Vec<Patch>,
    num: Vec<Patch>,
    wiminus: Patch,
    percent: Patch,
    finished: Patch,
    entering: Patch,
    kills: Patch,
    sp_secret: Patch,
    items: Patch,
    colon: Patch,
    timepatch: Patch,
    sucks: Patch,
    par: Patch,
    background: Patch,
}

fn load(g: &mut Game, name: &str) -> Result<Patch, WadError> {
    Patch::load(&mut g.wad, name.as_bytes())
}

impl Pics {
    /// `WI_loadData` (single player).
    fn load(g: &mut Game, epsd: i32) -> Result<Pics, WadError> {
        let commercial = g.world.gamemode == GameMode::Commercial;
        let mut lnames = Vec::new();
        let (mut yah, mut splat) = (Vec::new(), Vec::new());
        if commercial {
            for i in 0..NUMCMAPS {
                lnames.push(load(g, &format!("CWILV{i:02}"))?);
            }
        } else {
            for i in 0..NUMMAPS {
                lnames.push(load(g, &format!("WILV{epsd}{i}"))?);
            }
            yah.push(load(g, "WIURH0")?);
            yah.push(load(g, "WIURH1")?);
            splat.push(load(g, "WISPLAT")?);
        }
        let mut num = Vec::new();
        for i in 0..10 {
            num.push(load(g, &format!("WINUM{i}"))?);
        }
        let background = if commercial || (g.world.gamemode == GameMode::Retail && epsd == 3) {
            "INTERPIC".to_string()
        } else {
            format!("WIMAP{epsd}")
        };
        Ok(Pics {
            lnames,
            yah,
            splat,
            wiminus: load(g, "WIMINUS")?,
            num,
            percent: load(g, "WIPCNT")?,
            finished: load(g, "WIF")?,
            entering: load(g, "WIENTER")?,
            kills: load(g, "WIOSTK")?,
            sp_secret: load(g, "WISCRT2")?,
            // single player: WIOSTI whether or not WIOBJ exists
            items: load(g, "WIOSTI")?,
            colon: load(g, "WICOLON")?,
            timepatch: load(g, "WITIME")?,
            sucks: load(g, "WISUCKS")?,
            par: load(g, "WIPAR")?,
            background: load(g, &background)?,
        })
    }
}

/// The animation frame patches `WIA<e><j><i>` (anim 8 of episode 1 uses
/// anim 4's).
fn anim_pic(g: &mut Game, epsd: i32, j: usize, i: i32) -> Result<Patch, WadError> {
    let j = if epsd == 1 && j == 8 { 4 } else { j };
    load(g, &format!("WIA{epsd}{j:02}{i:02}"))
}

/// `WI_drawNum`: returns the x it ended at.
fn draw_num(screen: &mut [u8], p: &Pics, mut x: i32, y: i32, mut n: i32, mut digits: i32) -> Result<i32, WadError> {
    let fontwidth = p.num[0].width();
    if digits < 0 {
        if n == 0 {
            digits = 1;
        } else {
            digits = 0;
            let mut temp = n;
            while temp != 0 {
                temp /= 10;
                digits += 1;
            }
        }
    }
    let neg = n < 0;
    if neg {
        n = n.wrapping_neg();
    }
    // if non-number, do not draw it
    if n == 1994 {
        return Ok(0);
    }
    // draw the new number
    while digits > 0 {
        digits -= 1;
        x -= fontwidth;
        p.num[(n % 10) as usize].draw(screen, x, y)?;
        n /= 10;
    }
    // draw a minus sign if necessary
    if neg {
        x -= 8;
        p.wiminus.draw(screen, x, y)?;
    }
    Ok(x)
}

/// `WI_drawPercent`.
fn draw_percent(screen: &mut [u8], p: &Pics, x: i32, y: i32, pc: i32) -> Result<(), WadError> {
    if pc < 0 {
        return Ok(());
    }
    p.percent.draw(screen, x, y)?;
    draw_num(screen, p, x, y, pc, -1)?;
    Ok(())
}

/// `WI_drawTime`.
fn draw_time(screen: &mut [u8], p: &Pics, mut x: i32, y: i32, t: i32) -> Result<(), WadError> {
    if t < 0 {
        return Ok(());
    }
    if t <= 61 * 59 {
        let mut div = 1;
        loop {
            let n = (t / div) % 60;
            x = draw_num(screen, p, x, y, n, 2)? - p.colon.width();
            div *= 60;
            // draw
            if div == 60 || t / div != 0 {
                p.colon.draw(screen, x, y)?;
            }
            if t / div == 0 {
                break;
            }
        }
    } else {
        // "sucks"
        p.sucks.draw(screen, x - p.sucks.width(), y)?;
    }
    Ok(())
}

impl Intermission {
    /// `WI_Drawer`.
    pub fn drawer(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        let epsd = self.wbs.epsd;
        let p = Pics::load(g, epsd)?;
        match self.state {
            WiState::StatCount => self.draw_stats(g, screen, &p),
            WiState::ShowNextLoc => self.draw_show_next_loc(g, screen, &p),
            WiState::NoState => {
                // WI_drawNoState
                self.snl_pointeron = true;
                self.draw_show_next_loc(g, screen, &p)
            }
        }
    }

    /// `WI_drawAnimatedBack`.
    fn draw_animated_back(&self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        if g.world.gamemode == GameMode::Commercial || self.wbs.epsd > 2 {
            return Ok(());
        }
        let e = self.wbs.epsd as usize;
        for (i, a) in self.anims[e].iter().enumerate() {
            if a.ctr >= 0 {
                let (x, y) = ANIM_LOC[e][i];
                anim_pic(g, self.wbs.epsd, i, a.ctr)?.draw(screen, x, y)?;
            }
        }
        Ok(())
    }

    /// `WI_drawLF`.
    fn draw_lf(&self, g: &Game, screen: &mut [u8], p: &Pics) -> Result<(), WadError> {
        let mut y = WI_TITLEY;
        let last = self.wbs.last;
        if g.world.gamemode != GameMode::Commercial || last < NUMCMAPS {
            let l = &p.lnames[last as usize];
            l.draw(screen, (SW - l.width()) / 2, y)?;
            y += (5 * l.height()) / 4;
            p.finished.draw(screen, (SW - p.finished.width()) / 2, y)?;
        } else if last > NUMCMAPS {
            // a 320x200 patch with no columns: draws nothing
        }
        Ok(())
    }

    /// `WI_drawEL`.
    fn draw_el(&self, screen: &mut [u8], p: &Pics) -> Result<(), WadError> {
        let mut y = WI_TITLEY;
        p.entering.draw(screen, (SW - p.entering.width()) / 2, y)?;
        let l = &p.lnames[self.wbs.next as usize];
        y += (5 * l.height()) / 4;
        l.draw(screen, (SW - l.width()) / 2, y)
    }

    /// `WI_drawOnLnode`.
    fn draw_on_lnode(&self, screen: &mut [u8], n: i32, c: &[Patch]) -> Result<(), WadError> {
        let (lx, ly) = LNODES[self.wbs.epsd as usize][n as usize];
        let mut i = 0;
        let mut fits = false;
        loop {
            let left = lx - c[i].leftoffset();
            let top = ly - c[i].topoffset();
            let right = left + c[i].width();
            let bottom = top + c[i].height();
            if left >= 0 && right < SW && top >= 0 && bottom < SCREENHEIGHT as i32 {
                fits = true;
            } else {
                i += 1;
            }
            // (yah[2] and the word after splat[0] are NULL)
            if fits || i == 2 || i >= c.len() {
                break;
            }
        }
        if fits && i < 2 {
            c[i].draw(screen, lx, ly)?;
        }
        // else: "Could not place patch on level %d" on stdout
        Ok(())
    }

    /// `WI_drawShowNextLoc`.
    fn draw_show_next_loc(&self, g: &mut Game, screen: &mut [u8], p: &Pics) -> Result<(), WadError> {
        p.background.draw(screen, 0, 0)?;
        // draw animated background
        self.draw_animated_back(g, screen)?;
        let commercial = g.world.gamemode == GameMode::Commercial;
        if !commercial {
            if self.wbs.epsd > 2 {
                return self.draw_el(screen, p);
            }
            let last = if self.wbs.last == 8 { self.wbs.next - 1 } else { self.wbs.last };
            // draw a splat on taken cities.
            for i in 0..=last {
                self.draw_on_lnode(screen, i, &p.splat)?;
            }
            // splat the secret level?
            if self.wbs.didsecret {
                self.draw_on_lnode(screen, 8, &p.splat)?;
            }
            // draw flashing ptr
            if self.snl_pointeron {
                self.draw_on_lnode(screen, self.wbs.next, &p.yah)?;
            }
        }
        // draws which level you are entering..
        if !commercial || self.wbs.next != 30 {
            self.draw_el(screen, p)?;
        }
        Ok(())
    }

    /// `WI_drawStats`.
    fn draw_stats(&self, g: &mut Game, screen: &mut [u8], p: &Pics) -> Result<(), WadError> {
        // line height
        let lh = (3 * p.num[0].height()) / 2;
        p.background.draw(screen, 0, 0)?;
        // draw animated background
        self.draw_animated_back(g, screen)?;
        self.draw_lf(g, screen, p)?;
        p.kills.draw(screen, SP_STATSX, SP_STATSY)?;
        draw_percent(screen, p, SW - SP_STATSX, SP_STATSY, self.cnt_kills)?;
        p.items.draw(screen, SP_STATSX, SP_STATSY + lh)?;
        draw_percent(screen, p, SW - SP_STATSX, SP_STATSY + lh, self.cnt_items)?;
        p.sp_secret.draw(screen, SP_STATSX, SP_STATSY + 2 * lh)?;
        draw_percent(screen, p, SW - SP_STATSX, SP_STATSY + 2 * lh, self.cnt_secret)?;
        p.timepatch.draw(screen, SP_TIMEX, SP_TIMEY)?;
        draw_time(screen, p, SW / 2 - SP_TIMEX, SP_TIMEY, self.cnt_time)?;
        if self.wbs.epsd < 3 {
            p.par.draw(screen, SW / 2 + SP_TIMEX, SP_TIMEY)?;
            draw_time(screen, p, SW - SP_TIMEX, SP_TIMEY, self.cnt_par)?;
        }
        Ok(())
    }
}
