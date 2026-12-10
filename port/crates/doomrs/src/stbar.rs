//! The status bar: `ST_Ticker`, `ST_Drawer`, `ST_Start` and the face of
//! st_stuff.c, with the widgets of st_lib.c. Graphics are drawn to a
//! 320x32 backing screen and copied to the real screen, as the original
//! does; the widgets redraw from that background.

use crate::angle::point_to_angle2;
use crate::tables::{ANG180, ANG45};
use crate::video::{draw_patch, SCREENHEIGHT, SCREENWIDTH};
use crate::wad::{Wad, WadError};
use crate::world::{World, MAXPLAYERS, NUMWEAPONS, WEAPONINFO};

const TICRATE: i32 = 35;

// Palette indices: for damage/bonus red-/gold-shifts.
const STARTREDPALS: i32 = 1;
const STARTBONUSPALS: i32 = 9;
const NUMREDPALS: i32 = 8;
const NUMBONUSPALS: i32 = 4;
// Radiation suit, green shift.
const RADIATIONPAL: i32 = 13;

const ST_HEIGHT: i32 = 32;
const ST_WIDTH: i32 = SCREENWIDTH as i32;
const ST_Y: i32 = SCREENHEIGHT as i32 - ST_HEIGHT;
const ST_X: i32 = 0;
const ST_FX: i32 = 143;

// Number of status faces.
const ST_NUMPAINFACES: i32 = 5;
const ST_NUMSTRAIGHTFACES: i32 = 3;
const ST_NUMTURNFACES: i32 = 2;
const ST_NUMSPECIALFACES: i32 = 3;
const ST_FACESTRIDE: i32 = ST_NUMSTRAIGHTFACES + ST_NUMTURNFACES + ST_NUMSPECIALFACES;
const ST_NUMEXTRAFACES: i32 = 2;
const ST_NUMFACES: i32 = ST_FACESTRIDE * ST_NUMPAINFACES + ST_NUMEXTRAFACES;
const ST_TURNOFFSET: i32 = ST_NUMSTRAIGHTFACES;
const ST_OUCHOFFSET: i32 = ST_TURNOFFSET + ST_NUMTURNFACES;
const ST_EVILGRINOFFSET: i32 = ST_OUCHOFFSET + 1;
const ST_RAMPAGEOFFSET: i32 = ST_EVILGRINOFFSET + 1;
const ST_GODFACE: i32 = ST_NUMPAINFACES * ST_FACESTRIDE;
const ST_DEADFACE: i32 = ST_GODFACE + 1;
const ST_FACESX: i32 = 143;
const ST_FACESY: i32 = 168;
const ST_EVILGRINCOUNT: i32 = 2 * TICRATE;
const ST_STRAIGHTFACECOUNT: i32 = TICRATE / 2;
const ST_TURNCOUNT: i32 = TICRATE;
const ST_RAMPAGEDELAY: i32 = 2 * TICRATE;
const ST_MUCHPAIN: i32 = 20;

const ST_AMMOX: i32 = 44;
const ST_AMMOY: i32 = 171;
const ST_AMMOWIDTH: i32 = 3;
const ST_HEALTHX: i32 = 90;
const ST_HEALTHY: i32 = 171;
const ST_ARMSX: i32 = 111;
const ST_ARMSY: i32 = 172;
const ST_ARMSBGX: i32 = 104;
const ST_ARMSBGY: i32 = 168;
const ST_ARMSXSPACE: i32 = 12;
const ST_ARMSYSPACE: i32 = 10;
const ST_FRAGSX: i32 = 138;
const ST_FRAGSY: i32 = 171;
const ST_FRAGSWIDTH: i32 = 2;
const ST_ARMORX: i32 = 221;
const ST_ARMORY: i32 = 171;
const ST_KEYX: i32 = 239;
const ST_KEYY: [i32; 3] = [171, 181, 191];
const ST_AMMOSX: i32 = 288;
const ST_AMMOSY: [i32; 4] = [173, 179, 191, 185];
const ST_MAXAMMOSX: i32 = 314;
const ST_SMALLWIDTH: i32 = 3;

const CF_GODMODE: i32 = 2;
const PW_INVULNERABILITY: usize = 0;
const PW_STRENGTH: usize = 1;
const PW_IRONFEET: usize = 3;
const AM_NOAMMO: i32 = 5;
/// `largeammo`: means "n/a".
const LARGEAMMO: i32 = 1994;

/// A patch lump.
#[derive(Clone, Debug, Default)]
pub struct Patch(pub Vec<u8>);

impl Patch {
    fn short(&self, at: usize) -> i32 {
        let b = |i: usize| self.0.get(i).copied().unwrap_or(0);
        i32::from(i16::from_le_bytes([b(at), b(at + 1)]))
    }
    pub fn width(&self) -> i32 {
        self.short(0)
    }
    pub fn height(&self) -> i32 {
        self.short(2)
    }
    pub fn leftoffset(&self) -> i32 {
        self.short(4)
    }
    pub fn topoffset(&self) -> i32 {
        self.short(6)
    }
    pub fn load(wad: &mut Wad, name: &[u8]) -> Result<Patch, WadError> {
        let n = wad.get_num_for_name(name)?;
        Ok(Patch(wad.cache_lump_num(n)?.to_vec()))
    }
}

/// `V_CopyRect`.
fn copy_rect(
    srcx: i32,
    srcy: i32,
    source: &[u8],
    width: i32,
    height: i32,
    destx: i32,
    desty: i32,
    dest: &mut [u8],
) -> Result<(), WadError> {
    let (sw, sh) = (SCREENWIDTH as i32, SCREENHEIGHT as i32);
    if srcx < 0
        || srcx + width > sw
        || srcy < 0
        || srcy + height > sh
        || destx < 0
        || destx + width > sw
        || desty < 0
        || desty + height > sh
    {
        return Err(WadError("Bad V_CopyRect".into()));
    }
    for r in 0..height.max(0) {
        let s = ((srcy + r) * sw + srcx) as usize;
        let d = ((desty + r) * sw + destx) as usize;
        let w = width.max(0) as usize;
        // The backing screen is only 32 rows; rows past it read the zone's
        // zero padding at most (never reached with the original's widgets).
        for k in 0..w {
            dest[d + k] = source.get(s + k).copied().unwrap_or(0);
        }
    }
    Ok(())
}

/// Where a number widget reads its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumSrc {
    /// `&plyr->ammo[i]`; 4.. run on into `maxammo`.
    Ammo(usize),
    MaxAmmo(usize),
    Health,
    Armor,
    Frags,
    Large,
}

#[derive(Clone, Copy, Debug)]
struct NumW {
    x: i32,
    y: i32,
    width: i32,
    src: NumSrc,
    /// Which patch set: tall (true) or short.
    tall: bool,
}

#[derive(Clone, Copy, Debug)]
struct MultIcon {
    x: i32,
    y: i32,
    oldinum: i32,
}

/// The status bar's graphics and state.
pub struct StatusBar {
    backing: Vec<u8>,
    sbar: Patch,
    tallnum: Vec<Patch>,
    shortnum: Vec<Patch>,
    tallpercent: Patch,
    keys: Vec<Patch>,
    armsbg: Patch,
    /// `arms[i][0]`: gray numbers (`arms[i][1]` is `shortnum[i + 2]`).
    arms_gray: Vec<Patch>,
    faceback: Patch,
    faces: Vec<Patch>,
    sttminus: Patch,

    firsttime: bool,
    statusbaron: bool,
    stopped: bool,
    clock: u32,
    msgcounter: i32,
    notdeathmatch: bool,
    armson: bool,
    fragson: bool,
    fragscount: i32,
    oldhealth: i32,
    oldweaponsowned: [i32; NUMWEAPONS],
    facecount: i32,
    faceindex: i32,
    keyboxes: [i32; 3],
    randomnumber: i32,
    palette: i32,
    // statics of ST_calcPainOffset and ST_updateFaceWidget
    pain_lastcalc: i32,
    pain_oldhealth: i32,
    lastattackdown: i32,
    priority: i32,

    w_ready: NumW,
    w_frags: NumW,
    w_health: NumW,
    w_armor: NumW,
    w_ammo: [NumW; 4],
    w_maxammo: [NumW; 4],
    w_armsbg_oldval: bool,
    w_arms: [MultIcon; 6],
    w_faces: MultIcon,
    w_keyboxes: [MultIcon; 3],
}

fn num(x: i32, y: i32, width: i32, src: NumSrc, tall: bool) -> NumW {
    NumW { x, y, width, src, tall }
}

fn mult(x: i32, y: i32) -> MultIcon {
    MultIcon { x, y, oldinum: -1 }
}

impl StatusBar {
    /// `ST_Init` (`ST_loadData`) and `STlib_init`: loads the graphics.
    pub fn init(wad: &mut Wad, consoleplayer: usize) -> Result<StatusBar, WadError> {
        let mut tallnum = Vec::new();
        let mut shortnum = Vec::new();
        for i in 0..10 {
            tallnum.push(Patch::load(wad, format!("STTNUM{i}").as_bytes())?);
            shortnum.push(Patch::load(wad, format!("STYSNUM{i}").as_bytes())?);
        }
        let tallpercent = Patch::load(wad, b"STTPRCNT")?;
        let mut keys = Vec::new();
        for i in 0..6 {
            keys.push(Patch::load(wad, format!("STKEYS{i}").as_bytes())?);
        }
        let armsbg = Patch::load(wad, b"STARMS")?;
        let mut arms_gray = Vec::new();
        for i in 0..6 {
            arms_gray.push(Patch::load(wad, format!("STGNUM{}", i + 2).as_bytes())?);
        }
        let faceback = Patch::load(wad, format!("STFB{consoleplayer}").as_bytes())?;
        let sbar = Patch::load(wad, b"STBAR")?;
        let mut faces = Vec::new();
        for i in 0..ST_NUMPAINFACES {
            for j in 0..ST_NUMSTRAIGHTFACES {
                faces.push(Patch::load(wad, format!("STFST{i}{j}").as_bytes())?);
            }
            faces.push(Patch::load(wad, format!("STFTR{i}0").as_bytes())?);
            faces.push(Patch::load(wad, format!("STFTL{i}0").as_bytes())?);
            faces.push(Patch::load(wad, format!("STFOUCH{i}").as_bytes())?);
            faces.push(Patch::load(wad, format!("STFEVL{i}").as_bytes())?);
            faces.push(Patch::load(wad, format!("STFKILL{i}").as_bytes())?);
        }
        faces.push(Patch::load(wad, b"STFGOD0")?);
        faces.push(Patch::load(wad, b"STFDEAD0")?);
        debug_assert_eq!(faces.len() as i32, ST_NUMFACES);
        let sttminus = Patch::load(wad, b"STTMINUS")?;
        Ok(StatusBar {
            backing: vec![0; (ST_WIDTH * ST_HEIGHT) as usize],
            sbar,
            tallnum,
            shortnum,
            tallpercent,
            keys,
            armsbg,
            arms_gray,
            faceback,
            faces,
            sttminus,
            firsttime: true,
            statusbaron: true,
            stopped: true,
            clock: 0,
            msgcounter: 0,
            notdeathmatch: true,
            armson: true,
            fragson: false,
            fragscount: 0,
            oldhealth: -1,
            oldweaponsowned: [0; NUMWEAPONS],
            facecount: 0,
            faceindex: 0,
            keyboxes: [-1; 3],
            randomnumber: 0,
            palette: 0,
            pain_lastcalc: 0,
            pain_oldhealth: -1,
            lastattackdown: -1,
            priority: 0,
            w_ready: num(ST_AMMOX, ST_AMMOY, ST_AMMOWIDTH, NumSrc::Large, true),
            w_frags: num(ST_FRAGSX, ST_FRAGSY, ST_FRAGSWIDTH, NumSrc::Frags, true),
            w_health: num(ST_HEALTHX, ST_HEALTHY, 3, NumSrc::Health, true),
            w_armor: num(ST_ARMORX, ST_ARMORY, 3, NumSrc::Armor, true),
            w_ammo: [0, 1, 2, 3].map(|i| num(ST_AMMOSX, ST_AMMOSY[i], ST_SMALLWIDTH, NumSrc::Ammo(i), false)),
            w_maxammo: [0, 1, 2, 3].map(|i| num(ST_MAXAMMOSX, ST_AMMOSY[i], ST_SMALLWIDTH, NumSrc::MaxAmmo(i), false)),
            w_armsbg_oldval: false,
            w_arms: [0, 1, 2, 3, 4, 5].map(|i| mult(ST_ARMSX + (i % 3) * ST_ARMSXSPACE, ST_ARMSY + (i / 3) * ST_ARMSYSPACE)),
            w_faces: mult(ST_FACESX, ST_FACESY),
            w_keyboxes: [0, 1, 2].map(|i| mult(ST_KEYX, ST_KEYY[i])),
        })
    }

    /// `ST_Start`. Returns true when `ST_Stop` reset the palette to
    /// PLAYPAL's first.
    pub fn start(&mut self, w: &World) -> bool {
        let reset = !self.stopped;
        // ST_initData
        let plyr = &w.players[w.consoleplayer];
        self.firsttime = true;
        self.clock = 0;
        self.statusbaron = true;
        self.faceindex = 0;
        self.palette = -1;
        self.oldhealth = -1;
        self.oldweaponsowned = plyr.weaponowned;
        self.keyboxes = [-1; 3];
        // ST_createWidgets
        let ammo = WEAPONINFO[plyr.readyweapon as usize].ammo;
        self.w_ready.src = NumSrc::Ammo(ammo as usize);
        for i in 0..6 {
            self.w_arms[i].oldinum = -1;
        }
        self.w_faces.oldinum = -1;
        for i in 0..3 {
            self.w_keyboxes[i].oldinum = -1;
        }
        self.w_armsbg_oldval = false;
        self.stopped = false;
        reset
    }

    /// `ST_calcPainOffset`.
    fn calc_pain_offset(&mut self, w: &World) -> i32 {
        let plyr = &w.players[w.consoleplayer];
        let health = plyr.health.min(100);
        if health != self.pain_oldhealth {
            self.pain_lastcalc = ST_FACESTRIDE * (((100 - health) * ST_NUMPAINFACES) / 101);
            self.pain_oldhealth = health;
        }
        self.pain_lastcalc
    }

    /// `ST_updateFaceWidget`.
    fn update_face_widget(&mut self, w: &World) {
        let cp = w.consoleplayer;
        let plyr = &w.players[cp];
        if self.priority < 10 {
            // dead
            if plyr.health == 0 {
                self.priority = 9;
                self.faceindex = ST_DEADFACE;
                self.facecount = 1;
            }
        }
        if self.priority < 9 && plyr.bonuscount != 0 {
            // picking up bonus
            let mut doevilgrin = false;
            for i in 0..NUMWEAPONS {
                if self.oldweaponsowned[i] != plyr.weaponowned[i] {
                    doevilgrin = true;
                    self.oldweaponsowned[i] = plyr.weaponowned[i];
                }
            }
            if doevilgrin {
                // evil grin if just picked up weapon
                self.priority = 8;
                self.facecount = ST_EVILGRINCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_EVILGRINOFFSET;
            }
        }
        let plyr = &w.players[cp];
        if self.priority < 8 && plyr.damagecount != 0 && plyr.attacker.is_some() && plyr.attacker != plyr.mo {
            // being attacked
            self.priority = 7;
            if plyr.health - self.oldhealth > ST_MUCHPAIN {
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_OUCHOFFSET;
            } else {
                let mo = w.mo(plyr.mo.expect("player mobj"));
                let att = w.mo(plyr.attacker.expect("attacker"));
                let badguyangle = point_to_angle2(mo.x, mo.y, att.x, att.y);
                let (diffang, i);
                if badguyangle > mo.angle {
                    // whether right or left
                    diffang = badguyangle.wrapping_sub(mo.angle);
                    i = diffang > ANG180;
                } else {
                    // whether left or right
                    diffang = mo.angle.wrapping_sub(badguyangle);
                    i = diffang <= ANG180;
                } // confusing, aint it?
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w);
                if diffang < ANG45 {
                    // head-on
                    self.faceindex += ST_RAMPAGEOFFSET;
                } else if i {
                    // turn face right
                    self.faceindex += ST_TURNOFFSET;
                } else {
                    // turn face left
                    self.faceindex += ST_TURNOFFSET + 1;
                }
            }
        }
        let plyr = &w.players[cp];
        if self.priority < 7 && plyr.damagecount != 0 {
            // getting hurt because of your own damn stupidity
            if plyr.health - self.oldhealth > ST_MUCHPAIN {
                self.priority = 7;
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_OUCHOFFSET;
            } else {
                self.priority = 6;
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_RAMPAGEOFFSET;
            }
        }
        let plyr = &w.players[cp];
        if self.priority < 6 {
            // rapid firing
            if plyr.attackdown != 0 {
                if self.lastattackdown == -1 {
                    self.lastattackdown = ST_RAMPAGEDELAY;
                } else {
                    self.lastattackdown -= 1;
                    if self.lastattackdown == 0 {
                        self.priority = 5;
                        self.faceindex = self.calc_pain_offset(w) + ST_RAMPAGEOFFSET;
                        self.facecount = 1;
                        self.lastattackdown = 1;
                    }
                }
            } else {
                self.lastattackdown = -1;
            }
        }
        let plyr = &w.players[cp];
        if self.priority < 5 {
            // invulnerability
            if (plyr.cheats & CF_GODMODE) != 0 || plyr.powers[PW_INVULNERABILITY] != 0 {
                self.priority = 4;
                self.faceindex = ST_GODFACE;
                self.facecount = 1;
            }
        }
        // look left or look right if the facecount has timed out
        if self.facecount == 0 {
            self.faceindex = self.calc_pain_offset(w) + (self.randomnumber % 3);
            self.facecount = ST_STRAIGHTFACECOUNT;
            self.priority = 0;
        }
        self.facecount -= 1;
    }

    /// `ST_updateWidgets`.
    fn update_widgets(&mut self, w: &World) {
        let plyr = &w.players[w.consoleplayer];
        let ammo = WEAPONINFO[plyr.readyweapon as usize].ammo;
        self.w_ready.src = if ammo == AM_NOAMMO { NumSrc::Large } else { NumSrc::Ammo(ammo as usize) };
        // update keycard multiple widgets
        for i in 0..3 {
            self.keyboxes[i] = if plyr.cards[i] != 0 { i as i32 } else { -1 };
            if plyr.cards[i + 3] != 0 {
                self.keyboxes[i] = i as i32 + 3;
            }
        }
        // refresh everything if this is him coming back to life
        self.update_face_widget(w);
        let plyr = &w.players[w.consoleplayer];
        // used by the w_armsbg widget
        self.notdeathmatch = w.deathmatch == 0;
        // used by w_arms[] widgets
        self.armson = self.statusbaron && w.deathmatch == 0;
        // used by w_frags widget
        self.fragson = w.deathmatch != 0 && self.statusbaron;
        self.fragscount = 0;
        for i in 0..MAXPLAYERS {
            if i != w.consoleplayer {
                self.fragscount += plyr.frags[i];
            } else {
                self.fragscount -= plyr.frags[i];
            }
        }
        // get rid of chat window if up because of message
        self.msgcounter -= 1;
    }

    /// `ST_Ticker`: draws `st_randomnumber` from `M_Random`.
    pub fn ticker(&mut self, w: &mut World) {
        self.clock = self.clock.wrapping_add(1);
        self.randomnumber = w.rnd.m_random();
        self.update_widgets(w);
        self.oldhealth = w.players[w.consoleplayer].health;
    }

    /// `ST_doPaletteStuff`: the palette to switch to, if it changed.
    fn do_palette_stuff(&mut self, w: &World) -> Option<i32> {
        let plyr = &w.players[w.consoleplayer];
        let mut cnt = plyr.damagecount;
        if plyr.powers[PW_STRENGTH] != 0 {
            // slowly fade the berzerk out
            let bzc = 12 - (plyr.powers[PW_STRENGTH] >> 6);
            if bzc > cnt {
                cnt = bzc;
            }
        }
        let palette = if cnt != 0 {
            ((cnt + 7) >> 3).min(NUMREDPALS - 1) + STARTREDPALS
        } else if plyr.bonuscount != 0 {
            ((plyr.bonuscount + 7) >> 3).min(NUMBONUSPALS - 1) + STARTBONUSPALS
        } else if plyr.powers[PW_IRONFEET] > 4 * 32 || plyr.powers[PW_IRONFEET] & 8 != 0 {
            RADIATIONPAL
        } else {
            0
        };
        if palette != self.palette {
            self.palette = palette;
            return Some(palette);
        }
        None
    }

    fn value(&self, w: &World, src: NumSrc) -> i32 {
        let plyr = &w.players[w.consoleplayer];
        match src {
            NumSrc::Ammo(i) if i < 4 => plyr.ammo[i],
            NumSrc::Ammo(i) => plyr.maxammo.get(i - 4).copied().unwrap_or(0),
            NumSrc::MaxAmmo(i) => plyr.maxammo[i],
            NumSrc::Health => plyr.health,
            NumSrc::Armor => plyr.armorpoints,
            NumSrc::Frags => self.fragscount,
            NumSrc::Large => LARGEAMMO,
        }
    }

    /// `STlib_drawNum`.
    fn draw_num(&self, n: NumW, mut v: i32, screen: &mut [u8]) -> Result<(), WadError> {
        let set = if n.tall { &self.tallnum } else { &self.shortnum };
        let mut numdigits = n.width;
        let wd = set[0].width();
        let h = set[0].height();
        let neg = v < 0;
        if neg {
            if numdigits == 2 && v < -9 {
                v = -9;
            } else if numdigits == 3 && v < -99 {
                v = -99;
            }
            v = -v;
        }
        // clear the area
        let mut x = n.x - numdigits * wd;
        if n.y - ST_Y < 0 {
            return Err(WadError("drawNum: n->y - ST_Y < 0".into()));
        }
        copy_rect(x, n.y - ST_Y, &self.backing, wd * numdigits, h, x, n.y, screen)?;
        // if non-number, do not draw it
        if v == LARGEAMMO {
            return Ok(());
        }
        x = n.x;
        // in the special case of 0, you draw 0
        if v == 0 {
            draw_patch(screen, x - wd, n.y, &set[0].0, false)?;
        }
        // draw the new number
        while v != 0 && numdigits != 0 {
            numdigits -= 1;
            x -= wd;
            draw_patch(screen, x, n.y, &set[(v % 10) as usize].0, false)?;
            v /= 10;
        }
        // draw a minus sign if necessary
        if neg {
            draw_patch(screen, x - 8, n.y, &self.sttminus.0, false)?;
        }
        Ok(())
    }

    /// `STlib_updateMultIcon`.
    fn update_mult_icon(
        backing: &[u8],
        mi: &mut MultIcon,
        on: bool,
        inum: i32,
        p: &dyn Fn(i32) -> Patch,
        refresh: bool,
        screen: &mut [u8],
    ) -> Result<(), WadError> {
        if on && (mi.oldinum != inum || refresh) && inum != -1 {
            if mi.oldinum != -1 {
                let old = p(mi.oldinum);
                let x = mi.x - old.leftoffset();
                let y = mi.y - old.topoffset();
                let w = old.width();
                let h = old.height();
                if y - ST_Y < 0 {
                    return Err(WadError("updateMultIcon: y - ST_Y < 0".into()));
                }
                copy_rect(x, y - ST_Y, backing, w, h, x, y, screen)?;
            }
            draw_patch(screen, mi.x, mi.y, &p(inum).0, false)?;
            mi.oldinum = inum;
        }
        Ok(())
    }

    /// `ST_drawWidgets`.
    fn draw_widgets(&mut self, w: &World, refresh: bool, screen: &mut [u8]) -> Result<(), WadError> {
        // used by w_arms[] widgets
        self.armson = self.statusbaron && w.deathmatch == 0;
        // used by w_frags widget
        self.fragson = w.deathmatch != 0 && self.statusbaron;
        let on = self.statusbaron;
        if on {
            self.draw_num(self.w_ready, self.value(w, self.w_ready.src), screen)?;
        }
        for i in 0..4 {
            if on {
                self.draw_num(self.w_ammo[i], self.value(w, self.w_ammo[i].src), screen)?;
                self.draw_num(self.w_maxammo[i], self.value(w, self.w_maxammo[i].src), screen)?;
            }
        }
        for n in [self.w_health, self.w_armor] {
            // STlib_updatePercent
            if refresh && on {
                draw_patch(screen, n.x, n.y, &self.tallpercent.0, false)?;
            }
            if on {
                self.draw_num(n, self.value(w, n.src), screen)?;
            }
        }
        // STlib_updateBinIcon(&w_armsbg)
        let val = self.notdeathmatch;
        if on && (self.w_armsbg_oldval != val || refresh) {
            let p = &self.armsbg;
            let x = ST_ARMSBGX - p.leftoffset();
            let y = ST_ARMSBGY - p.topoffset();
            if y - ST_Y < 0 {
                return Err(WadError("updateBinIcon: y - ST_Y < 0".into()));
            }
            if val {
                draw_patch(screen, ST_ARMSBGX, ST_ARMSBGY, &p.0, false)?;
            } else {
                copy_rect(x, y - ST_Y, &self.backing, p.width(), p.height(), x, y, screen)?;
            }
            self.w_armsbg_oldval = val;
        }
        let plyr = &w.players[w.consoleplayer];
        for i in 0..6 {
            let inum = plyr.weaponowned[i + 1];
            let gray = self.arms_gray[i].clone();
            let yellow = self.shortnum[i + 2].clone();
            let pick = move |k: i32| if k == 0 { gray.clone() } else { yellow.clone() };
            let mut mi = self.w_arms[i];
            Self::update_mult_icon(&self.backing, &mut mi, self.armson, inum, &pick, refresh, screen)?;
            self.w_arms[i] = mi;
        }
        {
            let faces = &self.faces;
            let pick = |k: i32| faces.get(k as usize).cloned().unwrap_or_default();
            let mut mi = self.w_faces;
            Self::update_mult_icon(&self.backing, &mut mi, on, self.faceindex, &pick, refresh, screen)?;
            self.w_faces = mi;
        }
        for i in 0..3 {
            let keys = &self.keys;
            let pick = |k: i32| keys.get(k as usize).cloned().unwrap_or_default();
            let mut mi = self.w_keyboxes[i];
            Self::update_mult_icon(&self.backing, &mut mi, on, self.keyboxes[i], &pick, refresh, screen)?;
            self.w_keyboxes[i] = mi;
        }
        if self.fragson {
            self.draw_num(self.w_frags, self.fragscount, screen)?;
        }
        Ok(())
    }

    /// `ST_refreshBackground`.
    fn refresh_background(&mut self, w: &World, screen: &mut [u8]) -> Result<(), WadError> {
        if self.statusbaron {
            let mut b = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
            b[..self.backing.len()].copy_from_slice(&self.backing);
            draw_patch(&mut b, ST_X, 0, &self.sbar.0, false)?;
            if w.netgame {
                draw_patch(&mut b, ST_FX, 0, &self.faceback.0, false)?;
            }
            let n = self.backing.len();
            self.backing.copy_from_slice(&b[..n]);
            copy_rect(ST_X, 0, &self.backing, ST_WIDTH, ST_HEIGHT, ST_X, ST_Y, screen)?;
        }
        Ok(())
    }

    /// `ST_Drawer`. Returns the palette to switch to, if it changed.
    pub fn drawer(
        &mut self,
        w: &World,
        fullscreen: bool,
        refresh: bool,
        automapactive: bool,
        screen: &mut [u8],
    ) -> Result<Option<i32>, WadError> {
        self.statusbaron = !fullscreen || automapactive;
        self.firsttime = self.firsttime || refresh;
        // Do red-/gold-shifts from damage/items
        let pal = self.do_palette_stuff(w);
        if self.firsttime {
            // ST_doRefresh
            self.firsttime = false;
            self.refresh_background(w, screen)?;
            self.draw_widgets(w, true, screen)?;
        } else {
            self.draw_widgets(w, false, screen)?;
        }
        Ok(pal)
    }
}
