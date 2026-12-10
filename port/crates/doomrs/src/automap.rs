//! The automap (am_map.c): AM_Responder, AM_Ticker, AM_Drawer and the
//! scale and window bookkeeping behind them.
//!
//! The reference is built with `-fwrapv`: map-coordinate sums wrap.

use crate::cheat::CheatSeq;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::map::MAPBLOCKUNITS;
use crate::stbar::{Patch, ST_HEIGHT};
use crate::tables::{finecosine, finesine, ANGLETOFINESHIFT};
use crate::video::{SCREENHEIGHT, SCREENWIDTH};
use crate::wad::{Wad, WadError};
use crate::world::{World, MAXPLAYERS};

// colours
const REDS: i32 = 256 - 5 * 16;
const REDRANGE: i32 = 16;
const GREENS: i32 = 7 * 16;
const GRAYS: i32 = 6 * 16;
const GRAYSRANGE: i32 = 16;
const BROWNS: i32 = 4 * 16;
const YELLOWS: i32 = 256 - 32 + 7;
const BLACK: i32 = 0;
const WHITE: i32 = 256 - 47;
const BACKGROUND: i32 = BLACK;
const WALLCOLORS: i32 = REDS;
const WALLRANGE: i32 = REDRANGE;
const TSWALLCOLORS: i32 = GRAYS;
const FDWALLCOLORS: i32 = BROWNS;
const CDWALLCOLORS: i32 = YELLOWS;
const THINGCOLORS: i32 = GREENS;
const SECRETWALLCOLORS: i32 = WALLCOLORS;
const GRIDCOLORS: i32 = GRAYS + GRAYSRANGE / 2;
const XHAIRCOLORS: i32 = GRAYS;

const AM_NUMMARKPOINTS: usize = 10;
/// `(fixed_t) (.2*FRACUNIT)`.
const INITSCALEMTOF: Fixed = 13107;
/// How far the window pans per tic, in frame-buffer pixels.
const F_PANINC: i32 = 4;
/// `(int) (1.02*FRACUNIT)`.
const M_ZOOMIN: Fixed = 66846;
/// `(int) (FRACUNIT/1.02)`.
const M_ZOOMOUT: Fixed = 64250;

const PLAYERRADIUS: Fixed = 16 * FRACUNIT;
const ML_SECRET: i16 = 32;
/// `LINE_NEVERSEE` (`ML_DONTDRAW`).
const ML_DONTDRAW: i16 = 128;
const ML_MAPPED: i16 = 256;
const PW_ALLMAP: usize = 4;

// keys (m_controls.c defaults)
const KEY_RIGHTARROW: i32 = 0xae;
const KEY_LEFTARROW: i32 = 0xac;
const KEY_UPARROW: i32 = 0xad;
const KEY_DOWNARROW: i32 = 0xaf;
const KEY_TAB: i32 = 9;
pub const KEY_MAP_TOGGLE: i32 = KEY_TAB;
const KEY_MAP_EAST: i32 = KEY_RIGHTARROW;
const KEY_MAP_WEST: i32 = KEY_LEFTARROW;
const KEY_MAP_NORTH: i32 = KEY_UPARROW;
const KEY_MAP_SOUTH: i32 = KEY_DOWNARROW;
const KEY_MAP_ZOOMIN: i32 = b'=' as i32;
const KEY_MAP_ZOOMOUT: i32 = b'-' as i32;
const KEY_MAP_MAXZOOM: i32 = b'0' as i32;
const KEY_MAP_FOLLOW: i32 = b'f' as i32;
const KEY_MAP_GRID: i32 = b'g' as i32;
const KEY_MAP_MARK: i32 = b'm' as i32;
const KEY_MAP_CLEARMARK: i32 = b'c' as i32;

const AMSTR_FOLLOWON: &str = "Follow Mode ON";
const AMSTR_FOLLOWOFF: &str = "Follow Mode OFF";
const AMSTR_GRIDON: &str = "Grid ON";
const AMSTR_GRIDOFF: &str = "Grid OFF";
const AMSTR_MARKEDSPOT: &str = "Marked Spot";
const AMSTR_MARKSCLEARED: &str = "All Marks Cleared";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FPoint {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FLine {
    a: FPoint,
    b: FPoint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MPoint {
    x: Fixed,
    y: Fixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MLine {
    a: MPoint,
    b: MPoint,
}

const fn ml(ax: Fixed, ay: Fixed, bx: Fixed, by: Fixed) -> MLine {
    MLine { a: MPoint { x: ax, y: ay }, b: MPoint { x: bx, y: by } }
}

/// `R` of the arrows: `(8*PLAYERRADIUS)/7`.
const R: Fixed = (8 * PLAYERRADIUS) / 7;

/// A line drawing of the player pointing right, starting from the middle.
const PLAYER_ARROW: [MLine; 7] = [
    ml(-R + R / 8, 0, R, 0), // -----
    ml(R, 0, R - R / 2, R / 4), // ----->
    ml(R, 0, R - R / 2, -R / 4),
    ml(-R + R / 8, 0, -R - R / 8, R / 4), // >---->
    ml(-R + R / 8, 0, -R - R / 8, -R / 4),
    ml(-R + 3 * R / 8, 0, -R + R / 8, R / 4), // >>--->
    ml(-R + 3 * R / 8, 0, -R + R / 8, -R / 4),
];

const CHEAT_PLAYER_ARROW: [MLine; 16] = [
    ml(-R + R / 8, 0, R, 0), // -----
    ml(R, 0, R - R / 2, R / 6), // ----->
    ml(R, 0, R - R / 2, -R / 6),
    ml(-R + R / 8, 0, -R - R / 8, R / 6), // >----->
    ml(-R + R / 8, 0, -R - R / 8, -R / 6),
    ml(-R + 3 * R / 8, 0, -R + R / 8, R / 6), // >>----->
    ml(-R + 3 * R / 8, 0, -R + R / 8, -R / 6),
    ml(-R / 2, 0, -R / 2, -R / 6), // >>-d--->
    ml(-R / 2, -R / 6, -R / 2 + R / 6, -R / 6),
    ml(-R / 2 + R / 6, -R / 6, -R / 2 + R / 6, R / 4),
    ml(-R / 6, 0, -R / 6, -R / 6), // >>-dd-->
    ml(-R / 6, -R / 6, 0, -R / 6),
    ml(0, -R / 6, 0, R / 4),
    ml(R / 6, R / 4, R / 6, -R / 7), // >>-ddt->
    ml(R / 6, -R / 7, R / 6 + R / 32, -R / 7 - R / 32),
    ml(R / 6 + R / 32, -R / 7 - R / 32, R / 6 + R / 10, -R / 7),
];

// (fixed_t)(k*FRACUNIT), truncated toward zero.
const P867: Fixed = 56819; // .867*R
const P5: Fixed = 32768; // .5*R
const P7: Fixed = 45875; // .7*R

/// `triangle_guy` (unused by the vanilla drawer, kept for completeness).
#[allow(dead_code)]
const TRIANGLE_GUY: [MLine; 3] = [
    ml(-P867, -P5, P867, -P5),
    ml(P867, -P5, 0, FRACUNIT),
    ml(0, FRACUNIT, -P867, -P5),
];

const THINTRIANGLE_GUY: [MLine; 3] = [
    ml(-P5, -P7, FRACUNIT, 0),
    ml(FRACUNIT, 0, -P5, P7),
    ml(-P5, P7, -P5, -P7),
];

/// What `AM_Start` / `AM_Stop` told the status bar with `ST_Responder`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmNotify {
    /// AM_initVariables' `{ ev_keyup, AM_MSGENTERED }`: the status bar
    /// sets `st_gamestate = AutomapState` and `st_firsttime = true`.
    Entered,
    /// AM_Stop's `{ 0, ev_keyup, AM_MSGEXITED, 0 }`: the fields are shifted,
    /// so this is an `ev_keydown` with data1 = 1 and data2 = AM_MSGEXITED.
    /// `ST_Responder` does NOT change st_gamestate; it runs its cheat checks
    /// on `(char) data2` = 0, which resets every partly typed cheat.
    Exited,
}

/// `AM_Responder`'s answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AmResult {
    /// The automap ate the event.
    pub eaten: bool,
    /// `ST_Responder(&st_notify)` calls made (AM_Stop then AM_Start's at
    /// most: AM_Start calls AM_Stop first when not stopped).
    pub notify: Option<AmNotify>,
    /// A second notification (AM_Start after its own AM_Stop).
    pub notify2: Option<AmNotify>,
    /// `viewactive` was set: Some(false) on start, Some(true) on stop.
    pub viewactive: Option<bool>,
}

/// am_map.c's statics.
pub struct Automap {
    pub cheating: i32,
    pub grid: bool,
    pub leveljuststarted: bool,
    /// `automapactive`.
    pub active: bool,
    pub f_x: i32,
    pub f_y: i32,
    pub f_w: i32,
    pub f_h: i32,
    pub lightlev: i32,
    pub amclock: i32,
    m_paninc: MPoint,
    mtof_zoommul: Fixed,
    ftom_zoommul: Fixed,
    pub m_x: Fixed,
    pub m_y: Fixed,
    pub m_x2: Fixed,
    pub m_y2: Fixed,
    pub m_w: Fixed,
    pub m_h: Fixed,
    pub min_x: Fixed,
    pub min_y: Fixed,
    pub max_x: Fixed,
    pub max_y: Fixed,
    pub max_w: Fixed,
    pub max_h: Fixed,
    pub min_w: Fixed,
    pub min_h: Fixed,
    pub min_scale_mtof: Fixed,
    pub max_scale_mtof: Fixed,
    old_m_w: Fixed,
    old_m_h: Fixed,
    old_m_x: Fixed,
    old_m_y: Fixed,
    f_oldloc: MPoint,
    pub scale_mtof: Fixed,
    pub scale_ftom: Fixed,
    /// `plr`: the player represented by the arrow.
    pub plr: usize,
    marknums: Vec<Patch>,
    markpoints: [MPoint; AM_NUMMARKPOINTS],
    pub markpointnum: usize,
    pub followplayer: bool,
    pub cheat_amap: CheatSeq,
    pub stopped: bool,
    /// AM_Start's `lastlevel`, `lastepisode`.
    pub lastlevel: i32,
    pub lastepisode: i32,
    /// AM_Responder's `bigstate`.
    pub bigstate: bool,
}

impl Default for Automap {
    fn default() -> Self {
        Self::new()
    }
}

impl Automap {
    pub fn new() -> Automap {
        Automap {
            cheating: 0,
            grid: false,
            leveljuststarted: true,
            active: false,
            f_x: 0,
            f_y: 0,
            f_w: 0,
            f_h: 0,
            lightlev: 0,
            amclock: 0,
            m_paninc: MPoint::default(),
            mtof_zoommul: 0,
            ftom_zoommul: 0,
            m_x: 0,
            m_y: 0,
            m_x2: 0,
            m_y2: 0,
            m_w: 0,
            m_h: 0,
            min_x: 0,
            min_y: 0,
            max_x: 0,
            max_y: 0,
            max_w: 0,
            max_h: 0,
            min_w: 0,
            min_h: 0,
            min_scale_mtof: 0,
            max_scale_mtof: 0,
            old_m_w: 0,
            old_m_h: 0,
            old_m_x: 0,
            old_m_y: 0,
            f_oldloc: MPoint::default(),
            scale_mtof: INITSCALEMTOF,
            scale_ftom: 0,
            plr: 0,
            marknums: Vec::new(),
            markpoints: [MPoint::default(); AM_NUMMARKPOINTS],
            markpointnum: 0,
            followplayer: true,
            cheat_amap: CheatSeq::new(b"iddt", 0),
            stopped: true,
            lastlevel: -1,
            lastepisode: -1,
            bigstate: false,
        }
    }

    /// `FTOM`.
    fn ftom(&self, x: i32) -> Fixed {
        fixed_mul(x << 16, self.scale_ftom)
    }

    /// `MTOF`.
    fn mtof(&self, x: Fixed) -> i32 {
        fixed_mul(x, self.scale_mtof) >> 16
    }

    /// `CXMTOF`.
    fn cxmtof(&self, x: Fixed) -> i32 {
        self.f_x.wrapping_add(self.mtof(x.wrapping_sub(self.m_x)))
    }

    /// `CYMTOF`.
    fn cymtof(&self, y: Fixed) -> i32 {
        self.f_y.wrapping_add(self.f_h.wrapping_sub(self.mtof(y.wrapping_sub(self.m_y))))
    }

    fn plr_xy(&self, w: &World) -> (Fixed, Fixed, u32) {
        match w.players[self.plr].mo {
            Some(id) => {
                let m = w.mo(id);
                (m.x, m.y, m.angle)
            }
            None => (0, 0, 0),
        }
    }

    /// `AM_activateNewScale`.
    fn activate_new_scale(&mut self) {
        self.m_x = self.m_x.wrapping_add(self.m_w / 2);
        self.m_y = self.m_y.wrapping_add(self.m_h / 2);
        self.m_w = self.ftom(self.f_w);
        self.m_h = self.ftom(self.f_h);
        self.m_x = self.m_x.wrapping_sub(self.m_w / 2);
        self.m_y = self.m_y.wrapping_sub(self.m_h / 2);
        self.m_x2 = self.m_x.wrapping_add(self.m_w);
        self.m_y2 = self.m_y.wrapping_add(self.m_h);
    }

    /// `AM_saveScaleAndLoc`.
    fn save_scale_and_loc(&mut self) {
        self.old_m_x = self.m_x;
        self.old_m_y = self.m_y;
        self.old_m_w = self.m_w;
        self.old_m_h = self.m_h;
    }

    /// `AM_restoreScaleAndLoc`.
    fn restore_scale_and_loc(&mut self, w: &World) {
        self.m_w = self.old_m_w;
        self.m_h = self.old_m_h;
        if !self.followplayer {
            self.m_x = self.old_m_x;
            self.m_y = self.old_m_y;
        } else {
            let (x, y, _) = self.plr_xy(w);
            self.m_x = x.wrapping_sub(self.m_w / 2);
            self.m_y = y.wrapping_sub(self.m_h / 2);
        }
        self.m_x2 = self.m_x.wrapping_add(self.m_w);
        self.m_y2 = self.m_y.wrapping_add(self.m_h);
        // Change the scaling multipliers
        self.scale_mtof = fixed_div(self.f_w << FRACBITS, self.m_w);
        self.scale_ftom = fixed_div(FRACUNIT, self.scale_mtof);
    }

    /// `AM_addMark`.
    fn add_mark(&mut self) {
        self.markpoints[self.markpointnum] =
            MPoint { x: self.m_x.wrapping_add(self.m_w / 2), y: self.m_y.wrapping_add(self.m_h / 2) };
        self.markpointnum = (self.markpointnum + 1) % AM_NUMMARKPOINTS;
    }

    /// `AM_findMinMaxBoundaries`.
    fn find_min_max_boundaries(&mut self, w: &World) {
        self.min_x = i32::MAX;
        self.min_y = i32::MAX;
        self.max_x = -i32::MAX;
        self.max_y = -i32::MAX;
        for v in &w.level.vertexes {
            if v.x < self.min_x {
                self.min_x = v.x;
            } else if v.x > self.max_x {
                self.max_x = v.x;
            }
            if v.y < self.min_y {
                self.min_y = v.y;
            } else if v.y > self.max_y {
                self.max_y = v.y;
            }
        }
        self.max_w = self.max_x.wrapping_sub(self.min_x);
        self.max_h = self.max_y.wrapping_sub(self.min_y);
        self.min_w = 2 * PLAYERRADIUS;
        self.min_h = 2 * PLAYERRADIUS;
        let a = fixed_div(self.f_w << FRACBITS, self.max_w);
        let b = fixed_div(self.f_h << FRACBITS, self.max_h);
        self.min_scale_mtof = if a < b { a } else { b };
        self.max_scale_mtof = fixed_div(self.f_h << FRACBITS, 2 * PLAYERRADIUS);
    }

    /// `AM_changeWindowLoc`.
    fn change_window_loc(&mut self) {
        if self.m_paninc.x != 0 || self.m_paninc.y != 0 {
            self.followplayer = false;
            self.f_oldloc.x = i32::MAX;
        }
        self.m_x = self.m_x.wrapping_add(self.m_paninc.x);
        self.m_y = self.m_y.wrapping_add(self.m_paninc.y);
        if self.m_x.wrapping_add(self.m_w / 2) > self.max_x {
            self.m_x = self.max_x.wrapping_sub(self.m_w / 2);
        } else if self.m_x.wrapping_add(self.m_w / 2) < self.min_x {
            self.m_x = self.min_x.wrapping_sub(self.m_w / 2);
        }
        if self.m_y.wrapping_add(self.m_h / 2) > self.max_y {
            self.m_y = self.max_y.wrapping_sub(self.m_h / 2);
        } else if self.m_y.wrapping_add(self.m_h / 2) < self.min_y {
            self.m_y = self.min_y.wrapping_sub(self.m_h / 2);
        }
        self.m_x2 = self.m_x.wrapping_add(self.m_w);
        self.m_y2 = self.m_y.wrapping_add(self.m_h);
    }

    /// `AM_initVariables` (returns its `ST_Responder` notification).
    fn init_variables(&mut self, w: &World) -> AmNotify {
        self.active = true;
        self.f_oldloc.x = i32::MAX;
        self.amclock = 0;
        self.lightlev = 0;
        self.m_paninc = MPoint::default();
        self.ftom_zoommul = FRACUNIT;
        self.mtof_zoommul = FRACUNIT;
        self.m_w = self.ftom(self.f_w);
        self.m_h = self.ftom(self.f_h);
        // find player to center on initially
        if w.playeringame[w.consoleplayer] {
            self.plr = w.consoleplayer;
        } else {
            self.plr = 0;
            for pnum in 0..MAXPLAYERS {
                if w.playeringame[pnum] {
                    self.plr = pnum;
                    break;
                }
            }
        }
        let (x, y, _) = self.plr_xy(w);
        self.m_x = x.wrapping_sub(self.m_w / 2);
        self.m_y = y.wrapping_sub(self.m_h / 2);
        self.change_window_loc();
        // for saving & restoring
        self.old_m_x = self.m_x;
        self.old_m_y = self.m_y;
        self.old_m_w = self.m_w;
        self.old_m_h = self.m_h;
        // inform the status bar of the change
        AmNotify::Entered
    }

    /// `AM_loadPics`.
    fn load_pics(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let mut v = Vec::with_capacity(10);
        for i in 0..10 {
            v.push(Patch::load(wad, format!("AMMNUM{i}").as_bytes())?);
        }
        self.marknums = v;
        Ok(())
    }

    /// `AM_clearMarks`.
    fn clear_marks(&mut self) {
        for m in self.markpoints.iter_mut() {
            m.x = -1; // means empty
        }
        self.markpointnum = 0;
    }

    /// `AM_LevelInit`.
    fn level_init(&mut self, w: &World) {
        self.leveljuststarted = false;
        self.f_x = 0;
        self.f_y = 0;
        self.f_w = SCREENWIDTH as i32;
        self.f_h = SCREENHEIGHT as i32 - ST_HEIGHT;
        self.clear_marks();
        self.find_min_max_boundaries(w);
        // (int) (0.7*FRACUNIT)
        self.scale_mtof = fixed_div(self.min_scale_mtof, 45875);
        if self.scale_mtof > self.max_scale_mtof {
            self.scale_mtof = self.min_scale_mtof;
        }
        self.scale_ftom = fixed_div(FRACUNIT, self.scale_mtof);
    }

    /// `AM_Stop`.
    pub fn stop(&mut self) -> Option<AmNotify> {
        self.active = false;
        self.stopped = true;
        Some(AmNotify::Exited)
    }

    /// `AM_Start`: the notifications in call order.
    pub fn start(&mut self, w: &World, wad: &mut Wad) -> Result<(Option<AmNotify>, AmNotify), WadError> {
        let first = if !self.stopped { self.stop() } else { None };
        self.stopped = false;
        if self.lastlevel != w.gamemap || self.lastepisode != w.gameepisode {
            self.level_init(w);
            self.lastlevel = w.gamemap;
            self.lastepisode = w.gameepisode;
        }
        let n = self.init_variables(w);
        self.load_pics(wad)?;
        Ok((first, n))
    }

    /// `AM_minOutWindowScale`.
    fn min_out_window_scale(&mut self) {
        self.scale_mtof = self.min_scale_mtof;
        self.scale_ftom = fixed_div(FRACUNIT, self.scale_mtof);
        self.activate_new_scale();
    }

    /// `AM_maxOutWindowScale`.
    fn max_out_window_scale(&mut self) {
        self.scale_mtof = self.max_scale_mtof;
        self.scale_ftom = fixed_div(FRACUNIT, self.scale_mtof);
        self.activate_new_scale();
    }

    fn set_message(&self, w: &mut World, s: String) {
        w.players[self.plr].message = Some(s);
    }

    /// `AM_Responder` for a key event (`keydown`: ev_keydown, else
    /// ev_keyup); `data1` is the key, `data2` the typed character.
    pub fn responder(
        &mut self,
        w: &mut World,
        wad: &mut Wad,
        keydown: bool,
        data1: i32,
        data2: i32,
    ) -> Result<AmResult, WadError> {
        let mut res = AmResult::default();
        let mut rc = false;
        if !self.active {
            if keydown && data1 == KEY_MAP_TOGGLE {
                let (a, b) = self.start(w, wad)?;
                match a {
                    Some(n) => {
                        res.notify = Some(n);
                        res.notify2 = Some(b);
                    }
                    None => res.notify = Some(b),
                }
                res.viewactive = Some(false);
                rc = true;
            }
        } else if keydown {
            rc = true;
            let key = data1;
            if key == KEY_MAP_EAST {
                // pan right
                if !self.followplayer {
                    self.m_paninc.x = self.ftom(F_PANINC);
                } else {
                    rc = false;
                }
            } else if key == KEY_MAP_WEST {
                if !self.followplayer {
                    self.m_paninc.x = self.ftom(F_PANINC).wrapping_neg();
                } else {
                    rc = false;
                }
            } else if key == KEY_MAP_NORTH {
                if !self.followplayer {
                    self.m_paninc.y = self.ftom(F_PANINC);
                } else {
                    rc = false;
                }
            } else if key == KEY_MAP_SOUTH {
                if !self.followplayer {
                    self.m_paninc.y = self.ftom(F_PANINC).wrapping_neg();
                } else {
                    rc = false;
                }
            } else if key == KEY_MAP_ZOOMOUT {
                self.mtof_zoommul = M_ZOOMOUT;
                self.ftom_zoommul = M_ZOOMIN;
            } else if key == KEY_MAP_ZOOMIN {
                self.mtof_zoommul = M_ZOOMIN;
                self.ftom_zoommul = M_ZOOMOUT;
            } else if key == KEY_MAP_TOGGLE {
                self.bigstate = false;
                res.viewactive = Some(true);
                res.notify = self.stop();
            } else if key == KEY_MAP_MAXZOOM {
                self.bigstate = !self.bigstate;
                if self.bigstate {
                    self.save_scale_and_loc();
                    self.min_out_window_scale();
                } else {
                    self.restore_scale_and_loc(w);
                }
            } else if key == KEY_MAP_FOLLOW {
                self.followplayer = !self.followplayer;
                self.f_oldloc.x = i32::MAX;
                let m = if self.followplayer { AMSTR_FOLLOWON } else { AMSTR_FOLLOWOFF };
                self.set_message(w, m.to_string());
            } else if key == KEY_MAP_GRID {
                self.grid = !self.grid;
                let m = if self.grid { AMSTR_GRIDON } else { AMSTR_GRIDOFF };
                self.set_message(w, m.to_string());
            } else if key == KEY_MAP_MARK {
                let m = format!("{} {}", AMSTR_MARKEDSPOT, self.markpointnum);
                self.set_message(w, m);
                self.add_mark();
            } else if key == KEY_MAP_CLEARMARK {
                self.clear_marks();
                self.set_message(w, AMSTR_MARKSCLEARED.to_string());
            } else {
                rc = false;
            }
            // (char) ev->data2
            if w.deathmatch == 0 && self.cheat_amap.check(data2 as u8) {
                rc = false;
                self.cheating = (self.cheating + 1) % 3;
            }
        } else {
            rc = false;
            let key = data1;
            if key == KEY_MAP_EAST || key == KEY_MAP_WEST {
                if !self.followplayer {
                    self.m_paninc.x = 0;
                }
            } else if key == KEY_MAP_NORTH || key == KEY_MAP_SOUTH {
                if !self.followplayer {
                    self.m_paninc.y = 0;
                }
            } else if key == KEY_MAP_ZOOMOUT || key == KEY_MAP_ZOOMIN {
                self.mtof_zoommul = FRACUNIT;
                self.ftom_zoommul = FRACUNIT;
            }
        }
        res.eaten = rc;
        Ok(res)
    }

    /// `AM_changeWindowScale`.
    fn change_window_scale(&mut self) {
        // Change the scaling multipliers
        self.scale_mtof = fixed_mul(self.scale_mtof, self.mtof_zoommul);
        self.scale_ftom = fixed_div(FRACUNIT, self.scale_mtof);
        if self.scale_mtof < self.min_scale_mtof {
            self.min_out_window_scale();
        } else if self.scale_mtof > self.max_scale_mtof {
            self.max_out_window_scale();
        } else {
            self.activate_new_scale();
        }
    }

    /// `AM_doFollowPlayer`.
    fn do_follow_player(&mut self, w: &World) {
        let (x, y, _) = self.plr_xy(w);
        if self.f_oldloc.x != x || self.f_oldloc.y != y {
            self.m_x = self.ftom(self.mtof(x)).wrapping_sub(self.m_w / 2);
            self.m_y = self.ftom(self.mtof(y)).wrapping_sub(self.m_h / 2);
            self.m_x2 = self.m_x.wrapping_add(self.m_w);
            self.m_y2 = self.m_y.wrapping_add(self.m_h);
            self.f_oldloc = MPoint { x, y };
        }
    }

    /// `AM_Ticker`.
    pub fn ticker(&mut self, w: &World) {
        if !self.active {
            return;
        }
        self.amclock += 1;
        if self.followplayer {
            self.do_follow_player(w);
        }
        // Change the zoom if necessary
        if self.ftom_zoommul != FRACUNIT {
            self.change_window_scale();
        }
        // Change x,y location
        if self.m_paninc.x != 0 || self.m_paninc.y != 0 {
            self.change_window_loc();
        }
        // (AM_updateLightLev is commented out in the original)
    }

    /// `AM_clipMline`: Cohen-Sutherland with the original's trivial rejects.
    /// `fl` is AM_drawMline's static line: it keeps partial results.
    fn clip_mline(&self, ml: &MLine, fl: &mut FLine) -> bool {
        const LEFT: i32 = 1;
        const RIGHT: i32 = 2;
        const BOTTOM: i32 = 4;
        const TOP: i32 = 8;
        let (f_w, f_h) = (self.f_w, self.f_h);
        let outcode = |mx: i32, my: i32| -> i32 {
            let mut oc = 0;
            if my < 0 {
                oc |= TOP;
            } else if my >= f_h {
                oc |= BOTTOM;
            }
            if mx < 0 {
                oc |= LEFT;
            } else if mx >= f_w {
                oc |= RIGHT;
            }
            oc
        };
        let mut outcode1 = 0;
        let mut outcode2 = 0;
        // do trivial rejects and outcodes
        if ml.a.y > self.m_y2 {
            outcode1 = TOP;
        } else if ml.a.y < self.m_y {
            outcode1 = BOTTOM;
        }
        if ml.b.y > self.m_y2 {
            outcode2 = TOP;
        } else if ml.b.y < self.m_y {
            outcode2 = BOTTOM;
        }
        if outcode1 & outcode2 != 0 {
            return false; // trivially outside
        }
        if ml.a.x < self.m_x {
            outcode1 |= LEFT;
        } else if ml.a.x > self.m_x2 {
            outcode1 |= RIGHT;
        }
        if ml.b.x < self.m_x {
            outcode2 |= LEFT;
        } else if ml.b.x > self.m_x2 {
            outcode2 |= RIGHT;
        }
        if outcode1 & outcode2 != 0 {
            return false; // trivially outside
        }
        // transform to frame-buffer coordinates.
        fl.a.x = self.cxmtof(ml.a.x);
        fl.a.y = self.cymtof(ml.a.y);
        fl.b.x = self.cxmtof(ml.b.x);
        fl.b.y = self.cymtof(ml.b.y);
        outcode1 = outcode(fl.a.x, fl.a.y);
        outcode2 = outcode(fl.b.x, fl.b.y);
        if outcode1 & outcode2 != 0 {
            return false;
        }
        while outcode1 | outcode2 != 0 {
            // may be partially inside box: find an outside point
            let outside = if outcode1 != 0 { outcode1 } else { outcode2 };
            let tmp;
            // clip to each side
            if outside & TOP != 0 {
                let dy = fl.a.y.wrapping_sub(fl.b.y);
                let dx = fl.b.x.wrapping_sub(fl.a.x);
                tmp = FPoint { x: fl.a.x.wrapping_add(dx.wrapping_mul(fl.a.y).wrapping_div(dy)), y: 0 };
            } else if outside & BOTTOM != 0 {
                let dy = fl.a.y.wrapping_sub(fl.b.y);
                let dx = fl.b.x.wrapping_sub(fl.a.x);
                tmp = FPoint {
                    x: fl.a.x.wrapping_add(dx.wrapping_mul(fl.a.y.wrapping_sub(f_h)).wrapping_div(dy)),
                    y: f_h - 1,
                };
            } else if outside & RIGHT != 0 {
                let dy = fl.b.y.wrapping_sub(fl.a.y);
                let dx = fl.b.x.wrapping_sub(fl.a.x);
                tmp = FPoint {
                    x: f_w - 1,
                    y: fl.a.y.wrapping_add(dy.wrapping_mul((f_w - 1).wrapping_sub(fl.a.x)).wrapping_div(dx)),
                };
            } else if outside & LEFT != 0 {
                let dy = fl.b.y.wrapping_sub(fl.a.y);
                let dx = fl.b.x.wrapping_sub(fl.a.x);
                tmp = FPoint { x: 0, y: fl.a.y.wrapping_add(dy.wrapping_mul(fl.a.x.wrapping_neg()).wrapping_div(dx)) };
            } else {
                tmp = FPoint { x: 0, y: 0 };
            }
            if outside == outcode1 {
                fl.a = tmp;
                outcode1 = outcode(fl.a.x, fl.a.y);
            } else {
                fl.b = tmp;
                outcode2 = outcode(fl.b.x, fl.b.y);
            }
            if outcode1 & outcode2 != 0 {
                return false; // trivially outside
            }
        }
        true
    }

    /// `AM_drawFline`: Bresenham.
    fn draw_fline(&self, fb: &mut [u8], fl: &FLine, color: i32) {
        let (f_w, f_h) = (self.f_w, self.f_h);
        // For debugging only
        if fl.a.x < 0
            || fl.a.x >= f_w
            || fl.a.y < 0
            || fl.a.y >= f_h
            || fl.b.x < 0
            || fl.b.x >= f_w
            || fl.b.y < 0
            || fl.b.y >= f_h
        {
            return;
        }
        let c = color as u8;
        let mut put = |x: i32, y: i32| fb[(y * f_w + x) as usize] = c;
        let dx = fl.b.x - fl.a.x;
        let ax = 2 * dx.abs();
        let sx = if dx < 0 { -1 } else { 1 };
        let dy = fl.b.y - fl.a.y;
        let ay = 2 * dy.abs();
        let sy = if dy < 0 { -1 } else { 1 };
        let mut x = fl.a.x;
        let mut y = fl.a.y;
        if ax > ay {
            let mut d = ay - ax / 2;
            loop {
                put(x, y);
                if x == fl.b.x {
                    return;
                }
                if d >= 0 {
                    y += sy;
                    d -= ax;
                }
                x += sx;
                d += ay;
            }
        } else {
            let mut d = ax - ay / 2;
            loop {
                put(x, y);
                if y == fl.b.y {
                    return;
                }
                if d >= 0 {
                    x += sx;
                    d -= ay;
                }
                y += sy;
                d += ax;
            }
        }
    }

    /// `AM_drawMline`.
    fn draw_mline(&self, fb: &mut [u8], fl: &mut FLine, ml: &MLine, color: i32) {
        if self.clip_mline(ml, fl) {
            self.draw_fline(fb, fl, color); // draws it on frame buffer using fb coords
        }
    }

    /// `AM_drawGrid`.
    fn draw_grid(&self, fb: &mut [u8], fl: &mut FLine, w: &World, color: i32) {
        let unit = MAPBLOCKUNITS << FRACBITS;
        // Figure out start of vertical gridlines
        let mut start = self.m_x;
        let r = start.wrapping_sub(w.level.bmaporgx).wrapping_rem(unit);
        if r != 0 {
            start = start.wrapping_add(unit.wrapping_sub(r));
        }
        let end = self.m_x.wrapping_add(self.m_w);
        // draw vertical gridlines
        let mut l = MLine::default();
        l.a.y = self.m_y;
        l.b.y = self.m_y.wrapping_add(self.m_h);
        let mut x = start;
        while x < end {
            l.a.x = x;
            l.b.x = x;
            self.draw_mline(fb, fl, &l, color);
            x = x.wrapping_add(unit);
        }
        // Figure out start of horizontal gridlines
        let mut start = self.m_y;
        let r = start.wrapping_sub(w.level.bmaporgy).wrapping_rem(unit);
        if r != 0 {
            start = start.wrapping_add(unit.wrapping_sub(r));
        }
        let end = self.m_y.wrapping_add(self.m_h);
        // draw horizontal gridlines
        l.a.x = self.m_x;
        l.b.x = self.m_x.wrapping_add(self.m_w);
        let mut y = start;
        while y < end {
            l.a.y = y;
            l.b.y = y;
            self.draw_mline(fb, fl, &l, color);
            y = y.wrapping_add(unit);
        }
    }

    /// `AM_drawWalls`.
    fn draw_walls(&self, fb: &mut [u8], fl: &mut FLine, w: &World) {
        let lv = &w.level;
        let cheating = self.cheating != 0;
        for line in &lv.lines {
            let v1 = &lv.vertexes[line.v1];
            let v2 = &lv.vertexes[line.v2];
            let l = ml(v1.x, v1.y, v2.x, v2.y);
            if cheating || line.flags & ML_MAPPED != 0 {
                if line.flags & ML_DONTDRAW != 0 && !cheating {
                    continue;
                }
                match line.backsector {
                    None => self.draw_mline(fb, fl, &l, WALLCOLORS + self.lightlev),
                    Some(bs) => {
                        let back = &lv.sectors[bs];
                        let front = &lv.sectors[line.frontsector.unwrap_or(0)];
                        if line.special == 39 {
                            // teleporters
                            self.draw_mline(fb, fl, &l, WALLCOLORS + WALLRANGE / 2);
                        } else if line.flags & ML_SECRET != 0 {
                            // secret door
                            if cheating {
                                self.draw_mline(fb, fl, &l, SECRETWALLCOLORS + self.lightlev);
                            } else {
                                self.draw_mline(fb, fl, &l, WALLCOLORS + self.lightlev);
                            }
                        } else if back.floorheight != front.floorheight {
                            self.draw_mline(fb, fl, &l, FDWALLCOLORS + self.lightlev); // floor level change
                        } else if back.ceilingheight != front.ceilingheight {
                            self.draw_mline(fb, fl, &l, CDWALLCOLORS + self.lightlev); // ceiling level change
                        } else if cheating {
                            self.draw_mline(fb, fl, &l, TSWALLCOLORS + self.lightlev);
                        }
                    }
                }
            } else if w.players[self.plr].powers[PW_ALLMAP] != 0 && line.flags & ML_DONTDRAW == 0 {
                self.draw_mline(fb, fl, &l, GRAYS + 3);
            }
        }
    }

    /// `AM_drawLineCharacter`.
    #[allow(clippy::too_many_arguments)]
    fn draw_line_character(
        &self,
        fb: &mut [u8],
        fl: &mut FLine,
        lineguy: &[MLine],
        scale: Fixed,
        angle: u32,
        color: i32,
        x: Fixed,
        y: Fixed,
    ) {
        let xform = |mut p: MPoint| -> MPoint {
            if scale != 0 {
                p.x = fixed_mul(scale, p.x);
                p.y = fixed_mul(scale, p.y);
            }
            if angle != 0 {
                p = rotate(p, angle);
            }
            p.x = p.x.wrapping_add(x);
            p.y = p.y.wrapping_add(y);
            p
        };
        for g in lineguy {
            let l = MLine { a: xform(g.a), b: xform(g.b) };
            self.draw_mline(fb, fl, &l, color);
        }
    }

    /// `AM_drawPlayers`.
    fn draw_players(&self, fb: &mut [u8], fl: &mut FLine, w: &World) {
        if !w.netgame {
            let (x, y, a) = self.plr_xy(w);
            if self.cheating != 0 {
                self.draw_line_character(fb, fl, &CHEAT_PLAYER_ARROW, 0, a, WHITE, x, y);
            } else {
                self.draw_line_character(fb, fl, &PLAYER_ARROW, 0, a, WHITE, x, y);
            }
            return;
        }
        const THEIR_COLORS: [i32; 4] = [GREENS, GRAYS, BROWNS, REDS];
        for i in 0..MAXPLAYERS {
            let their_color = i;
            let p = &w.players[i];
            if w.deathmatch != 0 && i != self.plr {
                continue;
            }
            if !w.playeringame[i] {
                continue;
            }
            // pw_invisibility
            let color = if p.powers[2] != 0 { 246 } else { THEIR_COLORS[their_color] };
            if let Some(id) = p.mo {
                let m = w.mo(id);
                self.draw_line_character(fb, fl, &PLAYER_ARROW, 0, m.angle, color, m.x, m.y);
            }
        }
    }

    /// `AM_drawThings`.
    fn draw_things(&self, fb: &mut [u8], fl: &mut FLine, w: &World, colors: i32) {
        for s in &w.level.sectors {
            let mut t = s.thinglist;
            while let Some(id) = t {
                let m = w.mo(id);
                self.draw_line_character(
                    fb,
                    fl,
                    &THINTRIANGLE_GUY,
                    16 << FRACBITS,
                    m.angle,
                    colors + self.lightlev,
                    m.x,
                    m.y,
                );
                t = m.snext;
            }
        }
    }

    /// `AM_drawMarks`.
    fn draw_marks(&self, fb: &mut [u8]) -> Result<(), WadError> {
        for i in 0..AM_NUMMARKPOINTS {
            if self.markpoints[i].x != -1 {
                let w = 5; // because something's wrong with the wad, i guess
                let h = 6;
                let fx = self.cxmtof(self.markpoints[i].x);
                let fy = self.cymtof(self.markpoints[i].y);
                if fx >= self.f_x && fx <= self.f_w - w && fy >= self.f_y && fy <= self.f_h - h {
                    if let Some(p) = self.marknums.get(i) {
                        p.draw(fb, fx, fy)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// `AM_Drawer` into the 320x200 screen.
    pub fn drawer(&mut self, screen: &mut [u8], w: &World) -> Result<(), WadError> {
        if !self.active {
            return Ok(());
        }
        // AM_drawMline's static fline_t
        let mut fl = FLine::default();
        // AM_clearFB
        let n = (self.f_w * self.f_h) as usize;
        screen[..n].fill(BACKGROUND as u8);
        if self.grid {
            self.draw_grid(screen, &mut fl, w, GRIDCOLORS);
        }
        self.draw_walls(screen, &mut fl, w);
        self.draw_players(screen, &mut fl, w);
        if self.cheating == 2 {
            self.draw_things(screen, &mut fl, w, THINGCOLORS);
        }
        // AM_drawCrosshair
        screen[((self.f_w * (self.f_h + 1)) / 2) as usize] = XHAIRCOLORS as u8;
        self.draw_marks(screen)
    }
}

/// `AM_rotate`.
fn rotate(p: MPoint, a: u32) -> MPoint {
    let i = (a >> ANGLETOFINESHIFT) as usize;
    let tmpx = fixed_mul(p.x, finecosine(i)).wrapping_sub(fixed_mul(p.y, finesine(i)));
    let y = fixed_mul(p.x, finesine(i)).wrapping_add(fixed_mul(p.y, finecosine(i)));
    MPoint { x: tmpx, y }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn am() -> Automap {
        let mut a = Automap::new();
        a.f_w = 320;
        a.f_h = 168;
        a.m_x = 0;
        a.m_y = 0;
        a.m_w = 320 << 16;
        a.m_h = 168 << 16;
        a.m_x2 = a.m_w;
        a.m_y2 = a.m_h;
        a.scale_mtof = FRACUNIT;
        a.scale_ftom = FRACUNIT;
        a
    }

    #[test]
    fn constants() {
        assert_eq!(R, 1198372);
        assert_eq!(PLAYER_ARROW.len(), 7);
        assert_eq!(CHEAT_PLAYER_ARROW.len(), 16);
        assert_eq!(M_ZOOMIN, (1.02 * 65536.0) as i32);
        assert_eq!(M_ZOOMOUT, (65536.0 / 1.02) as i32);
        assert_eq!(INITSCALEMTOF, (0.2 * 65536.0) as i32);
        assert_eq!(P867, (0.867 * 65536.0) as i32);
        assert_eq!(P7, (0.7 * 65536.0) as i32);
    }

    #[test]
    fn clipping() {
        let a = am();
        let mut fl = FLine::default();
        // fully inside: y flips
        assert!(a.clip_mline(&ml(10 << 16, 10 << 16, 100 << 16, 50 << 16), &mut fl));
        assert_eq!(fl, FLine { a: FPoint { x: 10, y: 158 }, b: FPoint { x: 100, y: 118 } });
        // trivially outside (both above)
        assert!(!a.clip_mline(&ml(0, 200 << 16, 10 << 16, 300 << 16), &mut fl));
        // crossing the left edge
        assert!(a.clip_mline(&ml(-(10 << 16), 10 << 16, 10 << 16, 10 << 16), &mut fl));
        assert_eq!(fl, FLine { a: FPoint { x: 0, y: 158 }, b: FPoint { x: 10, y: 158 } });
        // crossing the top
        assert!(a.clip_mline(&ml(5 << 16, 100 << 16, 5 << 16, 200 << 16), &mut fl));
        assert_eq!(fl, FLine { a: FPoint { x: 5, y: 68 }, b: FPoint { x: 5, y: 0 } });
    }

    #[test]
    fn bresenham() {
        let a = am();
        let mut fb = vec![0u8; 320 * 200];
        a.draw_fline(&mut fb, &FLine { a: FPoint { x: 0, y: 0 }, b: FPoint { x: 4, y: 2 } }, 7);
        let dots: Vec<usize> = (0..fb.len()).filter(|&i| fb[i] == 7).collect();
        assert_eq!(dots, vec![0, 320 + 1, 320 + 2, 640 + 3, 640 + 4]);
    }

    #[test]
    fn map_on_real_level() {
        use crate::game::Game;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let args: Vec<Vec<u8>> =
            ["doomref", "-iwad", path, "-warp", "1"].iter().map(|s| s.as_bytes().to_vec()).collect();
        let mut g = Game::start(wad, path.as_bytes(), &args).unwrap().unwrap();
        let mut a = Automap::new();
        let r = a.responder(&mut g.world, &mut g.wad, true, KEY_MAP_TOGGLE, KEY_MAP_TOGGLE).unwrap();
        assert!(r.eaten && a.active);
        assert_eq!(r.notify, Some(AmNotify::Entered));
        a.cheating = 2;
        a.grid = true;
        for _ in 0..3 {
            a.ticker(&g.world);
        }
        let mut screen = vec![1u8; 320 * 200];
        a.drawer(&mut screen, &g.world).unwrap();
        assert!(screen[..320 * 168].iter().any(|&c| c as i32 == WALLCOLORS));
        assert!(screen[..320 * 168].iter().any(|&c| c as i32 == WHITE));
        assert!(screen[320 * 168..].iter().all(|&c| c == 1));
        // iddt typed while active: not eaten, cheating cycles
        let mut last = AmResult::default();
        for &c in b"iddt" {
            last = a.responder(&mut g.world, &mut g.wad, true, i32::from(c), i32::from(c)).unwrap();
        }
        assert!(!last.eaten);
        assert_eq!(a.cheating, 0);
        let r = a.responder(&mut g.world, &mut g.wad, true, KEY_MAP_TOGGLE, KEY_MAP_TOGGLE).unwrap();
        assert_eq!((r.eaten, r.notify, a.active), (true, Some(AmNotify::Exited), false));
    }
}
