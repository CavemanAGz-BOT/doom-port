//! The heads-up text: the message line of hu_stuff.c (`HU_Start`,
//! `HU_Ticker`, `HU_Drawer`) with the text lines of hu_lib.c. With the
//! full-width view the original never erases anything (`HU_Erase` only
//! works with a border), so erasing is not ported.

use crate::stbar::Patch;
use crate::video::{draw_patch, SCREENWIDTH};
use crate::wad::{Wad, WadError};
use crate::world::World;

const HU_FONTSTART: u8 = b'!';
const HU_FONTEND: u8 = b'_';
const HU_MSGX: i32 = 0;
const HU_MSGY: i32 = 0;
const HU_MSGTIMEOUT: i32 = 4 * 35;
const HU_MAXLINELENGTH: usize = 80;

/// The heads-up display's font and message state.
pub struct Hud {
    font: Vec<Patch>,
    /// The single line of `w_message`.
    line: Vec<u8>,
    message_on: bool,
    message_dontfuckwithme: bool,
    message_nottobefuckedwith: bool,
    message_counter: i32,
    /// `showMessages` (default 1).
    pub show_messages: bool,
}

impl Hud {
    /// `HU_Init`: loads the font.
    pub fn init(wad: &mut Wad) -> Result<Hud, WadError> {
        let mut font = Vec::new();
        for j in HU_FONTSTART..=HU_FONTEND {
            font.push(Patch::load(wad, format!("STCFN{j:03}").as_bytes())?);
        }
        Ok(Hud {
            font,
            line: Vec::new(),
            message_on: false,
            message_dontfuckwithme: false,
            message_nottobefuckedwith: false,
            message_counter: 0,
            show_messages: true,
        })
    }

    /// `HU_Start`.
    pub fn start(&mut self) {
        self.message_on = false;
        self.message_dontfuckwithme = false;
        self.message_nottobefuckedwith = false;
        // HUlib_initSText: the line is cleared.
        self.line.clear();
    }

    /// `HU_Ticker` (single player: no chat).
    pub fn ticker(&mut self, w: &mut World) {
        if self.message_counter != 0 {
            self.message_counter -= 1;
            if self.message_counter == 0 {
                self.message_on = false;
                self.message_nottobefuckedwith = false;
            }
        }
        if self.show_messages || self.message_dontfuckwithme {
            let cp = w.consoleplayer;
            let has = w.players[cp].message.is_some();
            if (has && !self.message_nottobefuckedwith) || (has && self.message_dontfuckwithme) {
                let msg = w.players[cp].message.take().unwrap_or_default();
                // HUlib_addMessageToSText: a new (cleared) line, then the
                // characters that fit.
                self.line.clear();
                for &c in msg.as_bytes() {
                    if self.line.len() == HU_MAXLINELENGTH {
                        break;
                    }
                    self.line.push(c);
                }
                self.message_on = true;
                self.message_counter = HU_MSGTIMEOUT;
                self.message_nottobefuckedwith = self.message_dontfuckwithme;
                self.message_dontfuckwithme = false;
            }
        }
    }

    /// `HU_Drawer` without the automap and chat: `HUlib_drawSText`.
    pub fn drawer(&self, screen: &mut [u8]) -> Result<(), WadError> {
        if !self.message_on {
            return Ok(());
        }
        // HUlib_drawTextLine, no cursor
        let mut x = HU_MSGX;
        for &ch in &self.line {
            let c = ch.to_ascii_uppercase();
            if c != b' ' && c >= HU_FONTSTART && c <= b'_' {
                let p = &self.font[(c - HU_FONTSTART) as usize];
                let w = p.width();
                if x + w > SCREENWIDTH as i32 {
                    break;
                }
                draw_patch(screen, x, HU_MSGY, &p.0, false)?;
                x += w;
            } else {
                x += 4;
                if x >= SCREENWIDTH as i32 {
                    break;
                }
            }
        }
        Ok(())
    }
}
