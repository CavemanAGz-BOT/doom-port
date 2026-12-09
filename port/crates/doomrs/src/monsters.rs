//! Special monsters of p_enemy.c: revenant, arch-vile, mancubus, pain
//! elemental and the boss brain.

use crate::world::*;

impl World {
    /// `A_SkelMissile`.
    pub(crate) fn a_skel_missile(&mut self, _actor: usize) {
        self.missing("A_SkelMissile");
    }

    /// `A_Tracer`.
    pub(crate) fn a_tracer(&mut self, _actor: usize) {
        self.missing("A_Tracer");
    }

    /// `A_SkelWhoosh`.
    pub(crate) fn a_skel_whoosh(&mut self, _actor: usize) {
        self.missing("A_SkelWhoosh");
    }

    /// `A_SkelFist`.
    pub(crate) fn a_skel_fist(&mut self, _actor: usize) {
        self.missing("A_SkelFist");
    }

    /// `A_VileChase`.
    pub(crate) fn a_vile_chase(&mut self, _actor: usize) {
        self.missing("A_VileChase");
    }

    /// `A_VileStart`.
    pub(crate) fn a_vile_start(&mut self, _actor: usize) {
        self.missing("A_VileStart");
    }

    /// `A_VileTarget`.
    pub(crate) fn a_vile_target(&mut self, _actor: usize) {
        self.missing("A_VileTarget");
    }

    /// `A_VileAttack`.
    pub(crate) fn a_vile_attack(&mut self, _actor: usize) {
        self.missing("A_VileAttack");
    }

    /// `A_StartFire`.
    pub(crate) fn a_start_fire(&mut self, _actor: usize) {
        self.missing("A_StartFire");
    }

    /// `A_FireCrackle`.
    pub(crate) fn a_fire_crackle(&mut self, _actor: usize) {
        self.missing("A_FireCrackle");
    }

    /// `A_Fire`.
    pub(crate) fn a_fire(&mut self, _actor: usize) {
        self.missing("A_Fire");
    }

    /// `A_FatRaise`.
    pub(crate) fn a_fat_raise(&mut self, _actor: usize) {
        self.missing("A_FatRaise");
    }

    /// `A_FatAttack1`.
    pub(crate) fn a_fat_attack1(&mut self, _actor: usize) {
        self.missing("A_FatAttack1");
    }

    /// `A_FatAttack2`.
    pub(crate) fn a_fat_attack2(&mut self, _actor: usize) {
        self.missing("A_FatAttack2");
    }

    /// `A_FatAttack3`.
    pub(crate) fn a_fat_attack3(&mut self, _actor: usize) {
        self.missing("A_FatAttack3");
    }

    /// `A_PainAttack`.
    pub(crate) fn a_pain_attack(&mut self, _actor: usize) {
        self.missing("A_PainAttack");
    }

    /// `A_PainDie`.
    pub(crate) fn a_pain_die(&mut self, _actor: usize) {
        self.missing("A_PainDie");
    }

    /// `A_BrainAwake`.
    pub(crate) fn a_brain_awake(&mut self, _actor: usize) {
        self.missing("A_BrainAwake");
    }

    /// `A_BrainSpit`.
    pub(crate) fn a_brain_spit(&mut self, _actor: usize) {
        self.missing("A_BrainSpit");
    }

    /// `A_SpawnSound`.
    pub(crate) fn a_spawn_sound(&mut self, _actor: usize) {
        self.missing("A_SpawnSound");
    }

    /// `A_SpawnFly`.
    pub(crate) fn a_spawn_fly(&mut self, _actor: usize) {
        self.missing("A_SpawnFly");
    }
}
