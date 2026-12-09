//! Weapon sprites and weapon actions: p_pspr.c.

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
    // ------------------------------------------------------------ psprites

    /// `P_SetPsprite`.
    pub(crate) fn set_psprite(&mut self, pn: usize, position: usize, mut stnum: i32) {
        loop {
            if stnum == 0 {
                // object removed itself
                self.players[pn].psprites[position].state = None;
                break;
            }
            let state = self.states[stnum as usize];
            {
                let psp = &mut self.players[pn].psprites[position];
                psp.state = Some(stnum);
                psp.tics = state.tics; // could be 0
                if state.misc1 != 0 {
                    // coordinate set
                    psp.sx = state.misc1 << FRACBITS;
                    psp.sy = state.misc2 << FRACBITS;
                }
            }
            // Call action routine.
            // Modified handling.
            if state.action != Action::None {
                self.psprite_action(state.action, pn, position);
                if self.players[pn].psprites[position].state.is_none() {
                    break;
                }
            }
            let cur = self.players[pn].psprites[position].state.expect("psprite state set");
            stnum = self.states[cur as usize].nextstate;
            if self.players[pn].psprites[position].tics != 0 {
                break;
            }
        }
    }

    pub(crate) fn psprite_action(&mut self, action: Action, pn: usize, position: usize) {
        match action {
            Action::Raise => self.a_raise(pn, position),
            Action::Lower => self.a_lower(pn, position),
            Action::WeaponReady => self.a_weapon_ready(pn, position),
            Action::Light0 => self.players[pn].extralight = 0,
            Action::Light1 => self.players[pn].extralight = 1,
            Action::Light2 => self.players[pn].extralight = 2,
            other => self.missing(&format!("weapon action {other:?}")),
        }
    }

    /// `P_BringUpWeapon`.
    pub(crate) fn bring_up_weapon(&mut self, pn: usize) {
        let p = &mut self.players[pn];
        if p.pendingweapon == WP_NOCHANGE {
            p.pendingweapon = p.readyweapon;
        }
        let pending = p.pendingweapon;
        if pending == WP_CHAINSAW {
            let mo = self.players[pn].mo.expect("player has a mobj");
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWUP);
        }
        let newstate = WEAPONINFO[pending as usize].upstate;
        let p = &mut self.players[pn];
        p.pendingweapon = WP_NOCHANGE;
        p.psprites[PS_WEAPON].sy = WEAPONBOTTOM;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `A_WeaponReady`.
    pub(crate) fn a_weapon_ready(&mut self, pn: usize, position: usize) {
        let mo = self.players[pn].mo.expect("player has a mobj");
        // get out of attack state
        let st = self.mo(mo).state;
        if st == info::S_PLAY_ATK1 || st == info::S_PLAY_ATK2 {
            self.set_mobj_state(mo, info::S_PLAY);
        }
        if self.players[pn].readyweapon == WP_CHAINSAW
            && self.players[pn].psprites[position].state == Some(info::S_SAW)
        {
            self.start_sound(SoundOrigin::Mobj(mo), sounds::SFX_SAWIDL);
        }
        // check for change
        //  if player is dead, put the weapon away
        let p = &self.players[pn];
        if p.pendingweapon != WP_NOCHANGE || p.health == 0 {
            // change weapon
            //  (pending weapon should allready be validated)
            let newstate = WEAPONINFO[p.readyweapon as usize].downstate;
            self.set_psprite(pn, PS_WEAPON, newstate);
            return;
        }
        // check for fire
        //  the missile launcher and bfg do not auto fire
        if p.cmd.buttons & BT_ATTACK != 0 {
            if p.attackdown == 0 || (p.readyweapon != WP_MISSILE && p.readyweapon != WP_BFG) {
                self.players[pn].attackdown = 1;
                self.missing("P_FireWeapon");
                return;
            }
        } else {
            self.players[pn].attackdown = 0;
        }
        // bob the weapon based on movement speed
        let leveltime = self.leveltime;
        let p = &mut self.players[pn];
        let mut angle = (128i32.wrapping_mul(leveltime) as usize) & FINEMASK;
        p.psprites[position].sx = FRACUNIT + fixed_mul(p.bob, finecosine(angle));
        angle &= FINEANGLES / 2 - 1;
        p.psprites[position].sy = WEAPONTOP + fixed_mul(p.bob, finesine(angle));
    }

    /// `A_Lower`.
    pub(crate) fn a_lower(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy += LOWERSPEED;
        // Is already down.
        if p.psprites[position].sy < WEAPONBOTTOM {
            return;
        }
        // Player is dead.
        if p.playerstate == PST_DEAD {
            p.psprites[position].sy = WEAPONBOTTOM;
            // don't bring weapon back up
            return;
        }
        // The old weapon has been lowered off the screen,
        // so change the weapon and start raising it
        if p.health == 0 {
            // Player is dead, so keep the weapon off screen.
            self.set_psprite(pn, PS_WEAPON, info::S_NULL);
            return;
        }
        p.readyweapon = p.pendingweapon;
        self.bring_up_weapon(pn);
    }

    /// `A_Raise`.
    pub(crate) fn a_raise(&mut self, pn: usize, position: usize) {
        let p = &mut self.players[pn];
        p.psprites[position].sy -= RAISESPEED;
        if p.psprites[position].sy > WEAPONTOP {
            return;
        }
        p.psprites[position].sy = WEAPONTOP;
        // The weapon has been raised all the way,
        //  so change to the ready state.
        let newstate = WEAPONINFO[p.readyweapon as usize].readystate;
        self.set_psprite(pn, PS_WEAPON, newstate);
    }

    /// `P_SetupPsprites`.
    pub(crate) fn setup_psprites(&mut self, pn: usize) {
        let p = &mut self.players[pn];
        // remove all psprites
        for psp in p.psprites.iter_mut() {
            psp.state = None;
        }
        // spawn the gun
        p.pendingweapon = p.readyweapon;
        self.bring_up_weapon(pn);
    }

    /// `P_MovePsprites`.
    pub(crate) fn move_psprites(&mut self, pn: usize) {
        for i in 0..NUMPSPRITES {
            // a null state means not active
            if let Some(st) = self.players[pn].psprites[i].state {
                // drop tic count and possibly change state
                // a -1 tic count never changes
                if self.players[pn].psprites[i].tics != -1 {
                    self.players[pn].psprites[i].tics -= 1;
                    if self.players[pn].psprites[i].tics == 0 {
                        let next = self.states[st as usize].nextstate;
                        self.set_psprite(pn, i, next);
                    }
                }
            }
        }
        let p = &mut self.players[pn];
        p.psprites[PS_FLASH].sx = p.psprites[PS_WEAPON].sx;
        p.psprites[PS_FLASH].sy = p.psprites[PS_WEAPON].sy;
    }
}
