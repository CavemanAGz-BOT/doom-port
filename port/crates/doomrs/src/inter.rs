//! Picking things up, damage and death: p_inter.c.

#![allow(unused_imports, unused_variables)]
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::info;
use crate::world::*;

impl World {
    /// `P_TouchSpecialThing`.
    pub fn touch_special_thing(&mut self, special: usize, toucher: usize) {
        self.missing("P_TouchSpecialThing");
    }

    /// `P_DamageMobj`.
    pub fn damage_mobj(&mut self, target: usize, inflictor: Option<usize>, source: Option<usize>, damage: i32) {
        self.missing("P_DamageMobj");
    }
}
