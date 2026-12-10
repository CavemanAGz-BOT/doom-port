//! The finale (f_finale.c): the text screens after an episode or between
//! Doom II's chapters, the episode-end art (with E3's bunny scroll), and
//! Doom II's cast call.
//!
//! `F_StartFinale` also sets `gamestate = GS_FINALE`, `viewactive = false`
//! and `automapactive = false`: the caller does those.

use crate::finish::Next;
use crate::game::Game;
use crate::info::*;
use crate::sounds;
use crate::stbar::Patch;
use crate::video::{draw_patch, SCREENHEIGHT, SCREENWIDTH};
use crate::wad::WadError;
use crate::world::{GameMode, GameVersion, SoundOrigin, GA_NOTHING, GA_WORLDDONE, MAXPLAYERS};

const TEXTSPEED: i32 = 3;
const TEXTWAIT: u32 = 250;
const HU_FONTSTART: i32 = b'!' as i32;
const HU_FONTSIZE: i32 = (b'_' - b'!' + 1) as i32;
const FF_FRAMEMASK: i32 = 0x7fff;

const E1TEXT: &str = "Once you beat the big badasses and\nclean out the moon base you're supposed\nto win, aren't you? Aren't you? Where's\nyour fat reward and ticket home? What\nthe hell is this? It's not supposed to\nend this way!\n\nIt stinks like rotten meat, but looks\nlike the lost Deimos base.  Looks like\nyou're stuck on The Shores of Hell.\nThe only way out is through.\n\nTo continue the DOOM experience, play\nThe Shores of Hell and its amazing\nsequel, Inferno!\n";
const E2TEXT: &str = "You've done it! The hideous cyber-\ndemon lord that ruled the lost Deimos\nmoon base has been slain and you\nare triumphant! But ... where are\nyou? You clamber to the edge of the\nmoon and look down to see the awful\ntruth.\n\nDeimos floats above Hell itself!\nYou've never heard of anyone escaping\nfrom Hell, but you'll make the bastards\nsorry they ever heard of you! Quickly,\nyou rappel down to  the surface of\nHell.\n\nNow, it's on to the final chapter of\nDOOM! -- Inferno.";
const E3TEXT: &str = "The loathsome spiderdemon that\nmasterminded the invasion of the moon\nbases and caused so much death has had\nits ass kicked for all time.\n\nA hidden doorway opens and you enter.\nYou've proven too tough for Hell to\ncontain, and now Hell at last plays\nfair -- for you emerge from the door\nto see the green fields of Earth!\nHome at last.\n\nYou wonder what's been happening on\nEarth while you were battling evil\nunleashed. It's good that no Hell-\nspawn could have come through that\ndoor with you ...";
const E4TEXT: &str = "the spider mastermind must have sent forth\nits legions of hellspawn before your\nfinal confrontation with that terrible\nbeast from hell.  but you stepped forward\nand brought forth eternal damnation and\nsuffering upon the horde as a true hero\nwould in the face of something so evil.\n\nbesides, someone was gonna pay for what\nhappened to daisy, your pet rabbit.\n\nbut now, you see spread before you more\npotential pain and gibbitude as a nation\nof demons run amok among our cities.\n\nnext stop, hell on earth!";
const C1TEXT: &str = "YOU HAVE ENTERED DEEPLY INTO THE INFESTED\nSTARPORT. BUT SOMETHING IS WRONG. THE\nMONSTERS HAVE BROUGHT THEIR OWN REALITY\nWITH THEM, AND THE STARPORT'S TECHNOLOGY\nIS BEING SUBVERTED BY THEIR PRESENCE.\n\nAHEAD, YOU SEE AN OUTPOST OF HELL, A\nFORTIFIED ZONE. IF YOU CAN GET PAST IT,\nYOU CAN PENETRATE INTO THE HAUNTED HEART\nOF THE STARBASE AND FIND THE CONTROLLING\nSWITCH WHICH HOLDS EARTH'S POPULATION\nHOSTAGE.";
const C2TEXT: &str = "YOU HAVE WON! YOUR VICTORY HAS ENABLED\nHUMANKIND TO EVACUATE EARTH AND ESCAPE\nTHE NIGHTMARE.  NOW YOU ARE THE ONLY\nHUMAN LEFT ON THE FACE OF THE PLANET.\nCANNIBAL MUTATIONS, CARNIVOROUS ALIENS,\nAND EVIL SPIRITS ARE YOUR ONLY NEIGHBORS.\nYOU SIT BACK AND WAIT FOR DEATH, CONTENT\nTHAT YOU HAVE SAVED YOUR SPECIES.\n\nBUT THEN, EARTH CONTROL BEAMS DOWN A\nMESSAGE FROM SPACE: \"SENSORS HAVE LOCATED\nTHE SOURCE OF THE ALIEN INVASION. IF YOU\nGO THERE, YOU MAY BE ABLE TO BLOCK THEIR\nENTRY.  THE ALIEN BASE IS IN THE HEART OF\nYOUR OWN HOME CITY, NOT FAR FROM THE\nSTARPORT.\" SLOWLY AND PAINFULLY YOU GET\nUP AND RETURN TO THE FRAY.";
const C3TEXT: &str = "YOU ARE AT THE CORRUPT HEART OF THE CITY,\nSURROUNDED BY THE CORPSES OF YOUR ENEMIES.\nYOU SEE NO WAY TO DESTROY THE CREATURES'\nENTRYWAY ON THIS SIDE, SO YOU CLENCH YOUR\nTEETH AND PLUNGE THROUGH IT.\n\nTHERE MUST BE A WAY TO CLOSE IT ON THE\nOTHER SIDE. WHAT DO YOU CARE IF YOU'VE\nGOT TO GO THROUGH HELL TO GET TO IT?";
const C4TEXT: &str = "THE HORRENDOUS VISAGE OF THE BIGGEST\nDEMON YOU'VE EVER SEEN CRUMBLES BEFORE\nYOU, AFTER YOU PUMP YOUR ROCKETS INTO\nHIS EXPOSED BRAIN. THE MONSTER SHRIVELS\nUP AND DIES, ITS THRASHING LIMBS\nDEVASTATING UNTOLD MILES OF HELL'S\nSURFACE.\n\nYOU'VE DONE IT. THE INVASION IS OVER.\nEARTH IS SAVED. HELL IS A WRECK. YOU\nWONDER WHERE BAD FOLKS WILL GO WHEN THEY\nDIE, NOW. WIPING THE SWEAT FROM YOUR\nFOREHEAD YOU BEGIN THE LONG TREK BACK\nHOME. REBUILDING EARTH OUGHT TO BE A\nLOT MORE FUN THAN RUINING IT WAS.\n";
const C5TEXT: &str = "CONGRATULATIONS, YOU'VE FOUND THE SECRET\nLEVEL! LOOKS LIKE IT'S BEEN BUILT BY\nHUMANS, RATHER THAN DEMONS. YOU WONDER\nWHO THE INMATES OF THIS CORNER OF HELL\nWILL BE.";
const C6TEXT: &str = "CONGRATULATIONS, YOU'VE FOUND THE\nSUPER SECRET LEVEL!  YOU'D BETTER\nBLAZE THROUGH THIS ONE!\n";
const CC_ZOMBIE: &str = "ZOMBIEMAN";
const CC_SHOTGUN: &str = "SHOTGUN GUY";
const CC_HEAVY: &str = "HEAVY WEAPON DUDE";
const CC_IMP: &str = "IMP";
const CC_DEMON: &str = "DEMON";
const CC_LOST: &str = "LOST SOUL";
const CC_CACO: &str = "CACODEMON";
const CC_HELL: &str = "HELL KNIGHT";
const CC_BARON: &str = "BARON OF HELL";
const CC_ARACH: &str = "ARACHNOTRON";
const CC_PAIN: &str = "PAIN ELEMENTAL";
const CC_REVEN: &str = "REVENANT";
const CC_MANCU: &str = "MANCUBUS";
const CC_ARCH: &str = "ARCH-VILE";
const CC_SPIDER: &str = "THE SPIDER MASTERMIND";
const CC_CYBER: &str = "THE CYBERDEMON";
const CC_HERO: &str = "OUR HERO";

/// `textscreens`, the Doom and Doom II entries (the port has no TNT or
/// Plutonia mission): (Doom II, episode, level, background flat, text).
const TEXTSCREENS: [(bool, i32, i32, &str, &str); 10] = [
    (false, 1, 8, "FLOOR4_8", E1TEXT),
    (false, 2, 8, "SFLR6_1", E2TEXT),
    (false, 3, 8, "MFLR8_4", E3TEXT),
    (false, 4, 8, "MFLR8_3", E4TEXT),
    (true, 1, 6, "SLIME16", C1TEXT),
    (true, 1, 11, "RROCK14", C2TEXT),
    (true, 1, 20, "RROCK07", C3TEXT),
    (true, 1, 30, "RROCK17", C4TEXT),
    (true, 1, 15, "RROCK13", C5TEXT),
    (true, 1, 31, "RROCK19", C6TEXT),
];

/// `castorder`.
const CASTORDER: [(&str, i32); 17] = [
    (CC_ZOMBIE, MT_POSSESSED),
    (CC_SHOTGUN, MT_SHOTGUY),
    (CC_HEAVY, MT_CHAINGUY),
    (CC_IMP, MT_TROOP),
    (CC_DEMON, MT_SERGEANT),
    (CC_LOST, MT_SKULL),
    (CC_CACO, MT_HEAD),
    (CC_HELL, MT_KNIGHT),
    (CC_BARON, MT_BRUISER),
    (CC_ARACH, MT_BABY),
    (CC_PAIN, MT_PAIN),
    (CC_REVEN, MT_UNDEAD),
    (CC_MANCU, MT_FATSO),
    (CC_ARCH, MT_VILE),
    (CC_SPIDER, MT_SPIDER),
    (CC_CYBER, MT_CYBORG),
    (CC_HERO, MT_PLAYER),
];

/// `finalestage_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Text,
    ArtScreen,
    Cast,
}

/// f_finale.c's statics.
#[derive(Clone, Debug)]
pub struct Finale {
    stage: Stage,
    /// `finalecount` (unsigned in the C).
    count: u32,
    text: &'static str,
    flat: &'static str,
    castnum: usize,
    casttics: i32,
    /// `caststate` as a state number.
    caststate: i32,
    castdeath: bool,
    castframes: i32,
    castonmelee: i32,
    castattacking: bool,
    /// F_BunnyScroll's `laststage`.
    laststage: i32,
    /// `hu_font`, loaded on first use.
    font: Vec<Patch>,
}

impl Default for Finale {
    fn default() -> Self {
        Finale {
            stage: Stage::Text,
            count: 0,
            text: "",
            flat: "",
            castnum: 0,
            casttics: 0,
            caststate: S_NULL,
            castdeath: false,
            castframes: 0,
            castonmelee: 0,
            castattacking: false,
            laststage: 0,
            font: Vec::new(),
        }
    }
}

fn sound(g: &mut Game, sfx: i32) {
    g.world.start_sound(SoundOrigin::None, sfx);
}

/// The sound `F_CastTicker` plays when the cast enters state `st`.
fn cast_sound(st: i32) -> i32 {
    match st {
        S_PLAY_ATK1 => sounds::SFX_DSHTGN,
        S_POSS_ATK2 => sounds::SFX_PISTOL,
        S_SPOS_ATK2 => sounds::SFX_SHOTGN,
        S_VILE_ATK2 => sounds::SFX_VILATK,
        S_SKEL_FIST2 => sounds::SFX_SKESWG,
        S_SKEL_FIST4 => sounds::SFX_SKEPCH,
        S_SKEL_MISS2 => sounds::SFX_SKEATK,
        S_FATT_ATK8 | S_FATT_ATK5 | S_FATT_ATK2 => sounds::SFX_FIRSHT,
        S_CPOS_ATK2 | S_CPOS_ATK3 | S_CPOS_ATK4 => sounds::SFX_SHOTGN,
        S_TROO_ATK3 => sounds::SFX_CLAW,
        S_SARG_ATK2 => sounds::SFX_SGTATK,
        S_BOSS_ATK2 | S_BOS2_ATK2 | S_HEAD_ATK2 => sounds::SFX_FIRSHT,
        S_SKULL_ATK2 => sounds::SFX_SKLATK,
        S_SPID_ATK2 | S_SPID_ATK3 => sounds::SFX_SHOTGN,
        S_BSPI_ATK2 => sounds::SFX_PLASMA,
        S_CYBER_ATK2 | S_CYBER_ATK4 | S_CYBER_ATK6 => sounds::SFX_RLAUNC,
        S_PAIN_ATK3 => sounds::SFX_SKLATK,
        _ => 0,
    }
}

/// `F_DrawPatchCol`: column `col` of `patch` straight down screen column
/// `x` from the top (no offsets, no range check).
fn draw_patch_col(screen: &mut [u8], x: i32, patch: &[u8], col: i32) {
    let byte = |at: usize| patch.get(at).copied().unwrap_or(0);
    let at = 8 + 4 * col as usize;
    let mut column = u32::from_le_bytes([byte(at), byte(at + 1), byte(at + 2), byte(at + 3)]) as usize;
    while byte(column) != 0xff {
        let topdelta = byte(column) as usize;
        let length = byte(column + 1) as usize;
        let mut source = column + 3;
        let mut dest = x as usize + topdelta * SCREENWIDTH;
        for _ in 0..length {
            if let Some(d) = screen.get_mut(dest) {
                *d = byte(source);
            }
            source += 1;
            dest += SCREENWIDTH;
        }
        column += length + 4;
    }
}

impl Finale {
    /// `F_StartFinale` (the caller sets `gamestate`, `viewactive` and
    /// `automapactive`).
    pub fn start(&mut self, g: &mut Game) -> Result<(), WadError> {
        g.world.gameaction = GA_NOTHING;
        let doom2 = g.world.gamemode == GameMode::Commercial;
        if doom2 {
            g.change_music(sounds::MUS_READ_M, true)?;
        } else {
            g.change_music(sounds::MUS_VICTOR, true)?;
        }
        // Find the end screen and set the text and background
        let w = &g.world;
        for &(mission2, episode, level, flat, text) in TEXTSCREENS.iter() {
            // Chex Quest's episode ends at E1M5
            let level = if w.gameversion == GameVersion::Chex && !mission2 { 5 } else { level };
            if doom2 == mission2 && (doom2 || w.gameepisode == episode) && w.gamemap == level {
                self.text = text;
                self.flat = flat;
            }
        }
        self.stage = Stage::Text;
        self.count = 0;
        Ok(())
    }

    /// `F_Responder`.
    pub fn responder(&mut self, g: &mut Game, keydown: bool, _data1: i32) -> bool {
        if self.stage == Stage::Cast {
            return self.cast_responder(g, keydown);
        }
        false
    }

    /// `F_Ticker`. `Next::ForceWipe` stands for `wipegamestate = -1`.
    pub fn ticker(&mut self, g: &mut Game) -> Result<Next, WadError> {
        let mut next = Next::Stay;
        // check for skipping
        if g.world.gamemode == GameMode::Commercial && self.count > 50 {
            // go on to the next level
            if (0..MAXPLAYERS).any(|i| g.world.players[i].cmd.buttons != 0) {
                if g.world.gamemap == 30 {
                    self.start_cast(g)?;
                    next = Next::ForceWipe;
                } else {
                    g.world.gameaction = GA_WORLDDONE;
                }
            }
        }
        // advance animation
        self.count = self.count.wrapping_add(1);
        if self.stage == Stage::Cast {
            self.cast_ticker(g);
            return Ok(next);
        }
        if g.world.gamemode == GameMode::Commercial {
            return Ok(next);
        }
        if self.stage == Stage::Text && self.count > self.text.len() as u32 * TEXTSPEED as u32 + TEXTWAIT {
            self.count = 0;
            self.stage = Stage::ArtScreen;
            next = Next::ForceWipe; // force a wipe
            if g.world.gameepisode == 3 {
                // S_StartMusic (mus_bunny)
                g.change_music(sounds::MUS_BUNNY, false)?;
            }
        }
        Ok(next)
    }

    fn load_font(&mut self, g: &mut Game) -> Result<(), WadError> {
        if self.font.is_empty() {
            for j in HU_FONTSTART..HU_FONTSTART + HU_FONTSIZE {
                self.font.push(Patch::load(&mut g.wad, format!("STCFN{j:03}").as_bytes())?);
            }
        }
        Ok(())
    }

    /// The `hu_font` patch for `c = toupper(ch) - HU_FONTSTART`, or None
    /// where the C adds 4 to x. The C's `c > HU_FONTSIZE` test lets `c ==
    /// HU_FONTSIZE` ('`') through to a read past `hu_font`; no finale text
    /// has that character.
    fn glyph(&self, c: i32) -> Result<Option<&Patch>, WadError> {
        if c < 0 || c > HU_FONTSIZE {
            return Ok(None);
        }
        match self.font.get(c as usize) {
            Some(p) => Ok(Some(p)),
            None => Err(WadError("not ported yet: hu_font[HU_FONTSIZE] read past the font".into())),
        }
    }

    /// `F_TextWrite`.
    fn text_write(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        // erase the entire screen to a tiled background
        let lump = g.wad.get_num_for_name(self.flat.as_bytes())?;
        let src = g.wad.cache_lump_num(lump)?.to_vec();
        for y in 0..SCREENHEIGHT {
            for x in 0..SCREENWIDTH / 64 {
                let d = y * SCREENWIDTH + x * 64;
                let s = (y & 63) << 6;
                screen[d..d + 64].copy_from_slice(&src[s..s + 64]);
            }
        }
        // draw some of the text onto the screen
        self.load_font(g)?;
        let (mut cx, mut cy) = (10, 10);
        let count = ((self.count as i32 - 10) / TEXTSPEED).max(0) as usize;
        for &ch in self.text.as_bytes().iter().take(count) {
            if ch == b'\n' {
                cx = 10;
                cy += 11;
                continue;
            }
            let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
            let Some(p) = self.glyph(c)? else {
                cx += 4;
                continue;
            };
            let w = p.width();
            if cx + w > SCREENWIDTH as i32 {
                break;
            }
            p.draw(screen, cx, cy)?;
            cx += w;
        }
        Ok(())
    }

    fn cast_type(&self) -> usize {
        CASTORDER[self.castnum].1 as usize
    }

    /// `F_StartCast` (its `wipegamestate = -1` is the caller's).
    fn start_cast(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.castnum = 0;
        self.caststate = g.world.mobjinfo[self.cast_type()].seestate;
        self.casttics = g.world.states[self.caststate as usize].tics;
        self.castdeath = false;
        self.stage = Stage::Cast;
        self.castframes = 0;
        self.castonmelee = 0;
        self.castattacking = false;
        g.change_music(sounds::MUS_EVIL, true)
    }

    /// `F_CastTicker`.
    fn cast_ticker(&mut self, g: &mut Game) {
        self.casttics -= 1;
        if self.casttics > 0 {
            return; // not time to change state yet
        }
        let mut stopattack = false;
        let (tics, nextstate) = {
            let cs = &g.world.states[self.caststate as usize];
            (cs.tics, cs.nextstate)
        };
        if tics == -1 || nextstate == S_NULL {
            // switch from deathstate to next monster
            self.castnum += 1;
            self.castdeath = false;
            if self.castnum == CASTORDER.len() {
                self.castnum = 0;
            }
            let info = &g.world.mobjinfo[self.cast_type()];
            let (seesound, seestate) = (info.seesound, info.seestate);
            if seesound != 0 {
                sound(g, seesound);
            }
            self.caststate = seestate;
            self.castframes = 0;
        } else if self.caststate == S_PLAY_ATK1 {
            // Oh, gross hack!
            stopattack = true;
        } else {
            // just advance to next state in animation
            self.caststate = nextstate;
            self.castframes += 1;
            // sound hacks....
            let sfx = cast_sound(nextstate);
            if sfx != 0 {
                sound(g, sfx);
            }
        }
        if !stopattack {
            let info = &g.world.mobjinfo[self.cast_type()];
            if self.castframes == 12 {
                // go into attack frame
                self.castattacking = true;
                self.caststate = if self.castonmelee != 0 { info.meleestate } else { info.missilestate };
                self.castonmelee ^= 1;
                if self.caststate == S_NULL {
                    self.caststate = if self.castonmelee != 0 { info.meleestate } else { info.missilestate };
                }
            }
            if self.castattacking && (self.castframes == 24 || self.caststate == info.seestate) {
                stopattack = true;
            }
        }
        if stopattack {
            self.castattacking = false;
            self.castframes = 0;
            self.caststate = g.world.mobjinfo[self.cast_type()].seestate;
        }
        self.casttics = g.world.states[self.caststate as usize].tics;
        if self.casttics == -1 {
            self.casttics = 15;
        }
    }

    /// `F_CastResponder`.
    fn cast_responder(&mut self, g: &mut Game, keydown: bool) -> bool {
        if !keydown {
            return false;
        }
        if self.castdeath {
            return true; // already in dying frames
        }
        // go into death frame
        self.castdeath = true;
        let info = &g.world.mobjinfo[self.cast_type()];
        let (deathstate, deathsound) = (info.deathstate, info.deathsound);
        self.caststate = deathstate;
        self.casttics = g.world.states[deathstate as usize].tics;
        self.castframes = 0;
        self.castattacking = false;
        if deathsound != 0 {
            sound(g, deathsound);
        }
        true
    }

    /// `F_CastPrint`.
    fn cast_print(&self, screen: &mut [u8], text: &str) -> Result<(), WadError> {
        // find width
        let mut width = 0;
        for &ch in text.as_bytes() {
            let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
            width += match self.glyph(c)? {
                None => 4,
                Some(p) => p.width(),
            };
        }
        // draw it
        let mut cx = 160 - width / 2;
        for &ch in text.as_bytes() {
            let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
            match self.glyph(c)? {
                None => cx += 4,
                Some(p) => {
                    p.draw(screen, cx, 180)?;
                    cx += p.width();
                }
            }
        }
        Ok(())
    }

    /// `F_CastDrawer`.
    fn cast_drawer(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        // erase the entire screen to a background
        Patch::load(&mut g.wad, b"BOSSBACK")?.draw(screen, 0, 0)?;
        self.load_font(g)?;
        self.cast_print(screen, CASTORDER[self.castnum].0)?;
        // draw the current frame in the middle of the screen
        let st = &g.world.states[self.caststate as usize];
        let sprdef = &g.rd.sprites[st.sprite as usize];
        let frame = sprdef.frames[(st.frame & FF_FRAMEMASK) as usize];
        let lump = i32::from(frame.lump[0]);
        let flip = frame.flip[0] != 0;
        let patch = g.wad.cache_lump_num(lump + g.rd.firstspritelump)?.to_vec();
        draw_patch(screen, 160, 170, &patch, flip)
    }

    /// `F_BunnyScroll`.
    fn bunny_scroll(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        let l1 = g.wad.get_num_for_name(b"PFUB2")?;
        let p1 = g.wad.cache_lump_num(l1)?.to_vec();
        let l2 = g.wad.get_num_for_name(b"PFUB1")?;
        let p2 = g.wad.cache_lump_num(l2)?.to_vec();
        let scrolled = (320 - (self.count as i32 - 230) / 2).clamp(0, 320);
        for x in 0..SCREENWIDTH as i32 {
            if x + scrolled < 320 {
                draw_patch_col(screen, x, &p1, x + scrolled);
            } else {
                draw_patch_col(screen, x, &p2, x + scrolled - 320);
            }
        }
        if self.count < 1130 {
            return Ok(());
        }
        let (x, y) = ((SCREENWIDTH as i32 - 13 * 8) / 2, (SCREENHEIGHT as i32 - 8 * 8) / 2);
        if self.count < 1180 {
            Patch::load(&mut g.wad, b"END0")?.draw(screen, x, y)?;
            self.laststage = 0;
            return Ok(());
        }
        let stage = ((self.count - 1180) / 5).min(6) as i32;
        if stage > self.laststage {
            sound(g, sounds::SFX_PISTOL);
            self.laststage = stage;
        }
        Patch::load(&mut g.wad, format!("END{stage}").as_bytes())?.draw(screen, x, y)
    }

    /// `F_ArtScreenDrawer`.
    fn art_screen_drawer(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        if g.world.gameepisode == 3 {
            return self.bunny_scroll(g, screen);
        }
        let lump: &[u8] = match g.world.gameepisode {
            1 => {
                if g.world.gamemode == GameMode::Retail {
                    b"CREDIT"
                } else {
                    b"HELP2"
                }
            }
            2 => b"VICTORY2",
            4 => b"ENDPIC",
            _ => return Ok(()),
        };
        Patch::load(&mut g.wad, lump)?.draw(screen, 0, 0)
    }

    /// `F_Drawer` into the screen buffer.
    pub fn drawer(&mut self, g: &mut Game, screen: &mut [u8]) -> Result<(), WadError> {
        match self.stage {
            Stage::Cast => self.cast_drawer(g, screen),
            Stage::Text => self.text_write(g, screen),
            Stage::ArtScreen => self.art_screen_drawer(g, screen),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wad::Wad;

    fn boot(iwad: &str, warp: &[&str]) -> Game {
        let path = format!("{}/../../../ref/wads/{iwad}", env!("CARGO_MANIFEST_DIR"));
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let mut args: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), path.as_bytes().to_vec()];
        args.extend(warp.iter().map(|s| s.as_bytes().to_vec()));
        Game::start(wad, path.as_bytes(), &args).unwrap().unwrap()
    }

    #[test]
    fn text_lengths() {
        // the lengths the simulation-only finale used (strlen of E1..E4TEXT)
        let l: Vec<usize> = [E1TEXT, E2TEXT, E3TEXT, E4TEXT].iter().map(|t| t.len()).collect();
        assert_eq!(l, [440, 466, 492, 503]);
    }

    #[test]
    fn doom1_text_then_art() {
        let mut g = boot("freedoom1.wad", &["-warp", "2", "8"]);
        let mut f = Finale::default();
        f.start(&mut g).unwrap();
        assert_eq!((f.flat, f.text.len()), ("SFLR6_1", 466));
        let mut screen = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        let mut wipes = 0;
        for _ in 0..(466 * 3 + 251) {
            if f.ticker(&mut g).unwrap() == Next::ForceWipe {
                wipes += 1;
            }
            f.drawer(&mut g, &mut screen).unwrap();
        }
        assert_eq!((wipes, f.stage), (1, Stage::ArtScreen));
    }

    #[test]
    fn cast_runs_and_dies() {
        let mut g = boot("freedoom2.wad", &["-warp", "30"]);
        let mut f = Finale::default();
        f.start(&mut g).unwrap();
        assert_eq!(f.flat, "RROCK17");
        let mut screen = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
        for p in g.world.players.iter_mut() {
            p.cmd.buttons = 0;
        }
        for _ in 0..51 {
            f.ticker(&mut g).unwrap();
        }
        g.world.players[0].cmd.buttons = 1;
        assert_eq!(f.ticker(&mut g).unwrap(), Next::ForceWipe);
        g.world.players[0].cmd.buttons = 0;
        assert_eq!(f.stage, Stage::Cast);
        let mut seen = std::collections::HashSet::new();
        for i in 0..3000 {
            f.ticker(&mut g).unwrap();
            f.drawer(&mut g, &mut screen).unwrap();
            seen.insert(f.castnum);
            if i % 200 == 199 {
                assert!(f.responder(&mut g, true, 32));
            }
        }
        assert!(seen.len() > 5);
    }
}
