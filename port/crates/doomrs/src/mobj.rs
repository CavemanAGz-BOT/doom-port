//! Mobj movement and thinking: p_mobj.c.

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
    /// `P_MobjThinker`.
    pub(crate) fn mobj_thinker(&mut self, id: usize) {
        // momentum movement
        let m = self.mo(id);
        if m.momx != 0 || m.momy != 0 || m.flags & info::MF_SKULLFLY != 0 {
            self.missing("P_XYMovement");
            return;
        }
        let m = self.mo(id);
        if m.z != m.floorz || m.momz != 0 {
            self.z_movement(id);
            if self.thinkers[id].removed {
                return; // mobj was removed
            }
        }
        // cycle through states,
        // calling action functions at transitions
        let m = self.mo(id);
        if m.tics != -1 {
            let tics = m.tics - 1;
            self.mo_mut(id).tics = tics;
            // you can cycle through multiple states in a tic
            if tics == 0 {
                let next = self.states[self.mo(id).state as usize].nextstate;
                self.set_mobj_state(id, next);
            }
        } else {
            // check for nightmare respawn
            if m.flags & info::MF_COUNTKILL == 0 {
                return;
            }
            if !self.respawnmonsters {
                return;
            }
            let mc = m.movecount + 1;
            self.mo_mut(id).movecount = mc;
            if mc < 12 * TICRATE {
                return;
            }
            if self.leveltime & 31 != 0 {
                return;
            }
            if self.rnd.p_random() > 4 {
                return;
            }
            self.missing("P_NightmareRespawn");
        }
    }

    /// `P_ZMovement`.
    pub(crate) fn z_movement(&mut self, id: usize) {
        let mut m = self.mo(id).clone();
        // check for smooth step up
        if let Some(p) = m.player {
            if m.z < m.floorz {
                let pl = &mut self.players[p];
                pl.viewheight -= m.floorz.wrapping_sub(m.z);
                pl.deltaviewheight = (VIEWHEIGHT - pl.viewheight) >> 3;
            }
        }
        // adjust height
        m.z = m.z.wrapping_add(m.momz);
        if m.flags & info::MF_FLOAT != 0 && m.target.is_some() {
            self.missing("P_ZMovement: float towards target");
        }
        // clip movement
        if m.z <= m.floorz {
            // hit the floor
            let correct_lost_soul_bounce = self.gameversion >= GameVersion::Ultimate;
            if correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                m.momz = -m.momz;
            }
            if m.momz < 0 {
                if let Some(p) = m.player {
                    if m.momz < -GRAVITY * 8 {
                        // Squat down.
                        self.players[p].deltaviewheight = m.momz >> 3;
                        self.start_sound(SoundOrigin::Mobj(id), sounds::SFX_OOF);
                    }
                }
                m.momz = 0;
            }
            m.z = m.floorz;
            if !correct_lost_soul_bounce && m.flags & info::MF_SKULLFLY != 0 {
                m.momz = -m.momz;
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                *self.mo_mut(id) = m;
                self.missing("P_ExplodeMissile");
                return;
            }
        } else if m.flags & info::MF_NOGRAVITY == 0 {
            if m.momz == 0 {
                m.momz = -GRAVITY * 2;
            } else {
                m.momz -= GRAVITY;
            }
        }
        if m.z.wrapping_add(m.height) > m.ceilingz {
            // hit the ceiling
            if m.momz > 0 {
                m.momz = 0;
            }
            m.z = m.ceilingz.wrapping_sub(m.height);
            if m.flags & info::MF_SKULLFLY != 0 {
                // the skull slammed into something
                m.momz = -m.momz;
            }
            if m.flags & info::MF_MISSILE != 0 && m.flags & info::MF_NOCLIP == 0 {
                *self.mo_mut(id) = m;
                self.missing("P_ExplodeMissile");
                return;
            }
        }
        *self.mo_mut(id) = m;
    }
}
