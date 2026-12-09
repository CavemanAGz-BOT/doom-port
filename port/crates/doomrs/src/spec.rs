//! Sector and line specials: p_spec.c.

#![allow(unused_imports, unused_variables)]
use crate::angle::point_to_angle2;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info::{self, Action, MobjInfo, State};
use crate::level::{Level, MapThing, MAPBLOCKSHIFT};
use crate::maputl::aprox_distance;
use crate::random::Random;
use crate::sounds;
use crate::tables::{finecosine, finesine, ANG180, ANG270, ANG45, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINEMASK};
use crate::world::*;

impl World {
    /// `P_PlayerInSpecialSector`.
    pub(crate) fn player_in_special_sector(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        let sec = self.level.subsectors[self.mo(mo).subsector].sector;
        // Falling, not all the way down yet?
        if self.mo(mo).z != self.level.sectors[sec].floorheight {
            return;
        }
        let ironfeet = self.players[pn].powers[PW_IRONFEET] != 0;
        let lt = self.leveltime;
        // Has hitten ground.
        match self.level.sectors[sec].special {
            5 | 7 => {
                // HELLSLIME / NUKAGE DAMAGE
                if !ironfeet && lt & 0x1f == 0 {
                    self.missing("P_DamageMobj");
                }
            }
            16 | 4 => {
                // SUPER HELLSLIME DAMAGE / STROBE HURT
                if (!ironfeet || self.rnd.p_random() < 5) && lt & 0x1f == 0 {
                    self.missing("P_DamageMobj");
                }
            }
            9 => {
                // SECRET SECTOR
                self.players[pn].secretcount += 1;
                self.level.sectors[sec].special = 0;
            }
            11 => {
                // EXIT SUPER DAMAGE! (for E1M8 finale)
                self.players[pn].cheats &= !CF_GODMODE;
                if lt & 0x1f == 0 {
                    self.missing("P_DamageMobj");
                }
                if self.players[pn].health <= 10 {
                    self.missing("G_ExitLevel");
                }
            }
            s => self.missing(&format!("P_PlayerInSpecialSector: unknown special {s}")),
        }
    }

    // ------------------------------------------------------------ specials

    /// `P_FindMinSurroundingLight`.
    pub(crate) fn find_min_surrounding_light(&self, sec: usize, max: i32) -> i32 {
        let mut min = max;
        for &line in &self.level.sectors[sec].lines {
            let Some(check) = self.level.next_sector(line, sec) else { continue };
            let l = i32::from(self.level.sectors[check].lightlevel);
            if l < min {
                min = l;
            }
        }
        min
    }

    /// `P_FindLowestCeilingSurrounding`.
    pub(crate) fn find_lowest_ceiling_surrounding(&self, sec: usize) -> Fixed {
        let mut height = i32::MAX;
        for &line in &self.level.sectors[sec].lines {
            let Some(other) = self.level.next_sector(line, sec) else { continue };
            if self.level.sectors[other].ceilingheight < height {
                height = self.level.sectors[other].ceilingheight;
            }
        }
        height
    }

    /// `P_SpawnSpecials`.
    pub fn spawn_specials(&mut self) {
        // levelTimer: no deathmatch time limit here.
        //  Init special SECTORs.
        for i in 0..self.level.sectors.len() {
            let special = self.level.sectors[i].special;
            match special {
                1 => self.spawn_light_flash(i),
                2 => self.spawn_strobe_flash(i, FASTDARK, false),
                3 => self.spawn_strobe_flash(i, SLOWDARK, false),
                4 => {
                    // STROBE FAST/DEATH SLIME
                    self.spawn_strobe_flash(i, FASTDARK, false);
                    self.level.sectors[i].special = 4;
                }
                8 => self.spawn_glowing_light(i),
                9 => self.totalsecret += 1,
                10 => self.spawn_door_close_in_30(i),
                12 => self.spawn_strobe_flash(i, SLOWDARK, true),
                13 => self.spawn_strobe_flash(i, FASTDARK, true),
                14 => self.spawn_door_raise_in_5_mins(i),
                17 => self.spawn_fire_flicker(i),
                _ => {}
            }
        }
        //  Init line EFFECTs
        self.linespeciallist.clear();
        for i in 0..self.level.lines.len() {
            if self.level.lines[i].special == 48 {
                if self.linespeciallist.len() >= MAXLINEANIMS {
                    self.missing("Too many scrolling wall linedefs! (Vanilla limit is 64)");
                    break;
                }
                self.linespeciallist.push(i);
            }
        }
        //  Init other misc stuff
        self.buttonlist = [Button::default(); MAXBUTTONS];
    }

    /// `P_UpdateSpecials` (the texture and flat animations only change the
    /// renderer's translation tables; see `RenderData`).
    pub fn update_specials(&mut self) {
        //  ANIMATE LINE SPECIALS
        for k in 0..self.linespeciallist.len() {
            let line = self.linespeciallist[k];
            if self.level.lines[line].special == 48 {
                // EFFECT FIRSTCOL SCROLL +
                let s = self.level.lines[line].sidenum[0] as u16 as usize;
                let side = &mut self.level.sides[s];
                side.textureoffset = side.textureoffset.wrapping_add(FRACUNIT);
            }
        }
        //  DO BUTTONS
        for i in 0..MAXBUTTONS {
            if self.buttonlist[i].btimer != 0 {
                self.buttonlist[i].btimer -= 1;
                if self.buttonlist[i].btimer == 0 {
                    self.missing("P_UpdateSpecials: button timer");
                }
            }
        }
    }

    /// `P_RespawnSpecials`: only respawns items in deathmatch 2.
    pub(crate) fn respawn_specials(&mut self) {
        if self.deathmatch != 2 {
            return;
        }
        self.missing("P_RespawnSpecials");
    }
}

/// The globals of p_spec.c, p_ceilng.c, p_plats.c and p_switch.c
/// (`activeceilings`, `activeplats`, `switchlist`, ...).
#[derive(Clone, Debug, Default)]
pub struct SpecVars {}

impl World {
    /// `P_CrossSpecialLine`.
    pub fn cross_special_line(&mut self, linenum: usize, side: i32, thing: usize) {
        self.missing("P_CrossSpecialLine");
    }

    /// `P_ShootSpecialLine`.
    pub fn shoot_special_line(&mut self, thing: usize, linenum: usize) {
        self.missing("P_ShootSpecialLine");
    }

    /// `P_UseSpecialLine`.
    pub fn use_special_line(&mut self, thing: usize, linenum: usize, side: i32) -> bool {
        self.missing("P_UseSpecialLine");
        false
    }

    /// `T_MoveCeiling`.
    pub fn t_move_ceiling(&mut self, id: usize) {
        self.missing("T_MoveCeiling");
    }

    /// `T_MoveFloor`.
    pub fn t_move_floor(&mut self, id: usize) {
        self.missing("T_MoveFloor");
    }

    /// `T_PlatRaise`.
    pub fn t_plat_raise(&mut self, id: usize) {
        self.missing("T_PlatRaise");
    }

    /// `P_InitSwitchList` (and anything else of `P_Init` that needs the
    /// texture tables).
    pub fn init_switch_list(&mut self, rd: &crate::rdata::RenderData) {}
}
