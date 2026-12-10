//! The heads-up display: hu_stuff.c and hu_lib.c in single player, the
//! message line at the top of the screen and the level title the automap
//! shows. (The chat line is never on.)

use crate::stbar::Patch;
use crate::video::SCREENWIDTH;
use crate::wad::{Wad, WadError};
use crate::world::{GameMode, GameVersion, World};

/// `mapnames` of hu_stuff.c (Doom 1 level titles).
const MAPNAMES: [&str; 45] = [
    "E1M1: Hangar",
    "E1M2: Nuclear Plant",
    "E1M3: Toxin Refinery",
    "E1M4: Command Control",
    "E1M5: Phobos Lab",
    "E1M6: Central Processing",
    "E1M7: Computer Station",
    "E1M8: Phobos Anomaly",
    "E1M9: Military Base",
    "E2M1: Deimos Anomaly",
    "E2M2: Containment Area",
    "E2M3: Refinery",
    "E2M4: Deimos Lab",
    "E2M5: Command Center",
    "E2M6: Halls of the Damned",
    "E2M7: Spawning Vats",
    "E2M8: Tower of Babel",
    "E2M9: Fortress of Mystery",
    "E3M1: Hell Keep",
    "E3M2: Slough of Despair",
    "E3M3: Pandemonium",
    "E3M4: House of Pain",
    "E3M5: Unholy Cathedral",
    "E3M6: Mt. Erebus",
    "E3M7: Limbo",
    "E3M8: Dis",
    "E3M9: Warrens",
    "E4M1: Hell Beneath",
    "E4M2: Perfect Hatred",
    "E4M3: Sever The Wicked",
    "E4M4: Unruly Evil",
    "E4M5: They Will Repent",
    "E4M6: Against Thee Wickedly",
    "E4M7: And Hell Followed",
    "E4M8: Unto The Cruel",
    "E4M9: Fear",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
];

/// `mapnames_commercial` of hu_stuff.c (Doom II level titles).
const MAPNAMES_COMMERCIAL: [&str; 32] = [
    "level 1: entryway",
    "level 2: underhalls",
    "level 3: the gantlet",
    "level 4: the focus",
    "level 5: the waste tunnels",
    "level 6: the crusher",
    "level 7: dead simple",
    "level 8: tricks and traps",
    "level 9: the pit",
    "level 10: refueling base",
    "level 11: 'o' of destruction!",
    "level 12: the factory",
    "level 13: downtown",
    "level 14: the inmost dens",
    "level 15: industrial zone",
    "level 16: suburbs",
    "level 17: tenements",
    "level 18: the courtyard",
    "level 19: the citadel",
    "level 20: gotcha!",
    "level 21: nirvana",
    "level 22: the catacombs",
    "level 23: barrels o' fun",
    "level 24: the chasm",
    "level 25: bloodfalls",
    "level 26: the abandoned mines",
    "level 27: monster condo",
    "level 28: the spirit world",
    "level 29: the living end",
    "level 30: icon of sin",
    "level 31: wolfenstein",
    "level 32: grosse",
];

/// What `HUlib_eraseTextLine` needs of the view: `R_VideoErase` copies
/// from the background buffer `R_FillBackScreen` drew.
pub struct EraseView<'a> {
    pub automapactive: bool,
    pub viewwindowx: i32,
    pub viewwindowy: i32,
    pub viewwidth: i32,
    pub viewheight: i32,
    pub background: Option<&'a [u8]>,
}

impl EraseView<'_> {
    /// `R_VideoErase`.
    pub fn video_erase(&self, screen: &mut [u8], ofs: i32, count: i32) {
        if let Some(b) = self.background {
            let (o, c) = (ofs as usize, count as usize);
            screen[o..o + c].copy_from_slice(&b[o..o + c]);
        }
    }
}

const HU_FONTSTART: u8 = b'!';
const HU_FONTEND: u8 = b'_';
const HU_MAXLINELENGTH: usize = 80;
const HU_MSGTIMEOUT: i32 = 4 * 35;

/// `hu_textline_t`.
#[derive(Clone, Debug, Default)]
struct TextLine {
    x: i32,
    y: i32,
    l: Vec<u8>,
    needsupdate: i32,
}

impl TextLine {
    /// `HUlib_clearTextLine`.
    fn clear(&mut self) {
        self.l.clear();
        self.needsupdate = 1;
    }

    /// `HUlib_addCharToTextLine`.
    fn add_char(&mut self, ch: u8) -> bool {
        if self.l.len() == HU_MAXLINELENGTH {
            false
        } else {
            self.l.push(ch);
            self.needsupdate = 4;
            true
        }
    }

    /// `HUlib_drawTextLine` without the cursor.
    fn draw(&self, screen: &mut [u8], font: &[Patch]) -> Result<(), WadError> {
        let mut x = self.x;
        for &ch in &self.l {
            let c = ch.to_ascii_uppercase();
            if c != b' ' && (HU_FONTSTART..=b'_').contains(&c) {
                let f = &font[(c - HU_FONTSTART) as usize];
                let w = f.width();
                if x + w > SCREENWIDTH as i32 {
                    break;
                }
                f.draw(screen, x, self.y)?;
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

    /// `HUlib_eraseTextLine`.
    fn erase(&mut self, screen: &mut [u8], font: &[Patch], v: &EraseView) {
        // Only erases when NOT in automap and the screen is reduced, and the
        // text must either need updating or refreshing (because of a recent
        // change back from the automap)
        if !v.automapactive && v.viewwindowx != 0 && self.needsupdate != 0 {
            let lh = font[0].height() + 1;
            let sw = SCREENWIDTH as i32;
            for y in self.y..self.y + lh {
                let yoffset = y * sw;
                if y < v.viewwindowy || y >= v.viewwindowy + v.viewheight {
                    v.video_erase(screen, yoffset, sw); // erase entire line
                } else {
                    v.video_erase(screen, yoffset, v.viewwindowx); // erase left border
                    v.video_erase(screen, yoffset + v.viewwindowx + v.viewwidth, v.viewwindowx);
                    // erase right border
                }
            }
        }
        if self.needsupdate != 0 {
            self.needsupdate -= 1;
        }
    }
}

/// The HUD's state.
#[derive(Clone, Debug)]
pub struct Hud {
    font: Vec<Patch>,
    /// `w_message` (one line).
    message: TextLine,
    message_laston: bool,
    message_on: bool,
    message_dontfuckwithme: bool,
    message_nottobefuckedwith: bool,
    message_counter: i32,
    headsupactive: bool,
    /// `w_title`.
    title: TextLine,
    /// `w_chat`'s line and `laston` (`chat_on` is always false).
    chat: TextLine,
    chat_laston: bool,
    altdown: bool,
    /// `showMessages` (the default config: on).
    pub show_messages: bool,
}

impl Hud {
    /// `HU_Init`.
    pub fn init(wad: &mut Wad) -> Result<Hud, WadError> {
        let mut font = Vec::new();
        for j in HU_FONTSTART..=HU_FONTEND {
            font.push(Patch::load(wad, format!("STCFN{j:03}").as_bytes())?);
        }
        Ok(Hud {
            font,
            message: TextLine::default(),
            message_laston: true,
            message_on: false,
            message_dontfuckwithme: false,
            message_nottobefuckedwith: false,
            message_counter: 0,
            headsupactive: false,
            title: TextLine::default(),
            chat: TextLine::default(),
            chat_laston: true,
            altdown: false,
            show_messages: true,
        })
    }

    /// `HU_Start`.
    pub fn start(&mut self, w: &World) {
        self.message_on = false;
        self.message_dontfuckwithme = false;
        self.message_nottobefuckedwith = false;
        // HUlib_initSText(&w_message, HU_MSGX, HU_MSGY, 1, ...)
        self.message_laston = true;
        self.message = TextLine { x: 0, y: 0, l: Vec::new(), needsupdate: 1 };
        // create the map title widget
        let h = self.font[0].height();
        self.title = TextLine { x: 0, y: 167 - h, l: Vec::new(), needsupdate: 1 };
        let s = if w.gameversion == GameVersion::Chex {
            MAPNAMES[(w.gamemap - 1) as usize]
        } else if w.gamemode == GameMode::Commercial {
            MAPNAMES_COMMERCIAL[(w.gamemap - 1) as usize]
        } else {
            MAPNAMES[((w.gameepisode - 1) * 9 + w.gamemap - 1) as usize]
        };
        for &c in s.as_bytes() {
            self.title.add_char(c);
        }
        // create the chat widget (HUlib_initIText at HU_INPUTX, HU_INPUTY)
        self.chat = TextLine { x: 0, y: h + 1, l: Vec::new(), needsupdate: 1 };
        self.chat_laston = true;
        self.headsupactive = true;
    }

    /// `HU_Responder` in single player: returns whether the event is eaten.
    pub fn responder(&mut self, keydown: bool, data1: i32) -> bool {
        use crate::input::{KEY_ENTER, KEY_LALT, KEY_RALT, KEY_RSHIFT};
        if data1 == KEY_RSHIFT {
            return false;
        } else if data1 == KEY_RALT || data1 == KEY_LALT {
            self.altdown = keydown;
            return false;
        }
        if !keydown {
            return false;
        }
        // (chat is never on; the chat keys only work in net games)
        if data1 == KEY_ENTER {
            // key_message_refresh
            self.message_on = true;
            self.message_counter = HU_MSGTIMEOUT;
            return true;
        }
        false
    }

    /// `HU_Ticker`: takes the console player's message.
    pub fn ticker(&mut self, w: &mut World) {
        // tick down message counter if message is up
        if self.message_counter != 0 {
            self.message_counter -= 1;
            if self.message_counter == 0 {
                self.message_on = false;
                self.message_nottobefuckedwith = false;
            }
        }
        if self.show_messages || self.message_dontfuckwithme {
            let cp = w.consoleplayer;
            // display message if necessary
            if w.players[cp].message.is_some() && (!self.message_nottobefuckedwith || self.message_dontfuckwithme) {
                let msg = w.players[cp].message.take().unwrap_or_default();
                // HUlib_addMessageToSText: HUlib_addLineToSText, then the
                // characters.
                self.message.clear();
                self.message.needsupdate = 4;
                for &c in msg.as_bytes() {
                    self.message.add_char(c);
                }
                self.message_on = true;
                self.message_counter = HU_MSGTIMEOUT;
                self.message_nottobefuckedwith = self.message_dontfuckwithme;
                self.message_dontfuckwithme = false;
            }
        }
        if w.netgame {
            w.missing("HU_Ticker: chat in a net game");
        }
    }

    /// `HU_Erase`.
    pub fn erase(&mut self, screen: &mut [u8], v: &EraseView) {
        // HUlib_eraseSText(&w_message)
        if self.message_laston && !self.message_on {
            self.message.needsupdate = 4;
        }
        self.message.erase(screen, &self.font, v);
        self.message_laston = self.message_on;
        // HUlib_eraseIText(&w_chat)
        if self.chat_laston {
            self.chat.needsupdate = 4;
        }
        self.chat.erase(screen, &self.font, v);
        self.chat_laston = false;
        // HUlib_eraseTextLine(&w_title)
        self.title.erase(screen, &self.font, v);
    }

    /// `HU_Drawer`.
    pub fn drawer(&self, screen: &mut [u8], automapactive: bool) -> Result<(), WadError> {
        if self.message_on {
            self.message.draw(screen, &self.font)?;
        }
        if automapactive {
            self.title.draw(screen, &self.font)?;
        }
        Ok(())
    }
}
