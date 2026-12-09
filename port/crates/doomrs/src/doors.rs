//! Doors: p_doors.c.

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
    /// `P_SpawnDoorCloseIn30`.
    pub(crate) fn spawn_door_close_in_30(&mut self, sec: usize) {
        let id = self.add_thinker(ThinkerKind::Door(Door {
            type_: VLD_NORMAL,
            sector: sec,
            topheight: 0,
            speed: VDOORSPEED,
            direction: 0,
            topwait: 0,
            topcountdown: 30 * TICRATE,
        }));
        let s = &mut self.level.sectors[sec];
        s.specialdata = Some(id);
        s.special = 0;
    }

    /// `P_SpawnDoorRaiseIn5Mins`.
    pub(crate) fn spawn_door_raise_in_5_mins(&mut self, sec: usize) {
        let topheight = self.find_lowest_ceiling_surrounding(sec).wrapping_sub(4 * FRACUNIT);
        let id = self.add_thinker(ThinkerKind::Door(Door {
            type_: VLD_RAISEIN5MINS,
            sector: sec,
            topheight,
            speed: VDOORSPEED,
            direction: 2,
            topwait: VDOORWAIT,
            topcountdown: 5 * 60 * TICRATE,
        }));
        let s = &mut self.level.sectors[sec];
        s.specialdata = Some(id);
        s.special = 0;
    }

    /// `T_VerticalDoor` (waiting states; moving doors are not ported yet).
    pub(crate) fn t_vertical_door(&mut self, id: usize) {
        let ThinkerKind::Door(mut d) = self.thinkers[id].kind else { return };
        let org = SoundOrigin::Sector(d.sector);
        match d.direction {
            0 => {
                // WAITING
                d.topcountdown -= 1;
                if d.topcountdown == 0 {
                    match d.type_ {
                        VLD_BLAZERAISE => {
                            d.direction = -1; // time to go back down
                            self.start_sound(org, sounds::SFX_BDCLS);
                        }
                        VLD_NORMAL => {
                            d.direction = -1; // time to go back down
                            self.start_sound(org, sounds::SFX_DORCLS);
                        }
                        VLD_CLOSE30THENOPEN => {
                            d.direction = 1;
                            self.start_sound(org, sounds::SFX_DOROPN);
                        }
                        _ => {}
                    }
                }
            }
            2 => {
                //  INITIAL WAIT
                d.topcountdown -= 1;
                if d.topcountdown == 0 && d.type_ == VLD_RAISEIN5MINS {
                    d.direction = 1;
                    d.type_ = VLD_NORMAL;
                    self.start_sound(org, sounds::SFX_DOROPN);
                }
            }
            -1 | 1 => self.missing("T_VerticalDoor: T_MovePlane"),
            _ => {}
        }
        self.thinkers[id].kind = ThinkerKind::Door(d);
    }
}
