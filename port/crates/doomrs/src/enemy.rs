//! Monster and thing actions: p_enemy.c.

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
    pub(crate) fn mobj_action(&mut self, action: Action, id: usize) {
        match action {
            Action::None => {}
            Action::Look => self.a_look(id),
            other => self.missing(&format!("mobj action {other:?}")),
        }
    }

    // ------------------------------------------------------------ enemies

    /// `P_LookForPlayers`.
    pub(crate) fn look_for_players(&mut self, actor: usize, allaround: bool) -> bool {
        let mut c = 0;
        let stop = (self.mo(actor).lastlook - 1) & 3;
        loop {
            let ll = self.mo(actor).lastlook;
            let advance = |w: &mut World| {
                let m = w.mo_mut(actor);
                m.lastlook = (m.lastlook + 1) & 3;
            };
            if !self.playeringame[ll as usize] {
                advance(self);
                continue;
            }
            let was = c;
            c += 1;
            if was == 2 || ll == stop {
                // done looking
                return false;
            }
            let player = &self.players[ll as usize];
            if player.health <= 0 {
                advance(self);
                continue; // dead
            }
            let pmo = player.mo.expect("player in game has a mobj");
            if !self.check_sight(actor, pmo) {
                advance(self);
                continue; // out of sight
            }
            if !allaround {
                let (a, p) = (self.mo(actor), self.mo(pmo));
                let an = point_to_angle2(a.x, a.y, p.x, p.y).wrapping_sub(a.angle);
                if an > ANG90 && an < ANG270 {
                    let dist = aprox_distance(p.x.wrapping_sub(a.x), p.y.wrapping_sub(a.y));
                    // if real close, react anyway
                    if dist > MELEERANGE {
                        advance(self);
                        continue; // behind back
                    }
                }
            }
            self.mo_mut(actor).target = Some(pmo);
            return true;
        }
    }

    /// `A_Look`.
    pub(crate) fn a_look(&mut self, actor: usize) {
        self.mo_mut(actor).threshold = 0; // any shot will wake up
        let sec = self.level.subsectors[self.mo(actor).subsector].sector;
        let targ = self.level.sectors[sec].soundtarget;
        let mut see = false;
        if let Some(t) = targ {
            if self.is_mobj(t) && self.mo(t).flags & info::MF_SHOOTABLE != 0 {
                self.mo_mut(actor).target = Some(t);
                if self.mo(actor).flags & info::MF_AMBUSH != 0 {
                    if self.check_sight(actor, t) {
                        see = true;
                    }
                } else {
                    see = true;
                }
            }
        }
        if !see && !self.look_for_players(actor, false) {
            return;
        }
        // go into chase state
        let info = self.mobjinfo[self.mo(actor).type_ as usize];
        if info.seesound != 0 {
            let sound = match info.seesound {
                sounds::SFX_POSIT1 | sounds::SFX_POSIT2 | sounds::SFX_POSIT3 => {
                    sounds::SFX_POSIT1 + self.rnd.p_random() % 3
                }
                sounds::SFX_BGSIT1 | sounds::SFX_BGSIT2 => sounds::SFX_BGSIT1 + self.rnd.p_random() % 2,
                s => s,
            };
            let t = self.mo(actor).type_;
            if t == info::MT_SPIDER || t == info::MT_CYBORG {
                // full volume
                self.start_sound(SoundOrigin::None, sound);
            } else {
                self.start_sound(SoundOrigin::Mobj(actor), sound);
            }
        }
        self.set_mobj_state(actor, info.seestate);
    }
}
