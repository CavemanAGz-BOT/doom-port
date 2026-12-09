//! Movement, collision, shooting and using: p_map.c and the level parts of
//! p_maputl.c (blockmap iterators, path traversal, line openings).

#![allow(unused_imports, unused_variables)]
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info;
use crate::world::*;

/// The globals p_map.c and p_maputl.c share between calls (`tmthing`,
/// `tmfloorz`, `linetarget`, `opentop`, ...).
#[derive(Clone, Debug, Default)]
pub struct MapVars {
    /// `linetarget`: the mobj the last `P_AimLineAttack`/`P_LineAttack` hit.
    pub linetarget: Option<usize>,
}

impl World {
    /// `P_TryMove`.
    pub fn try_move(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        self.missing("P_TryMove");
        false
    }

    /// `P_CheckPosition`.
    pub fn check_position(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        self.missing("P_CheckPosition");
        false
    }

    /// `P_TeleportMove`.
    pub fn teleport_move(&mut self, thing: usize, x: Fixed, y: Fixed) -> bool {
        self.missing("P_TeleportMove");
        false
    }

    /// `P_AimLineAttack`: returns the slope; sets `mv.linetarget`.
    pub fn aim_line_attack(&mut self, t1: usize, angle: u32, distance: Fixed) -> Fixed {
        self.missing("P_AimLineAttack");
        0
    }

    /// `P_LineAttack`.
    pub fn line_attack(&mut self, t1: usize, angle: u32, distance: Fixed, slope: Fixed, damage: i32) {
        self.missing("P_LineAttack");
    }

    /// `P_UseLines`.
    pub fn use_lines(&mut self, pn: usize) {
        self.missing("P_UseLines");
    }

    /// `P_RadiusAttack`.
    pub fn radius_attack(&mut self, spot: usize, source: Option<usize>, damage: i32) {
        self.missing("P_RadiusAttack");
    }

    /// `P_ChangeSector`: returns `nofit`.
    pub fn change_sector(&mut self, sector: usize, crunch: bool) -> bool {
        self.missing("P_ChangeSector");
        false
    }
}
