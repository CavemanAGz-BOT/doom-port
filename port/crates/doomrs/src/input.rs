//! Keyboard input: doomgeneric's `I_GetEvent` (i_input.c), the event queue
//! of d_event.c, and `G_BuildTiccmd`'s keyboard part with g_game.c's key
//! state (`gamekeydown`, `turnheld`, `sendpause`).

use crate::world::{TicCmd, BT_ATTACK, BT_CHANGE, BT_SPECIAL, BT_USE, BT_WEAPONSHIFT};

/// doomkeys.h.
pub const KEY_RIGHTARROW: i32 = 0xae;
pub const KEY_LEFTARROW: i32 = 0xac;
pub const KEY_UPARROW: i32 = 0xad;
pub const KEY_DOWNARROW: i32 = 0xaf;
pub const KEY_STRAFE_L: i32 = 0xa0;
pub const KEY_STRAFE_R: i32 = 0xa1;
pub const KEY_USE: i32 = 0xa2;
pub const KEY_FIRE: i32 = 0xa3;
pub const KEY_ESCAPE: i32 = 27;
pub const KEY_ENTER: i32 = 13;
pub const KEY_TAB: i32 = 9;
pub const KEY_BACKSPACE: i32 = 0x7f;
pub const KEY_PAUSE: i32 = 0xff;
pub const KEY_EQUALS: i32 = 0x3d;
pub const KEY_MINUS: i32 = 0x2d;
pub const KEY_RSHIFT: i32 = 0x80 + 0x36;
pub const KEY_RALT: i32 = 0x80 + 0x38;
pub const KEY_LALT: i32 = KEY_RALT;
pub const KEY_F1: i32 = 0x80 + 0x3b;
pub const KEY_F10: i32 = 0x80 + 0x44;
pub const KEY_F11: i32 = 0x80 + 0x57;
pub const KEY_F12: i32 = 0x80 + 0x58;

const NUMKEYS: usize = 256;
const MAXEVENTS: usize = 64;
const SLOWTURNTICS: i32 = 6;
const MAXPLMOVE: i32 = 0x32;
const FORWARDMOVE: [i32; 2] = [0x19, 0x32];
const SIDEMOVE: [i32; 2] = [0x18, 0x28];
const ANGLETURN: [i32; 3] = [640, 1280, 320];
const BTS_PAUSE: u8 = 1;

/// m_controls.c's defaults for the keys `G_BuildTiccmd` reads.
const KEY_STRAFE: usize = KEY_RALT as usize;
const KEY_SPEED: usize = KEY_RSHIFT as usize;
const WEAPON_KEYS: [u8; 8] = *b"12345678";

/// `evtype_t` (keyboard events only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvType {
    KeyDown,
    KeyUp,
}

/// `event_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: EvType,
    pub data1: i32,
    pub data2: i32,
}

/// i_input.c's `shiftxform`: the character a key types with shift down.
fn shiftxform(key: u8) -> u8 {
    const T: &[u8] = b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !\"#$%&\"()*+<_>?)!@#$%^&*(::<+>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[!]\"_'ABCDEFGHIJKLMNOPQRSTUVWXYZ{|}~\x7f";
    if (key as usize) < T.len() {
        T[key as usize]
    } else {
        0
    }
}

/// The input state.
#[derive(Clone, Debug)]
pub struct Input {
    events: [Event; MAXEVENTS],
    eventhead: usize,
    eventtail: usize,
    /// i_input.c's `shiftdown`.
    shiftdown: i32,
    /// g_game.c's `gamekeydown`.
    pub gamekeydown: [bool; NUMKEYS],
    turnheld: i32,
    /// `sendpause`.
    pub sendpause: bool,
}

impl Default for Input {
    fn default() -> Self {
        Self::new()
    }
}

impl Input {
    pub fn new() -> Input {
        Input {
            events: [Event { kind: EvType::KeyUp, data1: 0, data2: 0 }; MAXEVENTS],
            eventhead: 0,
            eventtail: 0,
            shiftdown: 0,
            gamekeydown: [false; NUMKEYS],
            turnheld: 0,
            sendpause: false,
        }
    }

    /// `D_PostEvent`.
    fn post_event(&mut self, ev: Event) {
        self.events[self.eventhead] = ev;
        self.eventhead = (self.eventhead + 1) % MAXEVENTS;
    }

    /// `D_PopEvent`.
    pub fn pop_event(&mut self) -> Option<Event> {
        if self.eventtail == self.eventhead {
            return None;
        }
        let ev = self.events[self.eventtail];
        self.eventtail = (self.eventtail + 1) % MAXEVENTS;
        Some(ev)
    }

    /// `I_GetEvent`: reads key events from `get_key` until it has none or
    /// after the first key-up.
    pub fn get_events(&mut self, mut get_key: impl FnMut() -> Option<(bool, u8)>) {
        while let Some((pressed, key)) = get_key() {
            // UpdateShiftStatus
            if i32::from(key) == KEY_RSHIFT {
                self.shiftdown += if pressed { 1 } else { -1 };
            }
            if pressed {
                // TranslateKey is the identity; GetTypedChar
                let ch = if self.shiftdown > 0 { shiftxform(key) } else { key };
                if key != 0 {
                    self.post_event(Event { kind: EvType::KeyDown, data1: i32::from(key), data2: i32::from(ch) });
                }
            } else {
                if key != 0 {
                    self.post_event(Event { kind: EvType::KeyUp, data1: i32::from(key), data2: 0 });
                }
                break;
            }
        }
    }

    /// The key part of `G_Responder` (after the responders of the HUD,
    /// status bar and automap): returns whether the event is eaten.
    pub fn game_key(&mut self, ev: &Event) -> bool {
        match ev.kind {
            EvType::KeyDown => {
                if ev.data1 == KEY_PAUSE {
                    self.sendpause = true;
                } else if (ev.data1 as usize) < NUMKEYS {
                    self.gamekeydown[ev.data1 as usize] = true;
                }
                true // eat key down events
            }
            EvType::KeyUp => {
                if (ev.data1 as usize) < NUMKEYS {
                    self.gamekeydown[ev.data1 as usize] = false;
                }
                false // always let key up events filter down
            }
        }
    }

    /// `G_BuildTiccmd` with no mouse or joystick (and no demo recording,
    /// so no low-resolution turning).
    pub fn build_ticcmd(&mut self) -> TicCmd {
        let mut cmd = TicCmd::default();
        let down = |k: i32| self.gamekeydown[k as usize];
        let strafe = self.gamekeydown[KEY_STRAFE];
        let speed = usize::from(self.gamekeydown[KEY_SPEED]);
        let mut forward = 0;
        let mut side = 0;
        let mut angleturn: i32 = 0;
        // use two stage accelerative turning on the keyboard
        if down(KEY_RIGHTARROW) || down(KEY_LEFTARROW) {
            self.turnheld += 1;
        } else {
            self.turnheld = 0;
        }
        let tspeed = if self.turnheld < SLOWTURNTICS { 2 } else { speed };
        let down = |k: i32| self.gamekeydown[k as usize];
        // let movement keys cancel each other out
        if strafe {
            if down(KEY_RIGHTARROW) {
                side += SIDEMOVE[speed];
            }
            if down(KEY_LEFTARROW) {
                side -= SIDEMOVE[speed];
            }
        } else {
            if down(KEY_RIGHTARROW) {
                angleturn -= ANGLETURN[tspeed];
            }
            if down(KEY_LEFTARROW) {
                angleturn += ANGLETURN[tspeed];
            }
        }
        if down(KEY_UPARROW) {
            forward += FORWARDMOVE[speed];
        }
        if down(KEY_DOWNARROW) {
            forward -= FORWARDMOVE[speed];
        }
        if down(KEY_STRAFE_L) {
            side -= SIDEMOVE[speed];
        }
        if down(KEY_STRAFE_R) {
            side += SIDEMOVE[speed];
        }
        // buttons (chatchar: HU_dequeueChatChar has nothing in single
        // player)
        if down(KEY_FIRE) {
            cmd.buttons |= BT_ATTACK;
        }
        if down(KEY_USE) {
            cmd.buttons |= BT_USE;
        }
        // weapon keys (no next/previous weapon keys are bound)
        for (i, &k) in WEAPON_KEYS.iter().enumerate() {
            if self.gamekeydown[k as usize] {
                cmd.buttons |= BT_CHANGE;
                cmd.buttons |= (i as u8) << BT_WEAPONSHIFT;
                break;
            }
        }
        forward = forward.clamp(-MAXPLMOVE, MAXPLMOVE);
        side = side.clamp(-MAXPLMOVE, MAXPLMOVE);
        cmd.forwardmove = forward as i8;
        cmd.sidemove = side as i8;
        cmd.angleturn = angleturn as i16;
        // special buttons
        if self.sendpause {
            self.sendpause = false;
            cmd.buttons = BT_SPECIAL | BTS_PAUSE;
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_table() {
        assert_eq!(shiftxform(b'a'), b'A');
        assert_eq!(shiftxform(b'1'), b'!');
        assert_eq!(shiftxform(b'='), b'+');
        assert_eq!(shiftxform(b'\''), b'"');
        assert_eq!(shiftxform(b'\\'), b'!');
        assert_eq!(shiftxform(127), 127);
        assert_eq!(shiftxform(0xae), 0);
    }

    #[test]
    fn get_event_stops_after_key_up() {
        let mut inp = Input::new();
        let mut keys = vec![(true, b'a'), (false, b'a'), (true, b'b')].into_iter();
        inp.get_events(|| keys.next());
        assert_eq!(inp.pop_event().map(|e| e.data1), Some(i32::from(b'a')));
        assert_eq!(inp.pop_event().map(|e| e.kind), Some(EvType::KeyUp));
        assert_eq!(inp.pop_event(), None);
        inp.get_events(|| keys.next());
        assert_eq!(inp.pop_event().map(|e| e.data1), Some(i32::from(b'b')));
    }

    #[test]
    fn turning_accelerates() {
        let mut inp = Input::new();
        inp.gamekeydown[KEY_LEFTARROW as usize] = true;
        let turns: Vec<i16> = (0..7).map(|_| inp.build_ticcmd().angleturn).collect();
        assert_eq!(turns, [320, 320, 320, 320, 320, 640, 640]);
    }
}
