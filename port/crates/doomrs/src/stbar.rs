//! The status bar: st_stuff.c and st_lib.c (single player), with the
//! cheat codes of `ST_Responder`. The widgets draw straight into the screen and only what changed is
//! redrawn, so the state between frames is kept as the original keeps it.

use crate::angle::point_to_angle2;
use crate::cheat::CheatSeq;
use crate::tables::{ANG180, ANG45};
use crate::video::{draw_patch, SCREENWIDTH};
use crate::wad::{Wad, WadError};
use crate::world::{
    GameMode, GameVersion, World, AM_NOAMMO, CF_GODMODE, CF_NOCLIP, MAXPLAYERS, NUMAMMO, NUMCARDS, NUMWEAPONS,
    PW_INVULNERABILITY, PW_IRONFEET, PW_STRENGTH, WEAPONINFO, WP_CHAINSAW,
};

const TICRATE: i32 = 35;

pub const ST_HEIGHT: i32 = 32;
pub const ST_Y: i32 = 200 - ST_HEIGHT;

const STARTREDPALS: i32 = 1;
const STARTBONUSPALS: i32 = 9;
const NUMREDPALS: i32 = 8;
const NUMBONUSPALS: i32 = 4;
const RADIATIONPAL: i32 = 13;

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

/// A parsed patch header plus its lump bytes.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub data: Vec<u8>,
}

impl Patch {
    pub fn load(wad: &mut Wad, name: &[u8]) -> Result<Patch, WadError> {
        let lump = wad.get_num_for_name(name)?;
        Ok(Patch { data: wad.cache_lump_num(lump)?.to_vec() })
    }

    fn short(&self, at: usize) -> i32 {
        match self.data.get(at..at + 2) {
            Some(b) => i32::from(i16::from_le_bytes([b[0], b[1]])),
            None => 0,
        }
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

    /// `V_DrawPatch`.
    pub fn draw(&self, screen: &mut [u8], x: i32, y: i32) -> Result<(), WadError> {
        draw_patch(screen, x, y, &self.data, false)
    }
}

/// `V_CopyRect` (with its RANGECHECK test) from a 320-wide `src` to `dest`.
#[allow(clippy::too_many_arguments)]
pub fn copy_rect(
    dest: &mut [u8],
    src: &[u8],
    srcx: i32,
    srcy: i32,
    width: i32,
    height: i32,
    destx: i32,
    desty: i32,
) -> Result<(), WadError> {
    let (sw, sh) = (SCREENWIDTH as i32, 200);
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
    for row in 0..height {
        let s = ((srcy + row) * sw + srcx) as usize;
        let d = ((desty + row) * sw + destx) as usize;
        let w = width as usize;
        // The backing screen is only ST_HEIGHT rows: rows past it read
        // whatever follows it in the zone; the status bar never asks.
        for k in 0..w {
            dest[d + k] = src.get(s + k).copied().unwrap_or(0);
        }
    }
    Ok(())
}

/// What `w_ready.num` points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadyNum {
    /// `largeammo` (1994, "n/a").
    Large,
    /// `&plyr->ammo[i]`; 4 and up run on into `maxammo`.
    Ammo(usize),
}

/// The patches of `ST_loadGraphics`.
#[derive(Clone, Debug, Default)]
struct Graphics {
    sbar: Patch,
    tallnum: Vec<Patch>,
    tallpercent: Patch,
    shortnum: Vec<Patch>,
    keys: Vec<Patch>,
    faces: Vec<Patch>,
    armsbg: Patch,
    /// `arms[i][0]`; `arms[i][1]` is `shortnum[i + 2]`.
    arms: Vec<Patch>,
    sttminus: Patch,
}

/// `st_multicon_t` without its pointers.
#[derive(Clone, Copy, Debug)]
struct MultIcon {
    x: i32,
    y: i32,
    oldinum: i32,
}

/// The status bar's state.
#[derive(Clone, Debug)]
pub struct StatusBar {
    gfx: Graphics,
    backing: Vec<u8>,
    /// `lu_palette`'s PLAYPAL bytes.
    playpal: Vec<u8>,
    firsttime: bool,
    statusbaron: bool,
    stopped: bool,
    clock: u32,
    faceindex: i32,
    facecount: i32,
    oldhealth: i32,
    oldweaponsowned: [i32; NUMWEAPONS],
    keyboxes: [i32; 3],
    randomnumber: i32,
    fragscount: i32,
    notdeathmatch: bool,
    armson: bool,
    fragson: bool,
    palette: i32,
    ready: ReadyNum,
    /// Statics of `ST_calcPainOffset` and `ST_updateFaceWidget`.
    lastcalc: i32,
    calc_oldhealth: i32,
    lastattackdown: i32,
    priority: i32,
    // st_binicon_t w_armsbg
    armsbg_oldval: bool,
    arms: [MultIcon; 6],
    faces: MultIcon,
    keys: [MultIcon; 3],
    cheats: Cheats,
}

/// The cheat sequences of st_stuff.c.
#[derive(Clone, Debug)]
struct Cheats {
    mus: CheatSeq,
    god: CheatSeq,
    ammo: CheatSeq,
    ammonokey: CheatSeq,
    noclip: CheatSeq,
    commercial_noclip: CheatSeq,
    powerup: [CheatSeq; 7],
    choppers: CheatSeq,
    clev: CheatSeq,
    mypos: CheatSeq,
}

impl Cheats {
    fn new() -> Cheats {
        Cheats {
            mus: CheatSeq::new(b"idmus", 2),
            god: CheatSeq::new(b"iddqd", 0),
            ammo: CheatSeq::new(b"idkfa", 0),
            ammonokey: CheatSeq::new(b"idfa", 0),
            noclip: CheatSeq::new(b"idspispopd", 0),
            commercial_noclip: CheatSeq::new(b"idclip", 0),
            powerup: [
                CheatSeq::new(b"idbeholdv", 0),
                CheatSeq::new(b"idbeholds", 0),
                CheatSeq::new(b"idbeholdi", 0),
                CheatSeq::new(b"idbeholdr", 0),
                CheatSeq::new(b"idbeholda", 0),
                CheatSeq::new(b"idbeholdl", 0),
                CheatSeq::new(b"idbehold", 0),
            ],
            choppers: CheatSeq::new(b"idchoppers", 0),
            clev: CheatSeq::new(b"idclev", 2),
            mypos: CheatSeq::new(b"idmypos", 0),
        }
    }
}

/// What a cheat asks of the rest of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheatAction {
    /// `S_ChangeMusic(musnum, 1)`.
    ChangeMusic(i32),
    /// `G_DeferedInitNew(skill, episode, map)`.
    InitNew(i32, i32, i32),
}

const AM_MSGHEADER: i32 = ((b'a' as i32) << 24) + ((b'm' as i32) << 16);
const AM_MSGENTERED: i32 = AM_MSGHEADER | ((b'e' as i32) << 8);
const AM_MSGEXITED: i32 = AM_MSGHEADER | ((b'x' as i32) << 8);

/// An event as `ST_Responder` sees it.
#[derive(Clone, Copy, Debug)]
pub struct StEvent {
    pub keydown: bool,
    pub data1: i32,
    pub data2: i32,
}

impl StEvent {
    /// AM_Start's `st_notify`: `{ ev_keyup, AM_MSGENTERED, 0, 0 }`.
    pub const AM_ENTERED: StEvent = StEvent { keydown: false, data1: AM_MSGENTERED, data2: 0 };
    /// AM_Stop's `st_notify`, `{ 0, ev_keyup, AM_MSGEXITED, 0 }`: its
    /// fields are shifted, so the status bar sees a key-down of key 1
    /// typing character `(char) AM_MSGEXITED`.
    pub const AM_EXITED: StEvent = StEvent { keydown: true, data1: 1, data2: AM_MSGEXITED };
}

/// A palette change for `I_SetPalette`: the PLAYPAL palette number.
pub type PaletteChange = Option<i32>;

impl StatusBar {
    /// `ST_Init`.
    pub fn init(wad: &mut Wad) -> Result<StatusBar, WadError> {
        let lu_palette = wad.get_num_for_name(b"PLAYPAL")?;
        let playpal = wad.cache_lump_num(lu_palette)?.to_vec();
        let mut g = Graphics::default();
        for i in 0..10 {
            g.tallnum.push(Patch::load(wad, format!("STTNUM{i}").as_bytes())?);
            g.shortnum.push(Patch::load(wad, format!("STYSNUM{i}").as_bytes())?);
        }
        g.tallpercent = Patch::load(wad, b"STTPRCNT")?;
        for i in 0..6 {
            g.keys.push(Patch::load(wad, format!("STKEYS{i}").as_bytes())?);
        }
        g.armsbg = Patch::load(wad, b"STARMS")?;
        for i in 0..6 {
            g.arms.push(Patch::load(wad, format!("STGNUM{}", i + 2).as_bytes())?);
        }
        // faceback (STFB<consoleplayer>) is only drawn in net games.
        g.sbar = Patch::load(wad, b"STBAR")?;
        for i in 0..ST_NUMPAINFACES {
            for j in 0..ST_NUMSTRAIGHTFACES {
                g.faces.push(Patch::load(wad, format!("STFST{i}{j}").as_bytes())?);
            }
            g.faces.push(Patch::load(wad, format!("STFTR{i}0").as_bytes())?);
            g.faces.push(Patch::load(wad, format!("STFTL{i}0").as_bytes())?);
            g.faces.push(Patch::load(wad, format!("STFOUCH{i}").as_bytes())?);
            g.faces.push(Patch::load(wad, format!("STFEVL{i}").as_bytes())?);
            g.faces.push(Patch::load(wad, format!("STFKILL{i}").as_bytes())?);
        }
        g.faces.push(Patch::load(wad, b"STFGOD0")?);
        g.faces.push(Patch::load(wad, b"STFDEAD0")?);
        debug_assert_eq!(g.faces.len() as i32, ST_NUMFACES);
        g.sttminus = Patch::load(wad, b"STTMINUS")?;
        let mi = |x, y| MultIcon { x, y, oldinum: -1 };
        Ok(StatusBar {
            gfx: g,
            backing: vec![0; SCREENWIDTH * ST_HEIGHT as usize],
            playpal,
            firsttime: true,
            statusbaron: true,
            stopped: true,
            clock: 0,
            faceindex: 0,
            facecount: 0,
            oldhealth: -1,
            oldweaponsowned: [0; NUMWEAPONS],
            keyboxes: [-1; 3],
            randomnumber: 0,
            fragscount: 0,
            notdeathmatch: true,
            armson: true,
            fragson: false,
            palette: 0,
            ready: ReadyNum::Ammo(0),
            lastcalc: 0,
            calc_oldhealth: -1,
            lastattackdown: -1,
            priority: 0,
            armsbg_oldval: false,
            arms: [0, 1, 2, 3, 4, 5].map(|i| mi(111 + (i % 3) * 12, 172 + (i / 3) * 10)),
            faces: mi(ST_FACESX, ST_FACESY),
            keys: [mi(239, 171), mi(239, 181), mi(239, 191)],
            cheats: Cheats::new(),
        })
    }

    /// The PLAYPAL bytes of palette `n`.
    pub fn playpal(&self, n: i32) -> &[u8] {
        let at = n as usize * 768;
        &self.playpal[at..at + 768]
    }

    fn ready_for(w: &World, pn: usize) -> ReadyNum {
        let a = WEAPONINFO[w.players[pn].readyweapon as usize].ammo;
        ReadyNum::Ammo(a as usize)
    }

    /// `ST_Start` (`ST_Stop`, `ST_initData`, `ST_createWidgets`), with the
    /// console player's `weaponowned` when `P_SpawnPlayer` called it.
    /// Returns the palette `ST_Stop` sets.
    pub fn start(&mut self, w: &World, weaponowned: [i32; NUMWEAPONS]) -> PaletteChange {
        let mut pal = None;
        if !self.stopped {
            // ST_Stop
            pal = Some(0);
            self.stopped = true;
        }
        // ST_initData
        self.firsttime = true;
        self.clock = 0;
        self.statusbaron = true;
        self.faceindex = 0;
        self.palette = -1;
        self.oldhealth = -1;
        self.oldweaponsowned = weaponowned;
        self.keyboxes = [-1; 3];
        // ST_createWidgets
        self.ready = Self::ready_for(w, w.consoleplayer);
        self.armsbg_oldval = false;
        for a in self.arms.iter_mut() {
            a.oldinum = -1;
        }
        self.faces.oldinum = -1;
        for k in self.keys.iter_mut() {
            k.oldinum = -1;
        }
        self.stopped = false;
        pal
    }

    /// `ST_Responder` (it never eats an event).
    pub fn responder(&mut self, w: &mut World, ev: StEvent) -> Option<CheatAction> {
        let pn = w.consoleplayer;
        let mut action = None;
        // Filter automap on/off.
        if !ev.keydown && (ev.data1 as u32 & 0xffff_0000) == AM_MSGHEADER as u32 {
            if ev.data1 == AM_MSGENTERED {
                // st_gamestate = AutomapState
                self.firsttime = true;
            }
            // AM_MSGEXITED: st_gamestate = FirstPersonState
            return None;
        }
        if !ev.keydown {
            return None;
        }
        // cht_CheckCheat takes a char
        let key = ev.data2 as u8;
        let c = &mut self.cheats;
        if !w.netgame && w.gameskill != 4 {
            if c.god.check(key) {
                // 'dqd' cheat for toggleable god mode
                let p = &mut w.players[pn];
                p.cheats ^= CF_GODMODE;
                if p.cheats & CF_GODMODE != 0 {
                    if let Some(mo) = p.mo {
                        w.mo_mut(mo).health = 100;
                    }
                    let p = &mut w.players[pn];
                    p.health = 100;
                    p.message = Some("Degreelessness Mode On".into());
                } else {
                    p.message = Some("Degreelessness Mode Off".into());
                }
            } else if c.ammonokey.check(key) {
                // 'fa' cheat for killer fucking arsenal
                let p = &mut w.players[pn];
                p.armorpoints = 200;
                p.armortype = 2;
                p.weaponowned = [1; NUMWEAPONS];
                for i in 0..NUMAMMO {
                    p.ammo[i] = p.maxammo[i];
                }
                p.message = Some("Ammo (no keys) Added".into());
            } else if c.ammo.check(key) {
                // 'kfa' cheat for key full ammo
                let p = &mut w.players[pn];
                p.armorpoints = 200;
                p.armortype = 2;
                p.weaponowned = [1; NUMWEAPONS];
                for i in 0..NUMAMMO {
                    p.ammo[i] = p.maxammo[i];
                }
                p.cards = [1; NUMCARDS];
                p.message = Some("Very Happy Ammo Added".into());
            } else if c.mus.check(key) {
                // 'mus' cheat for changing music
                let buf = c.mus.param();
                let (b0, b1) = (i32::from(buf[0] as i8), i32::from(buf[1] as i8));
                let mut msg = "Music Change";
                if w.gamemode == GameMode::Commercial || w.gameversion < GameVersion::Ultimate {
                    let musnum = crate::sounds::MUS_RUNNIN + (b0 - 48) * 10 + b1 - 48 - 1;
                    if (b0 - 48) * 10 + b1 - 48 > 35 {
                        msg = "IMPOSSIBLE SELECTION";
                    } else {
                        action = Some(CheatAction::ChangeMusic(musnum));
                    }
                } else {
                    let musnum = crate::sounds::MUS_E1M1 + (b0 - 49) * 9 + (b1 - 49);
                    if (b0 - 49) * 9 + b1 - 49 > 31 {
                        msg = "IMPOSSIBLE SELECTION";
                    } else {
                        action = Some(CheatAction::ChangeMusic(musnum));
                    }
                }
                w.players[pn].message = Some(msg.into());
            } else if (w.gamemode != GameMode::Commercial && c.noclip.check(key))
                || (w.gamemode == GameMode::Commercial && c.commercial_noclip.check(key))
            {
                // Noclip cheat: idspispopd for Doom 1, idclip for the others
                let p = &mut w.players[pn];
                p.cheats ^= CF_NOCLIP;
                p.message =
                    Some(if p.cheats & CF_NOCLIP != 0 { "No Clipping Mode ON" } else { "No Clipping Mode OFF" }.into());
            }
            // 'behold?' power-up cheats
            for i in 0..6 {
                if self.cheats.powerup[i].check(key) {
                    if w.players[pn].powers[i] == 0 {
                        w.give_power(pn, i);
                    } else if i != PW_STRENGTH {
                        w.players[pn].powers[i] = 1;
                    } else {
                        w.players[pn].powers[i] = 0;
                    }
                    w.players[pn].message = Some("Power-up Toggled".into());
                }
            }
            let c = &mut self.cheats;
            if c.powerup[6].check(key) {
                // 'behold' power-up menu
                w.players[pn].message = Some("inVuln, Str, Inviso, Rad, Allmap, or Lite-amp".into());
            } else if c.choppers.check(key) {
                // 'choppers' invulnerability & chainsaw
                let p = &mut w.players[pn];
                p.weaponowned[WP_CHAINSAW as usize] = 1;
                p.powers[PW_INVULNERABILITY] = 1;
                p.message = Some("... doesn't suck - GM".into());
            } else if c.mypos.check(key) {
                // 'mypos' for player position
                let mo = w.mo(w.players[pn].mo.expect("player mobj"));
                let msg = format!("ang=0x{:x};x,y=(0x{:x},0x{:x})", mo.angle, mo.x as u32, mo.y as u32);
                w.players[pn].message = Some(msg);
            }
        }
        // 'clev' change-level cheat
        if !w.netgame && self.cheats.clev.check(key) {
            let buf = self.cheats.clev.param();
            let (b0, b1) = (i32::from(buf[0] as i8), i32::from(buf[1] as i8));
            let (mut epsd, map) = if w.gamemode == GameMode::Commercial {
                (1, (b0 - 48) * 10 + b1 - 48)
            } else {
                (b0 - 48, b1 - 48)
            };
            // Chex.exe always warps to episode 1.
            if w.gameversion == GameVersion::Chex {
                epsd = 1;
            }
            // Catch invalid maps.
            let bad = epsd < 1
                || map < 1
                || (w.gamemode == GameMode::Retail && (epsd > 4 || map > 9))
                || (w.gamemode == GameMode::Registered && (epsd > 3 || map > 9))
                || (w.gamemode == GameMode::Shareware && (epsd > 1 || map > 9))
                || (w.gamemode == GameMode::Commercial && (epsd > 1 || map > 40));
            if !bad {
                // So be it.
                w.players[pn].message = Some("Changing Level...".into());
                action = Some(CheatAction::InitNew(w.gameskill, epsd, map));
            }
        }
        action
    }

    /// `ST_calcPainOffset`.
    fn calc_pain_offset(&mut self, w: &World) -> i32 {
        let plyr = &w.players[w.consoleplayer];
        let health = plyr.health.min(100);
        if health != self.calc_oldhealth {
            self.lastcalc = ST_FACESTRIDE * (((100 - health) * ST_NUMPAINFACES) / 101);
            self.calc_oldhealth = health;
        }
        self.lastcalc
    }

    /// `ST_updateFaceWidget`.
    fn update_face_widget(&mut self, w: &World) {
        let cp = w.consoleplayer;
        if self.priority < 10 && w.players[cp].health == 0 {
            self.priority = 9;
            self.faceindex = ST_DEADFACE;
            self.facecount = 1;
        }
        if self.priority < 9 && w.players[cp].bonuscount != 0 {
            let mut doevilgrin = false;
            for i in 0..NUMWEAPONS {
                if self.oldweaponsowned[i] != w.players[cp].weaponowned[i] {
                    doevilgrin = true;
                    self.oldweaponsowned[i] = w.players[cp].weaponowned[i];
                }
            }
            if doevilgrin {
                // evil grin if just picked up weapon
                self.priority = 8;
                self.facecount = ST_EVILGRINCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_EVILGRINOFFSET;
            }
        }
        if self.priority < 8 {
            let p = &w.players[cp];
            if p.damagecount != 0 && p.attacker.is_some() && p.attacker != p.mo {
                // being attacked
                self.priority = 7;
                if p.health - self.oldhealth > ST_MUCHPAIN {
                    self.facecount = ST_TURNCOUNT;
                    self.faceindex = self.calc_pain_offset(w) + ST_OUCHOFFSET;
                } else {
                    let mo = w.mo(p.mo.expect("player mobj"));
                    let at = w.mo(p.attacker.expect("attacker"));
                    let badguyangle = point_to_angle2(mo.x, mo.y, at.x, at.y);
                    let (diffang, i) = if badguyangle > mo.angle {
                        // whether right or left
                        let d = badguyangle.wrapping_sub(mo.angle);
                        (d, d > ANG180)
                    } else {
                        // whether left or right
                        let d = mo.angle.wrapping_sub(badguyangle);
                        (d, d <= ANG180)
                    };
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
        }
        if self.priority < 7 && w.players[cp].damagecount != 0 {
            // getting hurt because of your own damn stupidity
            if w.players[cp].health - self.oldhealth > ST_MUCHPAIN {
                self.priority = 7;
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_OUCHOFFSET;
            } else {
                self.priority = 6;
                self.facecount = ST_TURNCOUNT;
                self.faceindex = self.calc_pain_offset(w) + ST_RAMPAGEOFFSET;
            }
        }
        if self.priority < 6 {
            // rapid firing
            if w.players[cp].attackdown != 0 {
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
        if self.priority < 5 {
            // invulnerability
            let p = &w.players[cp];
            if p.cheats & CF_GODMODE != 0 || p.powers[PW_INVULNERABILITY] != 0 {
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

    /// `ST_Ticker`; `random` is the `M_Random` it draws.
    pub fn ticker(&mut self, w: &World, random: i32) {
        self.clock = self.clock.wrapping_add(1);
        self.randomnumber = random;
        // ST_updateWidgets
        let cp = w.consoleplayer;
        let rw = w.players[cp].readyweapon as usize;
        self.ready = if WEAPONINFO[rw].ammo == AM_NOAMMO { ReadyNum::Large } else { Self::ready_for(w, cp) };
        for i in 0..3 {
            self.keyboxes[i] = if w.players[cp].cards[i] != 0 { i as i32 } else { -1 };
            if w.players[cp].cards[i + 3] != 0 {
                self.keyboxes[i] = i as i32 + 3;
            }
        }
        self.update_face_widget(w);
        self.notdeathmatch = w.deathmatch == 0;
        self.armson = self.statusbaron && w.deathmatch == 0;
        self.fragson = w.deathmatch != 0 && self.statusbaron;
        self.fragscount = 0;
        for i in 0..MAXPLAYERS {
            if i != cp {
                self.fragscount += w.players[cp].frags[i];
            } else {
                self.fragscount -= w.players[cp].frags[i];
            }
        }
        self.oldhealth = w.players[cp].health;
    }

    /// `ST_doPaletteStuff`: the palette to set, if it changed.
    fn do_palette_stuff(&mut self, w: &World) -> PaletteChange {
        let p = &w.players[w.consoleplayer];
        let mut cnt = p.damagecount;
        if p.powers[PW_STRENGTH] != 0 {
            // slowly fade the berzerk out
            let bzc = 12 - (p.powers[PW_STRENGTH] >> 6);
            if bzc > cnt {
                cnt = bzc;
            }
        }
        let mut palette = if cnt != 0 {
            ((cnt + 7) >> 3).min(NUMREDPALS - 1) + STARTREDPALS
        } else if p.bonuscount != 0 {
            ((p.bonuscount + 7) >> 3).min(NUMBONUSPALS - 1) + STARTBONUSPALS
        } else if p.powers[PW_IRONFEET] > 4 * 32 || p.powers[PW_IRONFEET] & 8 != 0 {
            RADIATIONPAL
        } else {
            0
        };
        if w.gameversion == crate::world::GameVersion::Chex
            && (STARTREDPALS..STARTREDPALS + NUMREDPALS).contains(&palette)
        {
            palette = RADIATIONPAL;
        }
        if palette != self.palette {
            self.palette = palette;
            return Some(palette);
        }
        None
    }

    /// The value behind `w_ready.num`.
    fn ready_value(&self, w: &World) -> i32 {
        let p = &w.players[w.consoleplayer];
        match self.ready {
            ReadyNum::Large => 1994,
            ReadyNum::Ammo(i) if i < 4 => p.ammo[i],
            ReadyNum::Ammo(i) => p.maxammo[i - 4],
        }
    }

    /// `STlib_drawNum`.
    fn draw_num(
        &self,
        screen: &mut [u8],
        nx: i32,
        ny: i32,
        digits: &[Patch],
        width: i32,
        num: i32,
    ) -> Result<(), WadError> {
        let mut numdigits = width;
        let mut num = num;
        let w = digits[0].width();
        let h = digits[0].height();
        let neg = num < 0;
        if neg {
            if numdigits == 2 && num < -9 {
                num = -9;
            } else if numdigits == 3 && num < -99 {
                num = -99;
            }
            num = -num;
        }
        // clear the area
        let mut x = nx - numdigits * w;
        if ny - ST_Y < 0 {
            return Err(WadError("drawNum: n->y - ST_Y < 0".into()));
        }
        copy_rect(screen, &self.backing, x, ny - ST_Y, w * numdigits, h, x, ny)?;
        // if non-number, do not draw it
        if num == 1994 {
            return Ok(());
        }
        x = nx;
        // in the special case of 0, you draw 0
        if num == 0 {
            digits[0].draw(screen, x - w, ny)?;
        }
        // draw the new number
        while num != 0 && numdigits != 0 {
            numdigits -= 1;
            x -= w;
            digits[(num % 10) as usize].draw(screen, x, ny)?;
            num /= 10;
        }
        // draw a minus sign if necessary
        if neg {
            self.gfx.sttminus.draw(screen, x - 8, ny)?;
        }
        Ok(())
    }

    /// `STlib_updateMultIcon`.
    fn update_mult_icon(
        &self,
        screen: &mut [u8],
        mi: &mut MultIcon,
        pics: &[&Patch],
        inum: i32,
        on: bool,
        refresh: bool,
    ) -> Result<(), WadError> {
        if on && (mi.oldinum != inum || refresh) && inum != -1 {
            if mi.oldinum != -1 {
                let old = pics[mi.oldinum as usize];
                let x = mi.x - old.leftoffset();
                let y = mi.y - old.topoffset();
                if y - ST_Y < 0 {
                    return Err(WadError("updateMultIcon: y - ST_Y < 0".into()));
                }
                copy_rect(screen, &self.backing, x, y - ST_Y, old.width(), old.height(), x, y)?;
            }
            pics[inum as usize].draw(screen, mi.x, mi.y)?;
            mi.oldinum = inum;
        }
        Ok(())
    }

    /// `ST_drawWidgets`.
    fn draw_widgets(&mut self, screen: &mut [u8], w: &World, refresh: bool) -> Result<(), WadError> {
        let p = &w.players[w.consoleplayer];
        // used by w_arms[] widgets
        self.armson = self.statusbaron && w.deathmatch == 0;
        // used by w_frags widget
        self.fragson = w.deathmatch != 0 && self.statusbaron;
        let on = self.statusbaron;
        let g = &self.gfx;
        if on {
            self.draw_num(screen, 44, 171, &g.tallnum, 3, self.ready_value(w))?;
            let ys = [173, 179, 191, 185];
            for i in 0..4 {
                self.draw_num(screen, 288, ys[i], &g.shortnum, 3, p.ammo[i])?;
                self.draw_num(screen, 314, ys[i], &g.shortnum, 3, p.maxammo[i])?;
            }
            // w_health
            if refresh {
                g.tallpercent.draw(screen, 90, 171)?;
            }
            self.draw_num(screen, 90, 171, &g.tallnum, 3, p.health)?;
            // w_armor
            if refresh {
                g.tallpercent.draw(screen, 221, 171)?;
            }
            self.draw_num(screen, 221, 171, &g.tallnum, 3, p.armorpoints)?;
            // w_armsbg (STlib_updateBinIcon)
            let val = self.notdeathmatch;
            if self.armsbg_oldval != val || refresh {
                let b = &g.armsbg;
                let x = 104 - b.leftoffset();
                let y = 168 - b.topoffset();
                if y - ST_Y < 0 {
                    return Err(WadError("updateBinIcon: y - ST_Y < 0".into()));
                }
                if val {
                    b.draw(screen, 104, 168)?;
                } else {
                    copy_rect(screen, &self.backing, x, y - ST_Y, b.width(), b.height(), x, y)?;
                }
                self.armsbg_oldval = val;
            }
        }
        let gfx = self.gfx.clone();
        for i in 0..6 {
            let pics = [&gfx.arms[i], &gfx.shortnum[i + 2]];
            let mut mi = self.arms[i];
            self.update_mult_icon(screen, &mut mi, &pics, p.weaponowned[i + 1], self.armson, refresh)?;
            self.arms[i] = mi;
        }
        let faces: Vec<&Patch> = gfx.faces.iter().collect();
        let mut mi = self.faces;
        self.update_mult_icon(screen, &mut mi, &faces, self.faceindex, on, refresh)?;
        self.faces = mi;
        let keys: Vec<&Patch> = gfx.keys.iter().collect();
        for i in 0..3 {
            let mut mi = self.keys[i];
            self.update_mult_icon(screen, &mut mi, &keys, self.keyboxes[i], on, refresh)?;
            self.keys[i] = mi;
        }
        if self.fragson {
            self.draw_num(screen, 138, 171, &gfx.tallnum, 2, self.fragscount)?;
        }
        Ok(())
    }

    /// `ST_Drawer`. Returns the palette `ST_doPaletteStuff` sets.
    pub fn drawer(
        &mut self,
        screen: &mut [u8],
        w: &World,
        fullscreen: bool,
        refresh: bool,
        automapactive: bool,
    ) -> Result<PaletteChange, WadError> {
        self.statusbaron = !fullscreen || automapactive;
        self.firsttime = self.firsttime || refresh;
        // Do red-/gold-shifts from damage/items
        let pal = self.do_palette_stuff(w);
        if self.firsttime {
            // ST_doRefresh
            self.firsttime = false;
            // ST_refreshBackground
            if self.statusbaron {
                let mut tmp = vec![0u8; SCREENWIDTH * 200];
                self.gfx.sbar.draw(&mut tmp, 0, 0)?;
                if w.netgame {
                    return Err(WadError("not ported yet: status bar face background (netgame)".into()));
                }
                tmp.truncate(SCREENWIDTH * ST_HEIGHT as usize);
                self.backing = tmp;
                copy_rect(screen, &self.backing, 0, 0, SCREENWIDTH as i32, ST_HEIGHT, 0, ST_Y)?;
            }
            self.draw_widgets(screen, w, true)?;
        } else {
            self.draw_widgets(screen, w, false)?;
        }
        Ok(pal)
    }
}
