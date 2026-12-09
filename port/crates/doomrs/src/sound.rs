//! The sound effects system: s_sound.c, with the harness's logging sound
//! device (ref/harness/dg_harness.c).

#![allow(unused_variables)]
use crate::world::*;

/// Channels, the virtual clock and the device log.
#[derive(Clone, Debug, Default)]
pub struct SoundSystem {}

impl World {
    /// `S_StartSound`.
    pub fn start_sound(&mut self, origin: SoundOrigin, sfx: i32) {
        self.sounds.push(SoundRequest { origin, sfx });
    }

    /// `S_StopSound`.
    pub fn stop_sound(&mut self, origin: SoundOrigin) {}
}
