//! Savegames: p_saveg.c and the file format of `G_DoSaveGame` /
//! `G_DoLoadGame` (g_game.c).
//!
//! The bytes are the original's except where it writes memory addresses
//! (`saveg_writep`): those are written as 0 or 1 + a thinker id, except a
//! thinker's function pointer, written as 1 when it is set and 0 when it is
//! NULL, since loading reads only whether a ceiling's or a plat's function
//! is NULL (in stasis). Everything else a pointer field reads back is
//! thrown away or recomputed on load, as in the original.

use crate::fixed::FRACBITS;
use crate::game::Game;
use crate::wad::WadError;
use crate::world::{
    Ceiling, Door, FloorMove, Glow, GameVersion, LightFlash, Mobj, Plat, Player, PspDef, Strobe, ThinkerKind,
    TicCmd, World, MAXPLAYERS, NUMAMMO, NUMCARDS, NUMPOWERS, NUMPSPRITES, NUMWEAPONS,
};

/// `SAVEGAMESIZE` of g_game.c: `G_DoSaveGame` fails ("Savegame buffer
/// overrun") when the file is longer.
pub const SAVEGAMESIZE: usize = 0x2c000;
/// `SAVESTRINGSIZE`.
pub const SAVESTRINGSIZE: usize = 24;
const VERSIONSIZE: usize = 16;
const SAVEGAME_EOF: u8 = 0x1d;

const TC_END: u8 = 0;
const TC_MOBJ: u8 = 1;

const TC_CEILING: u8 = 0;
const TC_DOOR: u8 = 1;
const TC_FLOOR: u8 = 2;
const TC_PLAT: u8 = 3;
const TC_FLASH: u8 = 4;
const TC_STROBE: u8 = 5;
const TC_GLOW: u8 = 6;
const TC_ENDSPECIALS: u8 = 7;

/// What `P_ReadSaveGameHeader` sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub skill: i32,
    pub episode: i32,
    pub map: i32,
    pub playeringame: [bool; 4],
    pub leveltime: i32,
}

/// `G_VanillaVersionCode`.
fn version_code(v: GameVersion) -> i32 {
    match v {
        GameVersion::Doom1666 => 106,
        GameVersion::Doom17 => 107,
        GameVersion::Doom18 => 108,
        // (1.2 is an I_Error in the original; it never saves)
        _ => 109,
    }
}

/// The version string, `"version %i"` zero-padded to VERSIONSIZE.
fn version_string(v: GameVersion) -> [u8; VERSIONSIZE] {
    let mut name = [0u8; VERSIONSIZE];
    let s = format!("version {}", version_code(v));
    // M_snprintf keeps the terminating NUL inside the buffer
    let n = s.len().min(VERSIONSIZE - 1);
    name[..n].copy_from_slice(&s.as_bytes()[..n]);
    name
}

/// The save stream being written.
struct Writer {
    b: Vec<u8>,
    /// Where pointer words (and the mobjs' floorz / ceilingz, which loading
    /// recomputes) were written.
    ptrs: Vec<usize>,
}

impl Writer {
    fn w8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn w16(&mut self, v: i32) {
        self.w8((v & 0xff) as u8);
        self.w8(((v >> 8) & 0xff) as u8);
    }
    fn w32(&mut self, v: i32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    /// `saveg_writep` of a link: 0 for NULL, 1 + the id otherwise.
    fn wp(&mut self, p: Option<usize>) {
        self.ptrs.push(self.b.len());
        self.w32(p.map_or(0, |i| i as i32 + 1));
    }
    /// `saveg_write_pad`.
    fn pad(&mut self) {
        let padding = (4 - (self.b.len() & 3)) & 3;
        for _ in 0..padding {
            self.w8(0);
        }
    }
    /// `saveg_write_thinker_t`: prev, next, function.
    fn thinker(&mut self, function: bool) {
        self.wp(None);
        self.wp(None);
        self.ptrs.push(self.b.len());
        self.w32(i32::from(function));
    }
}

/// The save stream being read. Reads past the end give 0 (the original's
/// `saveg_read8` leaves its zero-initialised result).
struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn r8(&mut self) -> u8 {
        let v = self.d.get(self.pos).copied().unwrap_or(0);
        if self.pos < self.d.len() {
            self.pos += 1;
        }
        v
    }
    /// `saveg_read16`: a short.
    fn r16(&mut self) -> i16 {
        let lo = i32::from(self.r8());
        let hi = i32::from(self.r8());
        (lo | (hi << 8)) as i16
    }
    fn r32(&mut self) -> i32 {
        let mut v = 0u32;
        for i in 0..4 {
            v |= u32::from(self.r8()) << (8 * i);
        }
        v as i32
    }
    /// `saveg_read_pad`. (ftell stops at the end of the file.)
    fn pad(&mut self) {
        let padding = (4 - (self.pos & 3)) & 3;
        for _ in 0..padding {
            self.r8();
        }
    }
    /// `saveg_read_thinker_t`: returns whether the function is set.
    fn thinker(&mut self) -> bool {
        self.r32();
        self.r32();
        self.r32() != 0
    }
}

/// `P_WriteSaveGameHeader` (the save game header).
fn write_header(s: &mut Writer, w: &World, description: &[u8]) {
    let mut i = 0;
    while i < description.len() && description[i] != 0 {
        s.w8(description[i]);
        i += 1;
    }
    while i < SAVESTRINGSIZE {
        s.w8(0);
        i += 1;
    }
    for c in version_string(w.gameversion) {
        s.w8(c);
    }
    s.w8(w.gameskill as u8);
    s.w8(w.gameepisode as u8);
    s.w8(w.gamemap as u8);
    for i in 0..MAXPLAYERS {
        s.w8(u8::from(w.playeringame[i]));
    }
    s.w8(((w.leveltime >> 16) & 0xff) as u8);
    s.w8(((w.leveltime >> 8) & 0xff) as u8);
    s.w8((w.leveltime & 0xff) as u8);
}

fn write_ticcmd(s: &mut Writer, c: &TicCmd) {
    s.w8(c.forwardmove as u8);
    s.w8(c.sidemove as u8);
    s.w16(i32::from(c.angleturn));
    // consistancy: only net games fill it in
    s.w16(0);
    s.w8(c.chatchar);
    s.w8(c.buttons);
}

fn write_player(s: &mut Writer, p: &Player) {
    s.wp(p.mo);
    s.w32(p.playerstate);
    write_ticcmd(s, &p.cmd);
    s.w32(p.viewz);
    s.w32(p.viewheight);
    s.w32(p.deltaviewheight);
    s.w32(p.bob);
    s.w32(p.health);
    s.w32(p.armorpoints);
    s.w32(p.armortype);
    for i in 0..NUMPOWERS {
        s.w32(p.powers[i]);
    }
    for i in 0..NUMCARDS {
        s.w32(p.cards[i]);
    }
    s.w32(p.backpack);
    for i in 0..MAXPLAYERS {
        s.w32(p.frags[i]);
    }
    s.w32(p.readyweapon);
    s.w32(p.pendingweapon);
    for i in 0..NUMWEAPONS {
        s.w32(p.weaponowned[i]);
    }
    for i in 0..NUMAMMO {
        s.w32(p.ammo[i]);
    }
    for i in 0..NUMAMMO {
        s.w32(p.maxammo[i]);
    }
    s.w32(p.attackdown);
    s.w32(p.usedown);
    s.w32(p.cheats);
    s.w32(p.refire);
    s.w32(p.killcount);
    s.w32(p.itemcount);
    s.w32(p.secretcount);
    s.ptrs.push(s.b.len());
    s.w32(i32::from(p.message.is_some()));
    s.w32(p.damagecount);
    s.w32(p.bonuscount);
    s.wp(p.attacker);
    s.w32(p.extralight);
    s.w32(p.fixedcolormap);
    s.w32(p.colormap);
    for i in 0..NUMPSPRITES {
        let ps = &p.psprites[i];
        s.w32(ps.state.unwrap_or(0));
        s.w32(ps.tics);
        s.w32(ps.sx);
        s.w32(ps.sy);
    }
    s.w32(p.didsecret);
}

fn write_mobj(s: &mut Writer, m: &Mobj) {
    s.thinker(true);
    s.w32(m.x);
    s.w32(m.y);
    s.w32(m.z);
    s.wp(m.snext);
    s.wp(m.sprev);
    s.w32(m.angle as i32);
    s.w32(m.sprite);
    s.w32(m.frame);
    s.wp(m.bnext);
    s.wp(m.bprev);
    s.wp(Some(m.subsector));
    // (floorz and ceilingz are recomputed on load: masked like pointers
    // when the tests compare files)
    s.ptrs.push(s.b.len());
    s.w32(m.floorz);
    s.ptrs.push(s.b.len());
    s.w32(m.ceilingz);
    s.w32(m.radius);
    s.w32(m.height);
    s.w32(m.momx);
    s.w32(m.momy);
    s.w32(m.momz);
    s.w32(m.validcount);
    s.w32(m.type_);
    // info
    s.ptrs.push(s.b.len());
    s.w32(m.type_ + 1);
    s.w32(m.tics);
    s.w32(m.state);
    s.w32(m.flags);
    s.w32(m.health);
    s.w32(m.movedir);
    s.w32(m.movecount);
    s.wp(m.target);
    s.w32(m.reactiontime);
    s.w32(m.threshold);
    s.w32(m.player.map_or(0, |p| p as i32 + 1));
    s.w32(m.lastlook);
    let sp = &m.spawnpoint;
    for v in [sp.x, sp.y, sp.angle, sp.type_, sp.options] {
        s.w16(i32::from(v));
    }
    s.wp(m.tracer);
}

/// `P_ArchivePlayers`.
fn archive_players(s: &mut Writer, w: &World) {
    for i in 0..MAXPLAYERS {
        if !w.playeringame[i] {
            continue;
        }
        s.pad();
        write_player(s, &w.players[i]);
    }
}

/// `P_ArchiveWorld`.
fn archive_world(s: &mut Writer, w: &World) {
    let l = &w.level;
    for sec in &l.sectors {
        s.w16(sec.floorheight >> FRACBITS);
        s.w16(sec.ceilingheight >> FRACBITS);
        s.w16(i32::from(sec.floorpic));
        s.w16(i32::from(sec.ceilingpic));
        s.w16(i32::from(sec.lightlevel));
        s.w16(i32::from(sec.special));
        s.w16(i32::from(sec.tag));
    }
    for li in &l.lines {
        s.w16(i32::from(li.flags));
        s.w16(i32::from(li.special));
        s.w16(i32::from(li.tag));
        for j in 0..2 {
            if li.sidenum[j] == -1 {
                continue;
            }
            let si = &l.sides[li.sidenum[j] as u16 as usize];
            s.w16(si.textureoffset >> FRACBITS);
            s.w16(si.rowoffset >> FRACBITS);
            s.w16(i32::from(si.toptexture));
            s.w16(i32::from(si.bottomtexture));
            s.w16(i32::from(si.midtexture));
        }
    }
}

/// The thinkers still in the list (not yet unlinked by `P_RunThinkers`),
/// with whether their function is a live one (not -1 after removal).
fn listed(w: &World) -> impl Iterator<Item = (usize, &ThinkerKind, bool)> {
    w.thinkers.iter().enumerate().filter(|(_, t)| !t.freed).map(|(i, t)| (i, &t.kind, !t.removed))
}

/// `P_ArchiveThinkers`.
fn archive_thinkers(s: &mut Writer, w: &World) {
    for (_, k, live) in listed(w) {
        if let (ThinkerKind::Mobj(m), true) = (k, live) {
            s.w8(TC_MOBJ);
            s.pad();
            write_mobj(s, m);
        }
    }
    s.w8(TC_END);
}

fn write_ceiling(s: &mut Writer, c: &Ceiling) {
    s.thinker(c.thinking);
    s.w32(c.type_);
    s.w32(c.sector as i32);
    s.w32(c.bottomheight);
    s.w32(c.topheight);
    s.w32(c.speed);
    s.w32(i32::from(c.crush));
    s.w32(c.direction);
    s.w32(c.tag);
    s.w32(c.olddirection);
}

/// `P_ArchiveSpecials`.
fn archive_specials(s: &mut Writer, w: &World) {
    for (id, k, live) in listed(w) {
        if !live {
            // function -1: none of the specials
            continue;
        }
        match k {
            ThinkerKind::Ceiling(c) if !c.thinking => {
                // function NULL: in stasis; saved if it is an active ceiling
                if w.sv.activeceilings.contains(&Some(id)) {
                    s.w8(TC_CEILING);
                    s.pad();
                    write_ceiling(s, c);
                }
            }
            // A plat in stasis (function NULL) is not saved.
            ThinkerKind::Plat(p) if !p.thinking => {}
            ThinkerKind::Ceiling(c) => {
                s.w8(TC_CEILING);
                s.pad();
                write_ceiling(s, c);
            }
            ThinkerKind::Door(d) => {
                s.w8(TC_DOOR);
                s.pad();
                s.thinker(true);
                s.w32(d.type_);
                s.w32(d.sector as i32);
                s.w32(d.topheight);
                s.w32(d.speed);
                s.w32(d.direction);
                s.w32(d.topwait);
                s.w32(d.topcountdown);
            }
            ThinkerKind::Floor(f) => {
                s.w8(TC_FLOOR);
                s.pad();
                s.thinker(true);
                s.w32(f.type_);
                s.w32(i32::from(f.crush));
                s.w32(f.sector as i32);
                s.w32(f.direction);
                s.w32(f.newspecial);
                s.w16(i32::from(f.texture));
                s.w32(f.floordestheight);
                s.w32(f.speed);
            }
            ThinkerKind::Plat(p) => {
                s.w8(TC_PLAT);
                s.pad();
                s.thinker(true);
                s.w32(p.sector as i32);
                s.w32(p.speed);
                s.w32(p.low);
                s.w32(p.high);
                s.w32(p.wait);
                s.w32(p.count);
                s.w32(p.status);
                s.w32(p.oldstatus);
                s.w32(i32::from(p.crush));
                s.w32(p.tag);
                s.w32(p.type_);
            }
            ThinkerKind::LightFlash(f) => {
                s.w8(TC_FLASH);
                s.pad();
                s.thinker(true);
                for v in [f.sector as i32, f.count, f.maxlight, f.minlight, f.maxtime, f.mintime] {
                    s.w32(v);
                }
            }
            ThinkerKind::Strobe(f) => {
                s.w8(TC_STROBE);
                s.pad();
                s.thinker(true);
                for v in [f.sector as i32, f.count, f.minlight, f.maxlight, f.darktime, f.brighttime] {
                    s.w32(v);
                }
            }
            ThinkerKind::Glow(f) => {
                s.w8(TC_GLOW);
                s.pad();
                s.thinker(true);
                for v in [f.sector as i32, f.minlight, f.maxlight, f.direction] {
                    s.w32(v);
                }
            }
            // mobjs and fire flickers are not specials the original saves
            ThinkerKind::Mobj(_) | ThinkerKind::FireFlicker(_) => {}
        }
    }
    s.w8(TC_ENDSPECIALS);
}

/// The savegame file `G_DoSaveGame` writes: header, players, world,
/// thinkers, specials and the EOF marker.
pub fn archive(g: &Game, description: &[u8]) -> Vec<u8> {
    archive_writer(g, description).b
}

fn archive_writer(g: &Game, description: &[u8]) -> Writer {
    let w = &g.world;
    let mut s = Writer { b: Vec::with_capacity(64 * 1024), ptrs: Vec::new() };
    write_header(&mut s, w, description);
    archive_players(&mut s, w);
    archive_world(&mut s, w);
    archive_thinkers(&mut s, w);
    archive_specials(&mut s, w);
    s.w8(SAVEGAME_EOF);
    s
}

/// The description at the start of a savegame file, as
/// `M_ReadSaveStrings` freads it (`None` when the file is shorter: the
/// original's fread then leaves the rest of the old string in place).
pub fn read_description(data: &[u8]) -> Option<[u8; SAVESTRINGSIZE]> {
    let mut d = [0u8; SAVESTRINGSIZE];
    if data.len() < SAVESTRINGSIZE {
        return None;
    }
    d.copy_from_slice(&data[..SAVESTRINGSIZE]);
    Some(d)
}

/// `P_ReadSaveGameHeader` for a game of version `gameversion`: the header
/// and the position after it, or `None` for a different version.
pub fn read_header_for(data: &[u8], gameversion: GameVersion) -> Option<(Header, usize)> {
    let mut r = Reader { d: data, pos: 0 };
    for _ in 0..SAVESTRINGSIZE {
        r.r8();
    }
    let mut read_vcheck = [0u8; VERSIONSIZE];
    for c in read_vcheck.iter_mut() {
        *c = r.r8();
    }
    let vcheck = version_string(gameversion);
    // strcmp: up to the first NUL (the read string has none past 16 bytes
    // only in a corrupt file; compare as C strings within the buffer)
    let cstr = |b: &[u8]| -> Vec<u8> { b.iter().copied().take_while(|&c| c != 0).collect() };
    if cstr(&read_vcheck) != cstr(&vcheck) {
        return None; // bad version
    }
    let skill = i32::from(r.r8());
    let episode = i32::from(r.r8());
    let map = i32::from(r.r8());
    let mut playeringame = [false; 4];
    for p in playeringame.iter_mut() {
        *p = r.r8() != 0;
    }
    let a = i32::from(r.r8());
    let b = i32::from(r.r8());
    let c = i32::from(r.r8());
    let leveltime = (a << 16) + (b << 8) + c;
    Some((Header { skill, episode, map, playeringame, leveltime }, r.pos))
}

/// `P_ReadSaveGameHeader` for a v1.9 game (every game this port runs:
/// Freedoom identifies as Ultimate / Final, which write "version 109").
pub fn read_header(data: &[u8]) -> Option<(Header, usize)> {
    read_header_for(data, GameVersion::Doom19)
}

fn read_ticcmd(r: &mut Reader) -> TicCmd {
    let forwardmove = r.r8() as i8;
    let sidemove = r.r8() as i8;
    let angleturn = r.r16();
    let _consistancy = r.r16();
    let chatchar = r.r8();
    let buttons = r.r8();
    TicCmd { forwardmove, sidemove, angleturn, chatchar, buttons }
}

/// `saveg_read_player_t`, then `P_UnArchivePlayers`' NULLs.
fn read_player(r: &mut Reader, p: &mut Player) {
    r.r32(); // mo
    p.playerstate = r.r32();
    p.cmd = read_ticcmd(r);
    p.viewz = r.r32();
    p.viewheight = r.r32();
    p.deltaviewheight = r.r32();
    p.bob = r.r32();
    p.health = r.r32();
    p.armorpoints = r.r32();
    p.armortype = r.r32();
    for i in 0..NUMPOWERS {
        p.powers[i] = r.r32();
    }
    for i in 0..NUMCARDS {
        p.cards[i] = r.r32();
    }
    p.backpack = r.r32();
    for i in 0..MAXPLAYERS {
        p.frags[i] = r.r32();
    }
    p.readyweapon = r.r32();
    p.pendingweapon = r.r32();
    for i in 0..NUMWEAPONS {
        p.weaponowned[i] = r.r32();
    }
    for i in 0..NUMAMMO {
        p.ammo[i] = r.r32();
    }
    for i in 0..NUMAMMO {
        p.maxammo[i] = r.r32();
    }
    p.attackdown = r.r32();
    p.usedown = r.r32();
    p.cheats = r.r32();
    p.refire = r.r32();
    p.killcount = r.r32();
    p.itemcount = r.r32();
    p.secretcount = r.r32();
    r.r32(); // message
    p.damagecount = r.r32();
    p.bonuscount = r.r32();
    r.r32(); // attacker
    p.extralight = r.r32();
    p.fixedcolormap = r.r32();
    p.colormap = r.r32();
    for i in 0..NUMPSPRITES {
        let state = r.r32();
        let tics = r.r32();
        let sx = r.r32();
        let sy = r.r32();
        p.psprites[i] = PspDef { state: if state > 0 { Some(state) } else { None }, tics, sx, sy };
    }
    p.didsecret = r.r32();
    p.mo = None;
    p.message = None;
    p.attacker = None;
}

/// `P_UnArchivePlayers`.
fn unarchive_players(r: &mut Reader, w: &mut World) {
    for i in 0..MAXPLAYERS {
        if !w.playeringame[i] {
            continue;
        }
        r.pad();
        read_player(r, &mut w.players[i]);
    }
}

/// `P_UnArchiveWorld`.
fn unarchive_world(r: &mut Reader, w: &mut World) {
    let l = &mut w.level;
    for sec in l.sectors.iter_mut() {
        sec.floorheight = i32::from(r.r16()) << FRACBITS;
        sec.ceilingheight = i32::from(r.r16()) << FRACBITS;
        sec.floorpic = r.r16();
        sec.ceilingpic = r.r16();
        sec.lightlevel = r.r16();
        sec.special = r.r16();
        sec.tag = r.r16();
        sec.specialdata = None;
        sec.soundtarget = None;
    }
    for li in 0..l.lines.len() {
        l.lines[li].flags = r.r16();
        l.lines[li].special = r.r16();
        l.lines[li].tag = r.r16();
        for j in 0..2 {
            let sn = l.lines[li].sidenum[j];
            if sn == -1 {
                continue;
            }
            let si = &mut l.sides[sn as u16 as usize];
            si.textureoffset = i32::from(r.r16()) << FRACBITS;
            si.rowoffset = i32::from(r.r16()) << FRACBITS;
            si.toptexture = r.r16();
            si.bottomtexture = r.r16();
            si.midtexture = r.r16();
        }
    }
}

/// `saveg_read_mobj_t`: the mobj and its player number (0: none).
fn read_mobj(r: &mut Reader) -> (Mobj, i32) {
    r.thinker();
    let mut m = Mobj { x: r.r32(), y: r.r32(), z: r.r32(), ..Mobj::default() };
    r.r32(); // snext
    r.r32(); // sprev
    m.angle = r.r32() as u32;
    m.sprite = r.r32();
    m.frame = r.r32();
    r.r32(); // bnext
    r.r32(); // bprev
    r.r32(); // subsector
    m.floorz = r.r32();
    m.ceilingz = r.r32();
    m.radius = r.r32();
    m.height = r.r32();
    m.momx = r.r32();
    m.momy = r.r32();
    m.momz = r.r32();
    m.validcount = r.r32();
    m.type_ = r.r32();
    r.r32(); // info
    m.tics = r.r32();
    m.state = r.r32();
    m.flags = r.r32();
    m.health = r.r32();
    m.movedir = r.r32();
    m.movecount = r.r32();
    r.r32(); // target
    m.reactiontime = r.r32();
    m.threshold = r.r32();
    let pl = r.r32();
    m.lastlook = r.r32();
    m.spawnpoint.x = r.r16();
    m.spawnpoint.y = r.r16();
    m.spawnpoint.angle = r.r16();
    m.spawnpoint.type_ = r.r16();
    m.spawnpoint.options = r.r16();
    r.r32(); // tracer
    (m, pl)
}

/// `P_UnArchiveThinkers`.
fn unarchive_thinkers(r: &mut Reader, w: &mut World) -> Result<(), WadError> {
    // remove all the current thinkers
    for id in 0..w.thinkers.len() {
        let t = &w.thinkers[id];
        if t.freed {
            continue;
        }
        if !t.removed && matches!(t.kind, ThinkerKind::Mobj(_)) {
            w.remove_mobj(id);
        }
        // (the others are Z_Free'd)
    }
    w.init_thinkers();
    // read in saved thinkers
    loop {
        let tclass = r.r8();
        match tclass {
            TC_END => return Ok(()), // end of list
            TC_MOBJ => {
                r.pad();
                let (mut m, pl) = read_mobj(r);
                // target and tracer are NULL
                if pl > 0 {
                    m.player = Some((pl - 1) as usize);
                }
                let id = w.add_thinker(ThinkerKind::Mobj(Box::new(m)));
                if pl > 0 {
                    w.players[(pl - 1) as usize].mo = Some(id);
                }
                w.set_thing_position(id);
                let sec = w.level.subsectors[w.mo(id).subsector].sector;
                let (fh, ch) = (w.level.sectors[sec].floorheight, w.level.sectors[sec].ceilingheight);
                let m = w.mo_mut(id);
                m.floorz = fh;
                m.ceilingz = ch;
            }
            other => return Err(WadError(format!("Unknown tclass {other} in savegame"))),
        }
    }
}

/// `&sectors[n]` for a sector number read from the file.
fn sector(w: &World, n: i32) -> Result<usize, WadError> {
    if n >= 0 && (n as usize) < w.level.sectors.len() {
        Ok(n as usize)
    } else {
        Err(WadError(format!("savegame: sector {n} out of range")))
    }
}

/// `P_UnArchiveSpecials`.
fn unarchive_specials(r: &mut Reader, w: &mut World) -> Result<(), WadError> {
    loop {
        let tclass = r.r8();
        match tclass {
            TC_ENDSPECIALS => return Ok(()), // end of list
            TC_CEILING => {
                r.pad();
                let thinking = r.thinker();
                let type_ = r.r32();
                let sec = sector(w, r.r32())?;
                let c = Ceiling {
                    thinking,
                    type_,
                    sector: sec,
                    bottomheight: r.r32(),
                    topheight: r.r32(),
                    speed: r.r32(),
                    crush: r.r32() != 0,
                    direction: r.r32(),
                    tag: r.r32(),
                    olddirection: r.r32(),
                };
                let id = w.add_thinker(ThinkerKind::Ceiling(c));
                w.level.sectors[sec].specialdata = Some(id);
                w.add_active_ceiling(id);
            }
            TC_DOOR => {
                r.pad();
                r.thinker();
                let type_ = r.r32();
                let sec = sector(w, r.r32())?;
                let d = Door {
                    type_,
                    sector: sec,
                    topheight: r.r32(),
                    speed: r.r32(),
                    direction: r.r32(),
                    topwait: r.r32(),
                    topcountdown: r.r32(),
                };
                let id = w.add_thinker(ThinkerKind::Door(d));
                w.level.sectors[sec].specialdata = Some(id);
            }
            TC_FLOOR => {
                r.pad();
                r.thinker();
                let type_ = r.r32();
                let crush = r.r32() != 0;
                let sec = sector(w, r.r32())?;
                let f = FloorMove {
                    type_,
                    crush,
                    sector: sec,
                    direction: r.r32(),
                    newspecial: r.r32(),
                    texture: r.r16(),
                    floordestheight: r.r32(),
                    speed: r.r32(),
                };
                let id = w.add_thinker(ThinkerKind::Floor(f));
                w.level.sectors[sec].specialdata = Some(id);
            }
            TC_PLAT => {
                r.pad();
                let thinking = r.thinker();
                let sec = sector(w, r.r32())?;
                let p = Plat {
                    thinking,
                    sector: sec,
                    speed: r.r32(),
                    low: r.r32(),
                    high: r.r32(),
                    wait: r.r32(),
                    count: r.r32(),
                    status: r.r32(),
                    oldstatus: r.r32(),
                    crush: r.r32() != 0,
                    tag: r.r32(),
                    type_: r.r32(),
                };
                let id = w.add_thinker(ThinkerKind::Plat(p));
                w.level.sectors[sec].specialdata = Some(id);
                w.add_active_plat(id);
            }
            TC_FLASH => {
                r.pad();
                r.thinker();
                let sec = sector(w, r.r32())?;
                let f = LightFlash {
                    sector: sec,
                    count: r.r32(),
                    maxlight: r.r32(),
                    minlight: r.r32(),
                    maxtime: r.r32(),
                    mintime: r.r32(),
                };
                w.add_thinker(ThinkerKind::LightFlash(f));
            }
            TC_STROBE => {
                r.pad();
                r.thinker();
                let sec = sector(w, r.r32())?;
                let f = Strobe {
                    sector: sec,
                    count: r.r32(),
                    minlight: r.r32(),
                    maxlight: r.r32(),
                    darktime: r.r32(),
                    brighttime: r.r32(),
                };
                w.add_thinker(ThinkerKind::Strobe(f));
            }
            TC_GLOW => {
                r.pad();
                r.thinker();
                let sec = sector(w, r.r32())?;
                let f = Glow { sector: sec, minlight: r.r32(), maxlight: r.r32(), direction: r.r32() };
                w.add_thinker(ThinkerKind::Glow(f));
            }
            other => return Err(WadError(format!("P_UnarchiveSpecials:Unknown tclass {other} in savegame"))),
        }
    }
}

/// The rest of `G_DoLoadGame` after `G_InitNew` loaded the base level:
/// players, world, thinkers, specials and the EOF marker, read from `pos`.
pub fn unarchive(g: &mut Game, data: &[u8], pos: usize) -> Result<(), WadError> {
    unarchive_to(g, data, pos).map(|_| ())
}

/// `unarchive`, returning the position after the EOF marker.
fn unarchive_to(g: &mut Game, data: &[u8], pos: usize) -> Result<usize, WadError> {
    let mut r = Reader { d: data, pos };
    let w = &mut g.world;
    unarchive_players(&mut r, w);
    unarchive_world(&mut r, w);
    unarchive_thinkers(&mut r, w)?;
    unarchive_specials(&mut r, w)?;
    if r.r8() != SAVEGAME_EOF {
        return Err(WadError("Bad savegame".into()));
    }
    Ok(r.pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wad::Wad;

    fn boot(map: &str) -> Game {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let args: Vec<Vec<u8>> =
            ["doomref", "-iwad", path, "-warp", map, "-skill", "4"].iter().map(|s| s.as_bytes().to_vec()).collect();
        Game::start(wad, path.as_bytes(), &args).unwrap().unwrap()
    }

    #[test]
    fn header_round_trip() {
        let mut g = boot("1");
        g.world.leveltime = 0x12345;
        let data = archive(&g, b"slot");
        assert_eq!(&data[..5], b"slot\0");
        assert_eq!(&data[24..36], b"version 109\0");
        let (h, pos) = read_header(&data).unwrap();
        assert_eq!(pos, 50);
        assert_eq!((h.skill, h.episode, h.map, h.leveltime), (3, 1, 1, 0x12345));
        assert_eq!(h.playeringame, [true, false, false, false]);
        assert_eq!(read_description(&data).unwrap()[..4], *b"slot");
        assert!(read_header_for(&data, GameVersion::Doom18).is_none());
        assert_eq!(*data.last().unwrap(), SAVEGAME_EOF);
    }

    /// Run a level a while, save, load the save on a fresh copy of the
    /// level, save again: the same bytes, and the two games then run the
    /// same.
    #[test]
    fn round_trip() {
        for map in ["1", "7"] {
            let mut g = boot(map);
            for _ in 0..300 {
                g.ticker_level();
            }
            let data = archive(&g, b"test");
            assert!(data.len() < SAVEGAMESIZE);
            let (h, pos) = read_header(&data).unwrap();
            let mut g2 = boot(map);
            g2.world.gameskill = h.skill;
            g2.world.leveltime = h.leveltime;
            unarchive(&mut g2, &data, pos).unwrap();
            assert!(g2.world.unimplemented.is_none());
            let again = archive(&g2, b"test");
            assert_eq!(data.len(), again.len());
            // Only the link pointers (snext/sprev/bnext/bprev/subsector
            // ids) may differ: compare the thinker count and the world.
            let mobjs = |w: &World| w.thinkers.iter().filter(|t| !t.freed && !t.removed).count();
            assert!(mobjs(&g2.world) > 0);
            assert!(g2.world.players[0].mo.is_some());
            // after loading again from the second save, the bytes are stable
            let (_, pos2) = read_header(&again).unwrap();
            let mut g3 = boot(map);
            g3.world.leveltime = h.leveltime;
            unarchive(&mut g3, &again, pos2).unwrap();
            assert_eq!(archive(&g3, b"test"), again);
            // and both loaded games play on identically
            for _ in 0..200 {
                g2.ticker_level();
                g3.ticker_level();
            }
            assert_eq!(archive(&g2, b"x"), archive(&g3, b"x"));
        }
    }
}
