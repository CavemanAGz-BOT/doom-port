//! The player: p_user.c.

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
    // ------------------------------------------------------------ player

    /// `P_Thrust`.
    pub(crate) fn thrust(&mut self, pn: usize, angle: u32, mv: Fixed) {
        let a = (angle >> ANGLETOFINESHIFT) as usize;
        let mo = self.players[pn].mo.expect("player has a mobj");
        let m = self.mo_mut(mo);
        m.momx = m.momx.wrapping_add(fixed_mul(mv, finecosine(a)));
        m.momy = m.momy.wrapping_add(fixed_mul(mv, finesine(a)));
    }

    /// `P_CalcHeight`.
    pub(crate) fn calc_height(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        let m = self.mo(mo).clone();
        let leveltime = self.leveltime;
        let onground = self.onground;
        let p = &mut self.players[pn];
        p.bob = fixed_mul(m.momx, m.momx).wrapping_add(fixed_mul(m.momy, m.momy));
        p.bob >>= 2;
        if p.bob > MAXBOB {
            p.bob = MAXBOB;
        }
        if p.cheats & CF_NOMOMENTUM != 0 || !onground {
            p.viewz = m.z.wrapping_add(VIEWHEIGHT);
            if p.viewz > m.ceilingz.wrapping_sub(4 * FRACUNIT) {
                p.viewz = m.ceilingz.wrapping_sub(4 * FRACUNIT);
            }
            p.viewz = m.z.wrapping_add(p.viewheight);
            return;
        }
        let angle = ((FINEANGLES as i32 / 20).wrapping_mul(leveltime) as usize) & FINEMASK;
        let bob = fixed_mul(p.bob / 2, finesine(angle));
        // move viewheight
        if p.playerstate == PST_LIVE {
            p.viewheight += p.deltaviewheight;
            if p.viewheight > VIEWHEIGHT {
                p.viewheight = VIEWHEIGHT;
                p.deltaviewheight = 0;
            }
            if p.viewheight < VIEWHEIGHT / 2 {
                p.viewheight = VIEWHEIGHT / 2;
                if p.deltaviewheight <= 0 {
                    p.deltaviewheight = 1;
                }
            }
            if p.deltaviewheight != 0 {
                p.deltaviewheight += FRACUNIT / 4;
                if p.deltaviewheight == 0 {
                    p.deltaviewheight = 1;
                }
            }
        }
        p.viewz = m.z.wrapping_add(p.viewheight).wrapping_add(bob);
        if p.viewz > m.ceilingz.wrapping_sub(4 * FRACUNIT) {
            p.viewz = m.ceilingz.wrapping_sub(4 * FRACUNIT);
        }
    }

    /// `P_MovePlayer`.
    pub(crate) fn move_player(&mut self, pn: usize) {
        let cmd = self.players[pn].cmd;
        let mo = self.players[pn].mo.expect("player has a mobj");
        {
            let m = self.mo_mut(mo);
            m.angle = m.angle.wrapping_add((i32::from(cmd.angleturn) << 16) as u32);
        }
        // Do not let the player control movement
        //  if not onground.
        let (z, floorz, angle) = {
            let m = self.mo(mo);
            (m.z, m.floorz, m.angle)
        };
        self.onground = z <= floorz;
        if cmd.forwardmove != 0 && self.onground {
            self.thrust(pn, angle, i32::from(cmd.forwardmove) * 2048);
        }
        if cmd.sidemove != 0 && self.onground {
            self.thrust(pn, angle.wrapping_sub(ANG90), i32::from(cmd.sidemove) * 2048);
        }
        if (cmd.forwardmove != 0 || cmd.sidemove != 0) && self.mo(mo).state == info::S_PLAY {
            self.set_mobj_state(mo, info::S_PLAY_RUN1);
        }
    }

    /// `P_PlayerThink`.
    pub fn player_think(&mut self, pn: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        // fixme: do this in the cheat code
        let cheats = self.players[pn].cheats;
        {
            let m = self.mo_mut(mo);
            if cheats & CF_NOCLIP != 0 {
                m.flags |= info::MF_NOCLIP;
            } else {
                m.flags &= !info::MF_NOCLIP;
            }
        }
        // chain saw run forward
        if self.mo(mo).flags & info::MF_JUSTATTACKED != 0 {
            let p = &mut self.players[pn];
            p.cmd.angleturn = 0;
            p.cmd.forwardmove = (0xc800 / 512) as i8;
            p.cmd.sidemove = 0;
            self.mo_mut(mo).flags &= !info::MF_JUSTATTACKED;
        }
        if self.players[pn].playerstate == PST_DEAD {
            self.missing("P_DeathThink");
            return;
        }
        // Move around.
        // Reactiontime is used to prevent movement
        //  for a bit after a teleport.
        if self.mo(mo).reactiontime != 0 {
            self.mo_mut(mo).reactiontime -= 1;
        } else {
            self.move_player(pn);
        }
        self.calc_height(pn);
        let sec = self.level.subsectors[self.mo(mo).subsector].sector;
        if self.level.sectors[sec].special != 0 {
            self.player_in_special_sector(pn);
        }
        // Check for weapon change.
        let cmd = self.players[pn].cmd;
        if cmd.buttons & BT_SPECIAL != 0 {
            self.players[pn].cmd.buttons = 0;
        }
        let cmd = self.players[pn].cmd;
        if cmd.buttons & BT_SPECIAL == 0 && cmd.buttons & BT_CHANGE != 0 {
            self.missing("P_PlayerThink: weapon change");
        }
        // check for use
        if cmd.buttons & BT_USE != 0 {
            if self.players[pn].usedown == 0 {
                self.missing("P_UseLines");
                self.players[pn].usedown = 1;
            }
        } else {
            self.players[pn].usedown = 0;
        }
        // cycle psprites
        self.move_psprites(pn);
        // Counters, time dependend power ups.
        let p = &mut self.players[pn];
        // Strength counts up to diminish fade.
        if p.powers[PW_STRENGTH] != 0 {
            p.powers[PW_STRENGTH] += 1;
        }
        if p.powers[PW_INVULNERABILITY] != 0 {
            p.powers[PW_INVULNERABILITY] -= 1;
        }
        if p.powers[PW_INVISIBILITY] != 0 {
            p.powers[PW_INVISIBILITY] -= 1;
            if p.powers[PW_INVISIBILITY] == 0 {
                self.mo_mut(mo).flags &= !info::MF_SHADOW;
            }
        }
        let p = &mut self.players[pn];
        if p.powers[PW_INFRARED] != 0 {
            p.powers[PW_INFRARED] -= 1;
        }
        if p.powers[PW_IRONFEET] != 0 {
            p.powers[PW_IRONFEET] -= 1;
        }
        if p.damagecount != 0 {
            p.damagecount -= 1;
        }
        if p.bonuscount != 0 {
            p.bonuscount -= 1;
        }
        // Handling colormaps.
        if p.powers[PW_INVULNERABILITY] != 0 {
            if p.powers[PW_INVULNERABILITY] > 4 * 32 || p.powers[PW_INVULNERABILITY] & 8 != 0 {
                p.fixedcolormap = INVERSECOLORMAP;
            } else {
                p.fixedcolormap = 0;
            }
        } else if p.powers[PW_INFRARED] != 0 {
            if p.powers[PW_INFRARED] > 4 * 32 || p.powers[PW_INFRARED] & 8 != 0 {
                // almost full bright
                p.fixedcolormap = 1;
            } else {
                p.fixedcolormap = 0;
            }
        } else {
            p.fixedcolormap = 0;
        }
    }
}
