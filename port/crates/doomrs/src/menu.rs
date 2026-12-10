//! The menus (m_menu.c): every menu and its drawing, the messages that
//! wait for a key, savegame names, quicksave and quickload, the function
//! keys, and quitting. The parts of g_game.c the menus call
//! (`G_DeferedInitNew`, `G_LoadGame`, `G_SaveGame`) set requests the main
//! loop carries out.

use crate::game::{Game, MusicEvent};
use crate::input::{
    Event, EV_KEYDOWN, KEY_BACKSPACE, KEY_DOWNARROW, KEY_ENTER, KEY_EQUALS, KEY_ESCAPE, KEY_F1, KEY_LEFTARROW, KEY_MINUS,
    KEY_PAUSE, KEY_RIGHTARROW, KEY_UPARROW,
};
use crate::mainloop::{MainLoop, GS_LEVEL};
use crate::sounds;
use crate::stbar::Patch;
use crate::video::{SCREENHEIGHT, SCREENWIDTH};
use crate::wad::WadError;
use crate::world::{GameMode, GameVersion, SoundOrigin};

pub const SAVESTRINGSIZE: usize = 24;
const SKULLXOFF: i32 = -32;
const LINEHEIGHT: i32 = 16;
const HU_FONTSTART: i32 = b'!' as i32;
const HU_FONTSIZE: i32 = (b'_' - b'!' + 1) as i32;
const KEY_F2: i32 = KEY_F1 + 1;
const KEY_F3: i32 = KEY_F1 + 2;
const KEY_F4: i32 = KEY_F1 + 3;
const KEY_F5: i32 = KEY_F1 + 4;
const KEY_F6: i32 = KEY_F1 + 5;
const KEY_F7: i32 = KEY_F1 + 6;
const KEY_F8: i32 = KEY_F1 + 7;
const KEY_F9: i32 = KEY_F1 + 8;
const KEY_F10: i32 = KEY_F1 + 9;
const KEY_F11: i32 = 0x80 + 0x57;
const KEY_CAPSLOCK: i32 = 0x80 + 0x3a;
const KEY_NUMLOCK: i32 = 0x80 + 0x45;
const KEY_SCRLCK: i32 = 0x80 + 0x46;
const KEY_MENU_CONFIRM: i32 = b'y' as i32;
const KEY_MENU_ABORT: i32 = b'n' as i32;

/// The game actions of g_game.c the menus start.
pub const GA_LOADGAME: i32 = 3;
pub const GA_SAVEGAME: i32 = 4;

const PRESSKEY: &str = "press a key.";
const PRESSYN: &str = "press y or n.";
const EMPTYSTRING: &[u8] = b"empty slot";

const DOOM1_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "please don't leave, there's more\ndemons to toast!",
    "let's beat it -- this is turning\ninto a bloodbath!",
    "i wouldn't leave if i were you.\ndos is much worse.",
    "you're trying to say you like dos\nbetter than me, right?",
    "don't leave yet -- there's a\ndemon around that corner!",
    "ya know, next time you come in here\ni'm gonna toast ya.",
    "go ahead and leave. see if i care.",
];

const DOOM2_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "you want to quit?\nthen, thou hast lost an eighth!",
    "don't go now, there's a \ndimensional shambler waiting\nat the dos prompt!",
    "get outta here and go back\nto your boring programs.",
    "if i were your boss, i'd \n deathmatch ya in a minute!",
    "look, bud. you leave now\nand you forfeit your body count!",
    "just leave. when you come\nback, i'll be waiting with a bat.",
    "you're lucky i don't smack\nyou for thinking about leaving.",
];

const QUITSOUNDS: [i32; 8] = [
    sounds::SFX_PLDETH,
    sounds::SFX_DMPAIN,
    sounds::SFX_POPAIN,
    sounds::SFX_SLOP,
    sounds::SFX_TELEPT,
    sounds::SFX_POSIT1,
    sounds::SFX_POSIT3,
    sounds::SFX_SGTATK,
];

const QUITSOUNDS2: [i32; 8] = [
    sounds::SFX_VILACT,
    sounds::SFX_GETPOW,
    sounds::SFX_BOSCUB,
    sounds::SFX_SLOP,
    sounds::SFX_SKESWG,
    sounds::SFX_KNTDTH,
    sounds::SFX_BSPACT,
    sounds::SFX_SGTATK,
];

/// The menus (`menu_t`s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuId {
    Main = 0,
    Episode,
    NewGame,
    Options,
    Read1,
    Read2,
    Sound,
    Load,
    Save,
}

/// A menu item's `routine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Routine {
    NewGame,
    Options,
    LoadGame,
    SaveGame,
    ReadThis,
    QuitDoom,
    Episode,
    ChooseSkill,
    EndGame,
    ChangeMessages,
    ChangeDetail,
    SizeDisplay,
    ChangeSensitivity,
    Sound,
    ReadThis2,
    FinishReadThis,
    SfxVol,
    MusicVol,
    LoadSelect,
    SaveSelect,
}

/// `messageRoutine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MsgRoutine {
    QuickSaveResponse,
    QuickLoadResponse,
    VerifyNightmare,
    EndGameResponse,
    QuitResponse,
}

/// `menuitem_t`.
#[derive(Clone, Copy, Debug)]
struct Item {
    status: i16,
    name: &'static [u8],
    routine: Option<Routine>,
    alpha_key: u8,
}

const fn it(status: i16, name: &'static [u8], routine: Option<Routine>, alpha_key: u8) -> Item {
    Item { status, name, routine, alpha_key }
}

/// `menu_t`.
#[derive(Clone, Debug)]
struct MenuDef {
    items: Vec<Item>,
    numitems: i16,
    prev: Option<MenuId>,
    x: i16,
    y: i16,
    last_on: i16,
}

/// m_menu.c's state.
#[derive(Clone, Debug)]
pub struct Menu {
    defs: Vec<MenuDef>,
    /// `menuactive`.
    pub active: bool,
    current: MenuId,
    item_on: i16,
    skull_anim_counter: i16,
    which_skull: usize,
    /// `messageToPrint` and the message.
    pub message_to_print: bool,
    message_string: Vec<u8>,
    message_last_menu_active: bool,
    message_needs_input: bool,
    message_routine: Option<MsgRoutine>,
    save_string_enter: bool,
    save_slot: usize,
    save_char_index: usize,
    save_old_string: [u8; SAVESTRINGSIZE],
    /// `savegamestrings` (NUL-terminated).
    pub savegamestrings: [[u8; SAVESTRINGSIZE]; 10],
    quick_save_slot: i32,
    epi: i32,
    /// `mouseSensitivity`, `sfxVolume`, `musicVolume`.
    mouse_sensitivity: i32,
    sfx_volume: i32,
    music_volume: i32,
    /// `inhelpscreens` (set by the read-this drawers, cleared by
    /// `M_Drawer`).
    pub inhelpscreens: bool,
}

/// The C string in a fixed buffer.
fn cstr(b: &[u8]) -> &[u8] {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    &b[..n]
}

/// `M_StringCopy` into a savegame string.
fn copy_str(dst: &mut [u8; SAVESTRINGSIZE], src: &[u8]) {
    let s = cstr(src);
    let n = s.len().min(SAVESTRINGSIZE - 1);
    dst[..n].copy_from_slice(&s[..n]);
    dst[n] = 0;
}

impl Menu {
    /// The menu definitions and `M_Init`.
    pub fn new(gamemode: GameMode, gameversion: GameVersion) -> Menu {
        use Routine as R;
        let def = |items: Vec<Item>, prev, x, y, last_on| MenuDef {
            numitems: items.len() as i16,
            items,
            prev,
            x,
            y,
            last_on,
        };
        let mut main = def(
            vec![
                it(1, b"M_NGAME", Some(R::NewGame), b'n'),
                it(1, b"M_OPTION", Some(R::Options), b'o'),
                it(1, b"M_LOADG", Some(R::LoadGame), b'l'),
                it(1, b"M_SAVEG", Some(R::SaveGame), b's'),
                // Another hickup with Special edition.
                it(1, b"M_RDTHIS", Some(R::ReadThis), b'r'),
                it(1, b"M_QUITG", Some(R::QuitDoom), b'q'),
            ],
            None,
            97,
            64,
            0,
        );
        let mut epi = def(
            vec![
                it(1, b"M_EPI1", Some(R::Episode), b'k'),
                it(1, b"M_EPI2", Some(R::Episode), b't'),
                it(1, b"M_EPI3", Some(R::Episode), b'i'),
                it(1, b"M_EPI4", Some(R::Episode), b't'),
            ],
            Some(MenuId::Main),
            48,
            63,
            0,
        );
        let mut newg = def(
            vec![
                it(1, b"M_JKILL", Some(R::ChooseSkill), b'i'),
                it(1, b"M_ROUGH", Some(R::ChooseSkill), b'h'),
                it(1, b"M_HURT", Some(R::ChooseSkill), b'h'),
                it(1, b"M_ULTRA", Some(R::ChooseSkill), b'u'),
                it(1, b"M_NMARE", Some(R::ChooseSkill), b'n'),
            ],
            Some(MenuId::Episode),
            48,
            63,
            2,
        );
        let options = def(
            vec![
                it(1, b"M_ENDGAM", Some(R::EndGame), b'e'),
                it(1, b"M_MESSG", Some(R::ChangeMessages), b'm'),
                it(1, b"M_DETAIL", Some(R::ChangeDetail), b'g'),
                it(2, b"M_SCRNSZ", Some(R::SizeDisplay), b's'),
                it(-1, b"", None, 0),
                it(2, b"M_MSENS", Some(R::ChangeSensitivity), b'm'),
                it(-1, b"", None, 0),
                it(1, b"M_SVOL", Some(R::Sound), b's'),
            ],
            Some(MenuId::Main),
            60,
            37,
            0,
        );
        let read1 = def(vec![it(1, b"", Some(R::ReadThis2), 0)], Some(MenuId::Main), 280, 185, 0);
        let read2 = def(vec![it(1, b"", Some(R::FinishReadThis), 0)], Some(MenuId::Read1), 330, 175, 0);
        let sound = def(
            vec![
                it(2, b"M_SFXVOL", Some(R::SfxVol), b's'),
                it(-1, b"", None, 0),
                it(2, b"M_MUSVOL", Some(R::MusicVol), b'm'),
                it(-1, b"", None, 0),
            ],
            Some(MenuId::Options),
            80,
            64,
            0,
        );
        let slots = |r| (0..6).map(|i| it(1, b"", Some(r), b'1' + i)).collect::<Vec<_>>();
        let load = def(slots(R::LoadSelect), Some(MenuId::Main), 80, 54, 0);
        let save = def(slots(R::SaveSelect), Some(MenuId::Main), 80, 54, 0);
        // M_Init's changes for the game mode
        if gamemode == GameMode::Commercial {
            main.items[4] = main.items[5];
            main.numitems -= 1;
            main.y += 8;
            newg.prev = Some(MenuId::Main);
        }
        if gameversion < GameVersion::Ultimate {
            epi.numitems -= 1;
        }
        Menu {
            defs: vec![main, epi, newg, options, read1, read2, sound, load, save],
            active: false,
            current: MenuId::Main,
            item_on: 0,
            skull_anim_counter: 10,
            which_skull: 0,
            message_to_print: false,
            message_string: Vec::new(),
            message_last_menu_active: false,
            message_needs_input: false,
            message_routine: None,
            save_string_enter: false,
            save_slot: 0,
            save_char_index: 0,
            save_old_string: [0; SAVESTRINGSIZE],
            savegamestrings: [[0; SAVESTRINGSIZE]; 10],
            quick_save_slot: -1,
            epi: 0,
            mouse_sensitivity: 5,
            sfx_volume: 8,
            music_volume: 8,
            inhelpscreens: false,
        }
    }

    fn cur(&self) -> &MenuDef {
        &self.defs[self.current as usize]
    }

    fn cur_mut(&mut self) -> &mut MenuDef {
        &mut self.defs[self.current as usize]
    }

    /// `M_SetupNextMenu`.
    fn setup_next_menu(&mut self, m: MenuId) {
        self.current = m;
        self.item_on = self.cur().last_on;
    }

    /// `M_StartControlPanel`.
    pub fn start_control_panel(&mut self) {
        if self.active {
            return;
        }
        self.active = true;
        self.current = MenuId::Main;
        self.item_on = self.cur().last_on;
    }

    /// `M_StartMessage`.
    fn start_message(&mut self, s: &[u8], routine: Option<MsgRoutine>, input: bool) {
        self.message_last_menu_active = self.active;
        self.message_to_print = true;
        self.message_string = s.to_vec();
        self.message_routine = routine;
        self.message_needs_input = input;
        self.active = true;
    }

    /// `M_Ticker`.
    pub fn ticker(&mut self) {
        self.skull_anim_counter -= 1;
        if self.skull_anim_counter <= 0 {
            self.which_skull ^= 1;
            self.skull_anim_counter = 8;
        }
    }

    /// `screenSize` from `screenblocks`.
    fn screen_size(screenblocks: i32) -> i32 {
        screenblocks - 3
    }
}

/// `M_StringWidth`.
fn string_width(font: &[Patch], s: &[u8]) -> i32 {
    let mut w = 0;
    for &ch in s {
        let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
        if !(0..HU_FONTSIZE).contains(&c) {
            w += 4;
        } else {
            w += font[c as usize].width();
        }
    }
    w
}

/// `M_StringHeight`.
fn string_height(font: &[Patch], s: &[u8]) -> i32 {
    let height = font[0].height();
    height + height * s.iter().filter(|&&c| c == b'\n').count() as i32
}

/// `M_WriteText`.
fn write_text(screen: &mut [u8], font: &[Patch], x: i32, y: i32, s: &[u8]) -> Result<(), WadError> {
    let (mut cx, mut cy) = (x, y);
    for &ch in s {
        if ch == 0 {
            break;
        }
        if ch == b'\n' {
            cx = x;
            cy += 12;
            continue;
        }
        let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
        if !(0..HU_FONTSIZE).contains(&c) {
            cx += 4;
            continue;
        }
        let w = font[c as usize].width();
        if cx + w > SCREENWIDTH as i32 {
            break;
        }
        font[c as usize].draw(screen, cx, cy)?;
        cx += w;
    }
    Ok(())
}

/// `IsNullKey`.
fn is_null_key(key: i32) -> bool {
    key == KEY_PAUSE || key == KEY_CAPSLOCK || key == KEY_SCRLCK || key == KEY_NUMLOCK
}

/// `P_SaveGameFile`.
pub fn save_game_file(slot: usize) -> String {
    format!("./.savegame/doomsav{slot}.dsg")
}

/// `P_TempSaveGameFile`.
pub fn temp_save_game_file() -> String {
    "./.savegame/temp.dsg".to_string()
}

/// The run stops: `I_Quit` (the harness ends the run there).
pub const QUIT: &str = "\u{0}quit";

impl MainLoop {
    fn start_sound(g: &mut Game, sfx: i32) {
        g.world.start_sound(SoundOrigin::None, sfx);
    }

    fn set_message(g: &mut Game, s: &str) {
        let cp = g.world.consoleplayer;
        g.world.players[cp].message = Some(s.to_string());
    }

    /// `M_ReadSaveStrings`.
    fn read_save_strings(&mut self) {
        for i in 0..6 {
            match std::fs::read(save_game_file(i)) {
                Err(_) => {
                    copy_str(&mut self.menu.savegamestrings[i], EMPTYSTRING);
                    self.menu.defs[MenuId::Load as usize].items[i].status = 0;
                }
                Ok(data) => {
                    // fread of SAVESTRINGSIZE bytes over the old string
                    let n = data.len().min(SAVESTRINGSIZE);
                    self.menu.savegamestrings[i][..n].copy_from_slice(&data[..n]);
                    self.menu.defs[MenuId::Load as usize].items[i].status = 1;
                }
            }
        }
    }

    /// `M_LoadSelect`.
    fn load_select(&mut self, g: &mut Game, choice: usize) {
        // G_LoadGame
        self.savename = save_game_file(choice);
        g.world.gameaction = GA_LOADGAME;
        self.menu.active = false;
    }

    /// `M_DoSave`.
    fn do_save(&mut self, slot: usize) {
        // G_SaveGame
        self.savegameslot = slot as i32;
        self.savedescription = cstr(&self.menu.savegamestrings[slot]).to_vec();
        self.input.sendsave = true;
        self.input.savegameslot = slot as i32;
        self.menu.active = false;
        if self.menu.quick_save_slot == -2 {
            self.menu.quick_save_slot = slot as i32;
        }
    }

    /// `M_SizeDisplay`.
    fn size_display(&mut self, choice: i32) {
        if let Some(v) = self.video.as_deref_mut() {
            v.size_display(choice != 0);
        }
    }

    /// `M_StartMessage` with a formatted string.
    fn message(&mut self, s: &str, routine: Option<MsgRoutine>, input: bool) {
        self.menu.start_message(s.as_bytes(), routine, input);
    }

    /// `M_QuitDOOM`.
    fn quit_doom(&mut self, g: &Game) {
        let msgs = if g.world.gamemode == GameMode::Commercial { &DOOM2_ENDMSG } else { &DOOM1_ENDMSG };
        let m = msgs[(self.gametic % 8) as usize];
        let s = format!("{m}\n\n(press y to quit to dos.)");
        // endstring[160]
        let s = &s.as_bytes()[..s.len().min(159)];
        self.menu.start_message(s, Some(MsgRoutine::QuitResponse), true);
    }

    /// `M_QuickSave`.
    fn quick_save(&mut self, g: &mut Game) {
        if !self.usergame {
            Self::start_sound(g, sounds::SFX_OOF);
            return;
        }
        if self.gamestate != GS_LEVEL {
            return;
        }
        if self.menu.quick_save_slot < 0 {
            self.menu.start_control_panel();
            self.read_save_strings();
            self.menu.setup_next_menu(MenuId::Save);
            self.menu.quick_save_slot = -2; // means to pick a slot now
            return;
        }
        let name = cstr(&self.menu.savegamestrings[self.menu.quick_save_slot as usize]);
        let s = format!(
            "quicksave over your game named\n\n'{}'?\n\n{PRESSYN}",
            String::from_utf8_lossy(name)
        );
        let s = &s.as_bytes()[..s.len().min(79)];
        self.menu.start_message(s, Some(MsgRoutine::QuickSaveResponse), true);
    }

    /// `M_QuickLoad`.
    fn quick_load(&mut self) {
        if self.menu.quick_save_slot < 0 {
            self.message(&format!("you haven't picked a quicksave slot yet!\n\n{PRESSKEY}"), None, false);
            return;
        }
        let name = cstr(&self.menu.savegamestrings[self.menu.quick_save_slot as usize]);
        let s = format!(
            "do you want to quickload the game named\n\n'{}'?\n\n{PRESSYN}",
            String::from_utf8_lossy(name)
        );
        let s = &s.as_bytes()[..s.len().min(79)];
        self.menu.start_message(s, Some(MsgRoutine::QuickLoadResponse), true);
    }

    /// `M_ChangeMessages`.
    fn change_messages(&mut self, g: &mut Game) {
        if let Some(v) = self.video.as_deref_mut() {
            v.hu.show_messages = !v.hu.show_messages;
            Self::set_message(g, if v.hu.show_messages { "Messages ON" } else { "Messages OFF" });
            v.hu.set_dontfuckwithme();
        }
    }

    /// `M_ChangeDetail`.
    fn change_detail(&mut self, g: &mut Game) {
        if let Some(v) = self.video.as_deref_mut() {
            v.detail = 1 - v.detail;
            v.set_view_size();
            Self::set_message(g, if v.detail == 0 { "High detail" } else { "Low detail" });
        }
    }

    /// `M_EndGame`.
    fn end_game(&mut self, g: &mut Game) {
        if !self.usergame {
            Self::start_sound(g, sounds::SFX_OOF);
            return;
        }
        self.message(&format!("are you sure you want to end the game?\n\n{PRESSYN}"), Some(MsgRoutine::EndGameResponse), true);
    }

    /// A menu item's routine.
    fn run_routine(&mut self, g: &mut Game, r: Routine, choice: i32) -> Result<(), WadError> {
        match r {
            Routine::NewGame => {
                if g.world.gamemode == GameMode::Commercial || g.world.gameversion == GameVersion::Chex {
                    self.menu.setup_next_menu(MenuId::NewGame);
                } else {
                    self.menu.setup_next_menu(MenuId::Episode);
                }
            }
            Routine::Options => self.menu.setup_next_menu(MenuId::Options),
            Routine::LoadGame => {
                self.menu.setup_next_menu(MenuId::Load);
                self.read_save_strings();
            }
            Routine::SaveGame => {
                if !self.usergame {
                    self.message(&format!("you can't save if you aren't playing!\n\n{PRESSKEY}"), None, false);
                    return Ok(());
                }
                if self.gamestate != GS_LEVEL {
                    return Ok(());
                }
                self.menu.setup_next_menu(MenuId::Save);
                self.read_save_strings();
            }
            Routine::ReadThis => self.menu.setup_next_menu(MenuId::Read1),
            Routine::QuitDoom => self.quit_doom(g),
            Routine::Episode => {
                let mut choice = choice;
                if g.world.gamemode == GameMode::Shareware && choice != 0 {
                    let s = format!(
                        "this is the shareware version of doom.\n\nyou need to order the entire trilogy.\n\n{PRESSKEY}"
                    );
                    self.message(&s, None, false);
                    self.menu.setup_next_menu(MenuId::Read1);
                    return Ok(());
                }
                if g.world.gamemode == GameMode::Registered && choice > 2 {
                    choice = 0;
                }
                self.menu.epi = choice;
                self.menu.setup_next_menu(MenuId::NewGame);
            }
            Routine::ChooseSkill => {
                if choice == 4 {
                    let s = format!("are you sure? this skill level\nisn't even remotely fair.\n\n{PRESSYN}");
                    self.message(&s, Some(MsgRoutine::VerifyNightmare), true);
                    return Ok(());
                }
                self.defered_init_new(g, choice, self.menu.epi + 1, 1);
                self.menu.active = false;
            }
            Routine::EndGame => self.end_game(g),
            Routine::ChangeMessages => self.change_messages(g),
            Routine::ChangeDetail => self.change_detail(g),
            Routine::SizeDisplay => self.size_display(choice),
            Routine::ChangeSensitivity => {
                let m = &mut self.menu;
                if choice == 0 {
                    if m.mouse_sensitivity != 0 {
                        m.mouse_sensitivity -= 1;
                    }
                } else if m.mouse_sensitivity < 9 {
                    m.mouse_sensitivity += 1;
                }
            }
            Routine::Sound => self.menu.setup_next_menu(MenuId::Sound),
            Routine::ReadThis2 => {
                if g.world.gameversion <= GameVersion::Doom19 && g.world.gamemode != GameMode::Commercial {
                    self.menu.setup_next_menu(MenuId::Read2);
                } else {
                    self.menu.setup_next_menu(MenuId::Main);
                }
            }
            Routine::FinishReadThis => self.menu.setup_next_menu(MenuId::Main),
            Routine::SfxVol => {
                let m = &mut self.menu;
                if choice == 0 {
                    if m.sfx_volume != 0 {
                        m.sfx_volume -= 1;
                    }
                } else if m.sfx_volume < 15 {
                    m.sfx_volume += 1;
                }
                // S_SetSfxVolume
                g.world.snd.sfx_volume = m.sfx_volume * 8;
            }
            Routine::MusicVol => {
                let m = &mut self.menu;
                if choice == 0 {
                    if m.music_volume != 0 {
                        m.music_volume -= 1;
                    }
                } else if m.music_volume < 15 {
                    m.music_volume += 1;
                }
                // S_SetMusicVolume: I_SetMusicVolume
                g.push_music(MusicEvent::Volume(m.music_volume * 8));
            }
            Routine::LoadSelect => self.load_select(g, choice as usize),
            Routine::SaveSelect => {
                let m = &mut self.menu;
                let c = choice as usize;
                m.save_string_enter = true;
                m.save_slot = c;
                m.save_old_string = m.savegamestrings[c];
                if cstr(&m.savegamestrings[c]) == EMPTYSTRING {
                    m.savegamestrings[c][0] = 0;
                }
                m.save_char_index = cstr(&m.savegamestrings[c]).len();
            }
        }
        Ok(())
    }

    /// `G_DeferedInitNew`.
    fn defered_init_new(&mut self, g: &mut Game, skill: i32, episode: i32, map: i32) {
        self.d_skill = skill;
        self.d_episode = episode;
        self.d_map = map;
        g.world.gameaction = crate::world::GA_NEWGAME;
    }

    /// A message's routine with the key that answered it.
    fn run_msg_routine(&mut self, g: &mut Game, r: MsgRoutine, key: i32) -> Result<(), WadError> {
        match r {
            MsgRoutine::QuickSaveResponse => {
                if key == KEY_MENU_CONFIRM {
                    self.do_save(self.menu.quick_save_slot as usize);
                    Self::start_sound(g, sounds::SFX_SWTCHX);
                }
            }
            MsgRoutine::QuickLoadResponse => {
                if key == KEY_MENU_CONFIRM {
                    self.load_select(g, self.menu.quick_save_slot as usize);
                    Self::start_sound(g, sounds::SFX_SWTCHX);
                }
            }
            MsgRoutine::VerifyNightmare => {
                if key == KEY_MENU_CONFIRM {
                    self.defered_init_new(g, 4, self.menu.epi + 1, 1);
                    self.menu.active = false;
                }
            }
            MsgRoutine::EndGameResponse => {
                if key == KEY_MENU_CONFIRM {
                    let on = self.menu.item_on;
                    self.menu.cur_mut().last_on = on;
                    self.menu.active = false;
                    self.start_title(g);
                }
            }
            MsgRoutine::QuitResponse => {
                if key == KEY_MENU_CONFIRM {
                    let sfx = if g.world.gamemode == GameMode::Commercial {
                        QUITSOUNDS2[((self.gametic >> 2) & 7) as usize]
                    } else {
                        QUITSOUNDS[((self.gametic >> 2) & 7) as usize]
                    };
                    Self::start_sound(g, sfx);
                    // (I_WaitVBL does nothing) I_Quit
                    self.quit = true;
                    return Err(WadError(QUIT.into()));
                }
            }
        }
        Ok(())
    }

    /// `M_Responder`.
    pub(crate) fn m_responder(&mut self, g: &mut Game, ev: &Event) -> Result<bool, WadError> {
        if ev.kind != EV_KEYDOWN {
            return Ok(false);
        }
        let key = ev.data1;
        let mut ch = ev.data2;
        // Save Game string input
        if self.menu.save_string_enter {
            let m = &mut self.menu;
            let slot = m.save_slot;
            match key {
                KEY_BACKSPACE => {
                    if m.save_char_index > 0 {
                        m.save_char_index -= 1;
                        m.savegamestrings[slot][m.save_char_index] = 0;
                    }
                }
                KEY_ESCAPE => {
                    m.save_string_enter = false;
                    let old = m.save_old_string;
                    copy_str(&mut m.savegamestrings[slot], &old);
                }
                KEY_ENTER => {
                    m.save_string_enter = false;
                    if m.savegamestrings[slot][0] != 0 {
                        self.do_save(slot);
                    }
                }
                _ => {
                    // vanilla_keyboard_mapping: the key, not the character
                    ch = key;
                    // toupper on an int
                    if (i32::from(b'a')..=i32::from(b'z')).contains(&ch) {
                        ch -= 32;
                    }
                    if ch != i32::from(b' ') && (ch - HU_FONTSTART < 0 || ch - HU_FONTSTART >= HU_FONTSIZE) {
                        return Ok(true);
                    }
                    let font = self.video.as_ref().map(|v| v.hu.font().to_vec()).unwrap_or_default();
                    let m = &mut self.menu;
                    if (32..=127).contains(&ch)
                        && m.save_char_index < SAVESTRINGSIZE - 1
                        && string_width(&font, cstr(&m.savegamestrings[slot])) < (SAVESTRINGSIZE as i32 - 2) * 8
                    {
                        m.savegamestrings[slot][m.save_char_index] = ch as u8;
                        m.save_char_index += 1;
                        m.savegamestrings[slot][m.save_char_index] = 0;
                    }
                }
            }
            return Ok(true);
        }
        // Take care of any messages that need input
        if self.menu.message_to_print {
            let m = &mut self.menu;
            if m.message_needs_input
                && key != i32::from(b' ')
                && key != KEY_ESCAPE
                && key != KEY_MENU_CONFIRM
                && key != KEY_MENU_ABORT
            {
                return Ok(false);
            }
            m.active = m.message_last_menu_active;
            m.message_to_print = false;
            if let Some(r) = m.message_routine {
                self.run_msg_routine(g, r, key)?;
            }
            self.menu.active = false;
            Self::start_sound(g, sounds::SFX_SWTCHX);
            return Ok(true);
        }
        // F-Keys
        if !self.menu.active {
            let automapactive = self.automap.automapactive;
            if key == KEY_MINUS || key == KEY_EQUALS {
                // Screen size down / up
                if automapactive {
                    return Ok(false);
                }
                self.size_display(if key == KEY_MINUS { 0 } else { 1 });
                Self::start_sound(g, sounds::SFX_STNMOV);
                return Ok(true);
            } else if key == KEY_F1 {
                // Help key
                self.menu.start_control_panel();
                self.menu.current = if g.world.gamemode == GameMode::Retail { MenuId::Read2 } else { MenuId::Read1 };
                self.menu.item_on = 0;
                Self::start_sound(g, sounds::SFX_SWTCHN);
                return Ok(true);
            } else if key == KEY_F2 {
                // Save
                self.menu.start_control_panel();
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.run_routine(g, Routine::SaveGame, 0)?;
                return Ok(true);
            } else if key == KEY_F3 {
                // Load
                self.menu.start_control_panel();
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.run_routine(g, Routine::LoadGame, 0)?;
                return Ok(true);
            } else if key == KEY_F4 {
                // Sound Volume
                self.menu.start_control_panel();
                self.menu.current = MenuId::Sound;
                self.menu.item_on = 0; // sfx_vol
                Self::start_sound(g, sounds::SFX_SWTCHN);
                return Ok(true);
            } else if key == KEY_F5 {
                // Detail toggle
                self.change_detail(g);
                Self::start_sound(g, sounds::SFX_SWTCHN);
                return Ok(true);
            } else if key == KEY_F6 {
                // Quicksave
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.quick_save(g);
                return Ok(true);
            } else if key == KEY_F7 {
                // End game
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.end_game(g);
                return Ok(true);
            } else if key == KEY_F8 {
                // Toggle messages
                self.change_messages(g);
                Self::start_sound(g, sounds::SFX_SWTCHN);
                return Ok(true);
            } else if key == KEY_F9 {
                // Quickload
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.quick_load();
                return Ok(true);
            } else if key == KEY_F10 {
                // Quit DOOM
                Self::start_sound(g, sounds::SFX_SWTCHN);
                self.quit_doom(g);
                return Ok(true);
            } else if key == KEY_F11 {
                // gamma toggle
                g.world.missing("gamma correction (F11)");
                return Ok(true);
            }
        }
        // Pop-up menu?
        if !self.menu.active {
            if key == KEY_ESCAPE {
                self.menu.start_control_panel();
                Self::start_sound(g, sounds::SFX_SWTCHN);
                return Ok(true);
            }
            return Ok(false);
        }
        // Keys usable within menu
        if key == KEY_DOWNARROW {
            // Move down to next item
            loop {
                let m = &mut self.menu;
                if m.item_on + 1 > m.cur().numitems - 1 {
                    m.item_on = 0;
                } else {
                    m.item_on += 1;
                }
                Self::start_sound(g, sounds::SFX_PSTOP);
                let m = &self.menu;
                if m.cur().items[m.item_on as usize].status != -1 {
                    break;
                }
            }
            return Ok(true);
        } else if key == KEY_UPARROW {
            // Move back up to previous item
            loop {
                let m = &mut self.menu;
                if m.item_on == 0 {
                    m.item_on = m.cur().numitems - 1;
                } else {
                    m.item_on -= 1;
                }
                Self::start_sound(g, sounds::SFX_PSTOP);
                let m = &self.menu;
                if m.cur().items[m.item_on as usize].status != -1 {
                    break;
                }
            }
            return Ok(true);
        } else if key == KEY_LEFTARROW || key == KEY_RIGHTARROW {
            // Slide slider left / right
            let item = self.menu.cur().items[self.menu.item_on as usize];
            if let Some(r) = item.routine {
                if item.status == 2 {
                    Self::start_sound(g, sounds::SFX_STNMOV);
                    self.run_routine(g, r, if key == KEY_LEFTARROW { 0 } else { 1 })?;
                }
            }
            return Ok(true);
        } else if key == KEY_ENTER {
            // Activate menu item
            let item = self.menu.cur().items[self.menu.item_on as usize];
            if let Some(r) = item.routine {
                if item.status != 0 {
                    let on = self.menu.item_on;
                    self.menu.cur_mut().last_on = on;
                    if item.status == 2 {
                        self.run_routine(g, r, 1)?; // right arrow
                        Self::start_sound(g, sounds::SFX_STNMOV);
                    } else {
                        self.run_routine(g, r, i32::from(on))?;
                        Self::start_sound(g, sounds::SFX_PISTOL);
                    }
                }
            }
            return Ok(true);
        } else if key == KEY_ESCAPE {
            // Deactivate menu
            let on = self.menu.item_on;
            self.menu.cur_mut().last_on = on;
            self.menu.active = false;
            Self::start_sound(g, sounds::SFX_SWTCHX);
            return Ok(true);
        } else if key == KEY_BACKSPACE {
            // Go back to previous menu
            let on = self.menu.item_on;
            self.menu.cur_mut().last_on = on;
            if let Some(prev) = self.menu.cur().prev {
                self.menu.current = prev;
                self.menu.item_on = self.menu.cur().last_on;
                Self::start_sound(g, sounds::SFX_SWTCHN);
            }
            return Ok(true);
        } else if ch != 0 || is_null_key(key) {
            // Keyboard shortcut? (alphaKey is a char: compared as signed)
            let m = &self.menu;
            let n = m.cur().numitems;
            let hit = |i: i16| i32::from(m.cur().items[i as usize].alpha_key as i8) == ch;
            let found = ((m.item_on + 1)..n).find(|&i| hit(i)).or_else(|| (0..=m.item_on).find(|&i| hit(i)));
            if let Some(i) = found {
                self.menu.item_on = i;
                Self::start_sound(g, sounds::SFX_PSTOP);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `M_Drawer`.
    /// (`showMessages`, `screenblocks` and `detailLevel` live with the
    /// video and are passed in: the video is out of the main loop while it
    /// draws.)
    pub(crate) fn m_drawer(
        &mut self,
        g: &mut Game,
        screen: &mut [u8],
        font: &[Patch],
        show_messages: bool,
        screenblocks: i32,
        detail: i32,
    ) -> Result<(), WadError> {
        self.menu.inhelpscreens = false;
        if self.menu.message_to_print {
            let s = self.menu.message_string.clone();
            let mut start = 0;
            let mut y = SCREENHEIGHT as i32 / 2 - string_height(font, &s) / 2;
            while start < s.len() {
                let rest = &s[start..];
                let line: Vec<u8> = match rest.iter().position(|&c| c == b'\n') {
                    Some(i) => {
                        // M_StringCopy into string[80], cut at the newline
                        let l = rest[..i.min(79)].to_vec();
                        start += i + 1;
                        l
                    }
                    None => {
                        let l = rest[..rest.len().min(79)].to_vec();
                        start += l.len();
                        l
                    }
                };
                let x = SCREENWIDTH as i32 / 2 - string_width(font, &line) / 2;
                write_text(screen, font, x as i16 as i32, y as i16 as i32, &line)?;
                y += font[0].height();
            }
            return Ok(());
        }
        if !self.menu.active {
            return Ok(());
        }
        let pd = |g: &mut Game, screen: &mut [u8], x: i32, y: i32, name: &[u8]| -> Result<(), WadError> {
            Patch::load(&mut g.wad, name)?.draw(screen, x, y)
        };
        // call Draw routine
        match self.menu.current {
            MenuId::Main => pd(g, screen, 94, 2, b"M_DOOM")?,
            MenuId::Episode => pd(g, screen, 54, 38, b"M_EPISOD")?,
            MenuId::NewGame => {
                pd(g, screen, 96, 14, b"M_NEWG")?;
                pd(g, screen, 54, 38, b"M_SKILL")?;
            }
            MenuId::Options => {
                let d = &self.menu.defs[MenuId::Options as usize];
                let (ox, oy) = (i32::from(d.x), i32::from(d.y));
                pd(g, screen, 108, 15, b"M_OPTTTL")?;
                let detail: &[u8] = if detail == 0 { b"M_GDHIGH" } else { b"M_GDLOW" };
                pd(g, screen, ox + 175, oy + LINEHEIGHT * 2, detail)?;
                let msg: &[u8] = if show_messages { b"M_MSGON" } else { b"M_MSGOFF" };
                pd(g, screen, ox + 120, oy + LINEHEIGHT, msg)?;
                self.draw_thermo(g, screen, ox, oy + LINEHEIGHT * 6, 10, self.menu.mouse_sensitivity)?;
                self.draw_thermo(g, screen, ox, oy + LINEHEIGHT * 4, 9, Menu::screen_size(screenblocks))?;
            }
            MenuId::Read1 => {
                // M_DrawReadThis1
                self.menu.inhelpscreens = true;
                let (lump, sx, sy): (&[u8], i16, i16) = match g.world.gameversion {
                    GameVersion::Doom1666 | GameVersion::Doom17 | GameVersion::Doom18 | GameVersion::Doom19
                    | GameVersion::Hacx => {
                        if g.world.gamemode == GameMode::Commercial {
                            (b"HELP", 330, 165)
                        } else {
                            (b"HELP2", 280, 185)
                        }
                    }
                    GameVersion::Ultimate | GameVersion::Chex => (b"HELP1", 330, 175),
                    GameVersion::Final | GameVersion::Final2 => (b"HELP", 330, 175),
                    _ => return Err(WadError("Unhandled game version".into())),
                };
                pd(g, screen, 0, 0, lump)?;
                let d = &mut self.menu.defs[MenuId::Read1 as usize];
                d.x = sx;
                d.y = sy;
            }
            MenuId::Read2 => {
                self.menu.inhelpscreens = true;
                pd(g, screen, 0, 0, b"HELP1")?;
            }
            MenuId::Sound => {
                let d = &self.menu.defs[MenuId::Sound as usize];
                let (sx, sy) = (i32::from(d.x), i32::from(d.y));
                pd(g, screen, 60, 38, b"M_SVOL")?;
                self.draw_thermo(g, screen, sx, sy + LINEHEIGHT, 16, self.menu.sfx_volume)?;
                self.draw_thermo(g, screen, sx, sy + LINEHEIGHT * 3, 16, self.menu.music_volume)?;
            }
            MenuId::Load | MenuId::Save => {
                let save = self.menu.current == MenuId::Save;
                pd(g, screen, 72, 28, if save { b"M_SAVEG" } else { b"M_LOADG" })?;
                let d = &self.menu.defs[MenuId::Load as usize];
                let (lx, ly) = (i32::from(d.x), i32::from(d.y));
                for i in 0..6 {
                    // M_DrawSaveLoadBorder
                    let (mut x, y) = (lx, ly + LINEHEIGHT * i);
                    pd(g, screen, x - 8, y + 7, b"M_LSLEFT")?;
                    for _ in 0..24 {
                        pd(g, screen, x, y + 7, b"M_LSCNTR")?;
                        x += 8;
                    }
                    pd(g, screen, x, y + 7, b"M_LSRGHT")?;
                    write_text(screen, font, lx, y, &self.menu.savegamestrings[i as usize])?;
                }
                if save && self.menu.save_string_enter {
                    let slot = self.menu.save_slot;
                    let i = string_width(font, cstr(&self.menu.savegamestrings[slot]));
                    write_text(screen, font, lx + i, ly + LINEHEIGHT * slot as i32, b"_")?;
                }
            }
        }
        let d = self.menu.cur();
        let (x, mut y) = (i32::from(d.x), i32::from(d.y));
        let items: Vec<Item> = d.items[..d.numitems as usize].to_vec();
        for item in items {
            if !item.name.is_empty() {
                pd(g, screen, x, y, item.name)?;
            }
            y += LINEHEIGHT;
        }
        let skull: &[u8] = if self.menu.which_skull == 0 { b"M_SKULL1" } else { b"M_SKULL2" };
        let d = self.menu.cur();
        pd(g, screen, x + SKULLXOFF, i32::from(d.y) - 5 + i32::from(self.menu.item_on) * LINEHEIGHT, skull)?;
        Ok(())
    }

    /// `M_DrawThermo`.
    fn draw_thermo(&self, g: &mut Game, screen: &mut [u8], x: i32, y: i32, width: i32, dot: i32) -> Result<(), WadError> {
        let mut xx = x;
        Patch::load(&mut g.wad, b"M_THERML")?.draw(screen, xx, y)?;
        xx += 8;
        let m = Patch::load(&mut g.wad, b"M_THERMM")?;
        for _ in 0..width {
            m.draw(screen, xx, y)?;
            xx += 8;
        }
        Patch::load(&mut g.wad, b"M_THERMR")?.draw(screen, xx, y)?;
        Patch::load(&mut g.wad, b"M_THERMO")?.draw(screen, (x + 8) + dot * 8, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commercial_main_menu() {
        let m = Menu::new(GameMode::Commercial, GameVersion::Doom19);
        let main = &m.defs[MenuId::Main as usize];
        assert_eq!((main.numitems, main.y), (5, 72));
        assert_eq!(main.items[4].name, b"M_QUITG");
        assert_eq!(m.defs[MenuId::NewGame as usize].prev, Some(MenuId::Main));
        assert_eq!(m.defs[MenuId::Episode as usize].numitems, 3);
        let u = Menu::new(GameMode::Retail, GameVersion::Ultimate);
        assert_eq!(u.defs[MenuId::Episode as usize].numitems, 4);
    }

    #[test]
    fn strings() {
        let mut s = [0u8; SAVESTRINGSIZE];
        copy_str(&mut s, b"empty slot");
        assert_eq!(cstr(&s), b"empty slot");
        assert!(is_null_key(KEY_PAUSE));
    }
}
