//! The main loop with the harness's virtual clock: `D_DoomLoop` and
//! `doomgeneric_Tick` (d_main.c), `TryRunTics`/`NetUpdate`/`BuildNewTic`
//! (d_loop.c, single player, ticdup 1, the old sync code doomgeneric's
//! `D_StartNetGame` selects), `RunTic` (d_net.c),
//! `G_Ticker` (g_game.c), `I_GetTime`/`I_GetTimeMS`/`I_Sleep` (i_timer.c)
//! and the timing of `D_Display`'s screen wipe.
//!
//! The virtual clock (`World::snd.vclock`, ms) starts at 1000 and only
//! moves when the game sleeps or when the harness moves it forward.

use crate::bsp::{render_player_view, ViewSize};
use crate::display::{Melt as PixelMelt, Video};
use crate::finish::{self, Finale, Intermission, Next};
use crate::game::Game;
use crate::render::update_anims;
use crate::sounds;
use crate::video::draw_patch;
use crate::wad::WadError;
use crate::world::{
    GameMode, GameVersion, TicCmd, BT_SPECIAL, GA_COMPLETED, GA_LOADLEVEL, GA_NOTHING, GA_PLAYDEMO, GA_VICTORY,
    GA_WORLDDONE, MAXPLAYERS, PST_LIVE, PST_REBORN,
};

pub const GS_LEVEL: i32 = 0;
pub const GS_INTERMISSION: i32 = 1;
pub const GS_FINALE: i32 = 2;
pub const GS_DEMOSCREEN: i32 = 3;

const TICRATE: u32 = 35;
const BACKUPTICS: usize = 128;

/// Where the ticcmds come from and where each tic's state goes.
pub trait Hooks {
    /// `G_BuildTiccmd` for game tic `maketic`.
    fn build_ticcmd(&mut self, maketic: i32) -> TicCmd;
    /// `DG_HarnessAfterTicker`: called at the end of every `G_Ticker`.
    fn after_ticker(&mut self, g: &mut Game, ml: &MainLoop);
    /// `DG_DrawFrame` (`I_FinishUpdate`) of frame `n`, when the loop draws
    /// (`MainLoop::video`).
    fn frame(&mut self, _g: &mut Game, _n: i32, _v: &Video) {}
}

/// The demo loop of d_main.c and the demo playback of g_game.c.
#[derive(Clone, Debug, Default)]
pub struct DemoLoop {
    pub advancedemo: bool,
    pub demosequence: i32,
    pub pagetic: i32,
    pub pagename: &'static [u8],
    pub demoplayback: bool,
    pub netdemo: bool,
    defdemoname: &'static [u8],
    demobuffer: Vec<u8>,
    demo_p: usize,
    longtics: bool,
}

/// `DEMOMARKER`: the end of a demo's ticcmds.
const DEMOMARKER: u8 = 0x80;
/// `DOOM_191_VERSION`: demos with long tics.
const DOOM_191_VERSION: u8 = 111;

/// The loop's state: d_loop.c's and i_timer.c's statics.

pub struct MainLoop {
    /// `basetime` of i_timer.c (0: not read yet).
    basetime: u32,
    maketic: i32,
    lasttime: i32,
    skiptics: i32,
    oldentertics: i32,
    ticdata: Vec<TicCmd>,
    /// `gametic`.
    pub gametic: i32,
    /// `gamestate`.
    pub gamestate: i32,
    /// `wipegamestate` of d_main.c.
    pub wipegamestate: i32,
    /// Frames presented (`DG_DrawFrame` calls).
    pub framecount: i32,
    /// The view size `D_Display` draws with (screenblocks 10, high detail).
    vs: ViewSize,
    /// The intermission and the finale.
    wi: Intermission,
    fin: Finale,
    /// The display, when frames are drawn (game mode).
    pub video: Option<Box<Video>>,
    /// The title and demo loop.
    pub demo: DemoLoop,
}

impl Default for MainLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl MainLoop {
    pub fn new() -> MainLoop {
        MainLoop {
            basetime: 0,
            maketic: 0,
            lasttime: 0,
            skiptics: 0,
            oldentertics: 0,
            ticdata: vec![TicCmd::default(); BACKUPTICS],
            gametic: 0,
            gamestate: GS_LEVEL,
            wipegamestate: GS_DEMOSCREEN,
            framecount: 0,
            vs: ViewSize::new(10, 0),
            wi: Intermission::default(),
            fin: Finale::default(),
            video: None,
            demo: DemoLoop::default(),
        }
    }

    /// `D_StartTitle`.
    pub fn start_title(&mut self, g: &mut Game) {
        g.world.gameaction = GA_NOTHING;
        self.demo.demosequence = -1;
        // D_AdvanceDemo
        self.demo.advancedemo = true;
    }

    /// `ST_Start` and `HU_Start`, which `P_SpawnPlayer` runs for the
    /// console player.
    fn st_hu_start(&mut self, g: &mut Game) {
        if !g.world.st_hu_start {
            return;
        }
        g.world.st_hu_start = false;
        if let Some(v) = self.video.as_mut() {
            if v.st.start(&g.world) {
                v.set_palette(0);
            }
            v.hu.start();
        }
    }

    /// `D_DoAdvanceDemo`.
    fn do_advance_demo(&mut self, g: &mut Game) -> Result<(), WadError> {
        let cp = g.world.consoleplayer;
        g.world.players[cp].playerstate = PST_LIVE; // not reborn
        self.demo.advancedemo = false;
        g.world.gameaction = GA_NOTHING;
        let commercial = g.world.gamemode == GameMode::Commercial;
        let v = g.world.gameversion;
        self.demo.demosequence = if v == GameVersion::Ultimate || v == GameVersion::Final {
            (self.demo.demosequence + 1) % 7
        } else {
            (self.demo.demosequence + 1) % 6
        };
        match self.demo.demosequence {
            0 => {
                self.demo.pagetic = if commercial { TICRATE as i32 * 11 } else { 170 };
                self.gamestate = GS_DEMOSCREEN;
                self.demo.pagename = b"TITLEPIC";
                g.change_music(if commercial { sounds::MUS_DM2TTL } else { sounds::MUS_INTRO }, false)?;
            }
            1 => self.defered_play_demo(g, b"demo1"),
            2 => {
                self.demo.pagetic = 200;
                self.gamestate = GS_DEMOSCREEN;
                self.demo.pagename = b"CREDIT";
            }
            3 => self.defered_play_demo(g, b"demo2"),
            4 => {
                self.gamestate = GS_DEMOSCREEN;
                if commercial {
                    self.demo.pagetic = TICRATE as i32 * 11;
                    self.demo.pagename = b"TITLEPIC";
                    g.change_music(sounds::MUS_DM2TTL, false)?;
                } else {
                    self.demo.pagetic = 200;
                    self.demo.pagename = if g.world.gamemode == GameMode::Retail { b"CREDIT" } else { b"HELP2" };
                }
            }
            5 => self.defered_play_demo(g, b"demo3"),
            _ => self.defered_play_demo(g, b"demo4"),
        }
        Ok(())
    }

    /// `G_DeferedPlayDemo`.
    fn defered_play_demo(&mut self, g: &mut Game, name: &'static [u8]) {
        self.demo.defdemoname = name;
        g.world.gameaction = GA_PLAYDEMO;
    }

    /// `G_DoPlayDemo`.
    fn do_play_demo(&mut self, g: &mut Game) -> Result<(), WadError> {
        g.world.gameaction = GA_NOTHING;
        let lump = g.wad.get_num_for_name(self.demo.defdemoname)?;
        self.demo.demobuffer = g.wad.cache_lump_num(lump)?.to_vec();
        self.demo.demo_p = 0;
        let demoversion = self.demo_byte();
        if demoversion == 109 {
            // G_VanillaVersionCode
            self.demo.longtics = false;
        } else if demoversion == DOOM_191_VERSION {
            // demo recorded with cph's modified "v1.91" doom exe
            self.demo.longtics = true;
        }
        // (otherwise the harness build only prints a warning)
        let skill = i32::from(self.demo_byte());
        let episode = i32::from(self.demo_byte());
        let map = i32::from(self.demo_byte());
        let w = &mut g.world;
        w.deathmatch = i32::from(self.demo_byte());
        g.opts.respawnparm = self.demo_byte() != 0;
        g.opts.fastparm = self.demo_byte() != 0;
        g.opts.nomonsters = self.demo_byte() != 0;
        g.world.nomonsters = g.opts.nomonsters;
        g.world.consoleplayer = usize::from(self.demo_byte());
        for i in 0..MAXPLAYERS {
            g.world.playeringame[i] = self.demo_byte() != 0;
        }
        if g.world.playeringame[1] {
            g.world.netgame = true;
            self.demo.netdemo = true;
        }
        // G_InitNew, whose G_DoLoadLevel sets the game state first
        self.demo.demoplayback = false;
        if self.wipegamestate == GS_LEVEL {
            self.wipegamestate = -1; // force a wipe
        }
        self.gamestate = GS_LEVEL;
        g.init_new(skill, episode, map)?;
        g.world.gameaction = GA_NOTHING;
        self.demo.demoplayback = true;
        Ok(())
    }

    /// The next byte of the demo (past its end, the zone's zero padding).
    fn demo_byte(&mut self) -> u8 {
        let b = self.demo.demobuffer.get(self.demo.demo_p).copied().unwrap_or(0);
        self.demo.demo_p += 1;
        b
    }

    /// `G_ReadDemoTiccmd`.
    fn read_demo_ticcmd(&mut self, g: &mut Game, cmd: &mut TicCmd) {
        if self.demo.demobuffer.get(self.demo.demo_p).copied().unwrap_or(0) == DEMOMARKER {
            // end of demo data stream
            self.check_demo_status(g);
            return;
        }
        cmd.forwardmove = self.demo_byte() as i8;
        cmd.sidemove = self.demo_byte() as i8;
        // If this is a longtics demo, read back in higher resolution
        if self.demo.longtics {
            let lo = self.demo_byte();
            let hi = self.demo_byte();
            cmd.angleturn = i16::from_le_bytes([lo, hi]);
        } else {
            cmd.angleturn = (u16::from(self.demo_byte()) << 8) as i16;
        }
        cmd.buttons = self.demo_byte();
    }

    /// `G_CheckDemoStatus` for a demo being played back.
    fn check_demo_status(&mut self, g: &mut Game) {
        if self.demo.demoplayback {
            self.demo.demoplayback = false;
            self.demo.netdemo = false;
            g.world.netgame = false;
            g.world.deathmatch = 0;
            for i in 1..MAXPLAYERS {
                g.world.playeringame[i] = false;
            }
            g.opts.respawnparm = false;
            g.opts.fastparm = false;
            g.opts.nomonsters = false;
            g.world.nomonsters = false;
            g.world.consoleplayer = 0;
            // D_AdvanceDemo
            self.demo.advancedemo = true;
        }
    }

    fn get_ticks(&mut self, g: &Game) -> u32 {
        let ticks = g.world.snd.vclock;
        if self.basetime == 0 {
            self.basetime = ticks;
        }
        ticks
    }

    /// `I_GetTime`.
    fn get_time(&mut self, g: &Game) -> i32 {
        let ticks = self.get_ticks(g).wrapping_sub(self.basetime);
        (ticks.wrapping_mul(TICRATE) / 1000) as i32
    }

    /// `I_GetTimeMS`.
    fn get_time_ms(&mut self, g: &Game) -> i32 {
        self.get_ticks(g).wrapping_sub(self.basetime) as i32
    }

    /// `I_Sleep`.
    fn sleep(g: &mut Game, ms: u32) {
        g.world.snd.vclock = g.world.snd.vclock.wrapping_add(ms);
    }

    /// `GetAdjustedTime`.
    fn adjusted_time(&mut self, g: &Game) -> i32 {
        let time_ms = self.get_time_ms(g);
        time_ms.wrapping_mul(TICRATE as i32) / 1000
    }

    /// `BuildNewTic`.
    fn build_new_tic(&mut self, hooks: &mut dyn Hooks) -> bool {
        let gameticdiv = self.gametic;
        // (new_sync is false)
        if self.maketic - gameticdiv >= 5 {
            return false;
        }
        let cmd = hooks.build_ticcmd(self.maketic);
        self.ticdata[self.maketic as usize % BACKUPTICS] = cmd;
        self.maketic += 1;
        true
    }

    /// `NetUpdate`.
    fn net_update(&mut self, g: &Game, hooks: &mut dyn Hooks) {
        // check time
        let nowtime = self.adjusted_time(g);
        let mut newtics = nowtime - self.lasttime;
        self.lasttime = nowtime;
        if self.skiptics <= newtics {
            newtics -= self.skiptics;
            self.skiptics = 0;
        } else {
            self.skiptics -= newtics;
            newtics = 0;
        }
        // build new ticcmds for console player
        for _ in 0..newtics {
            if !self.build_new_tic(hooks) {
                break;
            }
        }
    }

    /// `TryRunTics`.
    pub fn try_run_tics(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // get real tics
        let entertic = self.get_time(g);
        let realtics = entertic - self.oldentertics;
        self.oldentertics = entertic;
        self.net_update(g, hooks);
        let mut lowtic = self.maketic;
        let availabletics = lowtic - self.gametic;
        // decide how many tics to run (the old sync code)
        let mut counts = if realtics < availabletics - 1 {
            realtics + 1
        } else if realtics < availabletics {
            realtics
        } else {
            availabletics
        };
        if counts < 1 {
            counts = 1;
        }
        // wait for new tics if needed
        while lowtic < self.gametic + counts {
            self.net_update(g, hooks);
            lowtic = self.maketic;
            if lowtic < self.gametic {
                return Err(WadError("TryRunTics: lowtic < gametic".into()));
            }
            // Don't stay in this loop forever.  The menu is still running,
            // so return to update the screen
            if self.get_time(g) - entertic > 0 {
                return Ok(());
            }
            Self::sleep(g, 1);
        }
        // run the count * ticdup dics
        while counts > 0 {
            counts -= 1;
            let slot = self.gametic as usize % BACKUPTICS;
            let cmd = self.ticdata[slot];
            if self.demo.advancedemo {
                self.do_advance_demo(g)?;
            }
            self.g_ticker(g, cmd, hooks)?;
            self.gametic += 1;
            g.gametic = self.gametic;
            g.world.gametic = self.gametic;
            // modify command for duplicated tics
            let c = &mut self.ticdata[slot];
            c.chatchar = 0;
            if c.buttons & BT_SPECIAL != 0 {
                c.buttons = 0;
            }
            self.net_update(g, hooks); // check for new console commands
            if g.world.unimplemented.is_some() {
                return Ok(());
            }
        }
        Ok(())
    }

    /// `G_Ticker` (single player, no demo).
    fn g_ticker(&mut self, g: &mut Game, cmd: TicCmd, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // do player reborns if needed
        for i in 0..MAXPLAYERS {
            if g.world.playeringame[i] && g.world.players[i].playerstate == PST_REBORN {
                // G_DoReborn: reload the level from scratch
                g.world.gameaction = GA_LOADLEVEL;
            }
        }
        // do things to change the game state
        while g.world.gameaction != GA_NOTHING {
            match g.world.gameaction {
                GA_LOADLEVEL => self.do_load_level(g)?,
                GA_PLAYDEMO => self.do_play_demo(g)?,
                GA_COMPLETED => {
                    // G_DoCompleted
                    if let Some(wm) = finish::do_completed(g) {
                        self.gamestate = GS_INTERMISSION;
                        self.wi.start(g, wm);
                    }
                }
                GA_VICTORY => self.start_finale(g)?,
                GA_WORLDDONE => {
                    // G_DoWorldDone
                    self.gamestate = GS_LEVEL;
                    g.world.gamemap = self.wi.next_map() + 1;
                    self.do_load_level(g)?;
                    g.world.gameaction = GA_NOTHING;
                }
                other => {
                    g.world.missing(&format!("gameaction {other}"));
                    return Ok(());
                }
            }
        }
        self.st_hu_start(g);
        // get commands
        for i in 0..MAXPLAYERS {
            if g.world.playeringame[i] {
                // netcmds: only the console player's is built; the others
                // are zero.
                let mut c = if i == g.world.consoleplayer { cmd } else { TicCmd::default() };
                if self.demo.demoplayback {
                    self.read_demo_ticcmd(g, &mut c);
                }
                g.world.players[i].cmd = c;
                // check for turbo cheats: forwardmove > TURBOTHRESHOLD
                if i32::from(g.world.players[i].cmd.forwardmove) > 0x32 {
                    g.world.missing("turbo message");
                }
            }
        }
        // check for special buttons
        let cp = g.world.consoleplayer;
        if g.world.players[cp].cmd.buttons & BT_SPECIAL != 0 {
            g.world.missing("special buttons (pause, savegame)");
        }
        if self.gamestate == GS_LEVEL {
            // P_Ticker
            g.world.ticker();
            if let Some(v) = self.video.as_mut() {
                // P_UpdateSpecials' flat and texture animations
                update_anims(&v.anims, &mut g.rd, g.world.leveltime - 1);
                v.st.ticker(&mut g.world);
                v.hu.ticker(&mut g.world);
            } else {
                // ST_Ticker: st_randomnumber = M_Random ()
                g.world.rnd.m_random();
                // HU_Ticker: the message is shown, and taken from the player.
                g.world.players[cp].message = None;
            }
        } else if self.gamestate == GS_INTERMISSION {
            if self.wi.ticker(g)? == Next::WorldDone && finish::world_done(g) {
                self.start_finale(g)?;
            }
        } else if self.gamestate == GS_FINALE {
            if self.fin.ticker(g)? == Next::ForceWipe {
                self.wipegamestate = -1;
            }
        } else if self.gamestate == GS_DEMOSCREEN {
            // D_PageTicker
            self.demo.pagetic -= 1;
            if self.demo.pagetic < 0 {
                self.demo.advancedemo = true;
            }
        }
        hooks.after_ticker(g, self);
        Ok(())
    }

    /// `F_StartFinale`.
    fn start_finale(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.gamestate = GS_FINALE;
        self.fin.start(g)
    }

    /// `G_DoLoadLevel`.
    fn do_load_level(&mut self, g: &mut Game) -> Result<(), WadError> {
        if self.wipegamestate == GS_LEVEL {
            self.wipegamestate = -1; // force a wipe
        }
        self.gamestate = GS_LEVEL;
        g.do_load_level()?;
        g.world.gameaction = GA_NOTHING;
        Ok(())
    }

    /// `D_Display` as far as the simulation and the clock see it: the 3D
    /// view (it marks lines seen for the automap), the wipe's random numbers
    /// and sleeps, and the frames presented.
    pub fn display(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        if let Some(mut v) = self.video.take() {
            let r = self.display_video(g, &mut v, hooks);
            self.video = Some(v);
            return r;
        }
        self.display_counts(g);
        Ok(())
    }

    /// `I_FinishUpdate`.
    fn finish_update(&mut self, g: &mut Game, v: &Video, hooks: &mut dyn Hooks) {
        hooks.frame(g, self.framecount, v);
        self.framecount += 1;
    }

    /// `D_Display` with its pixels.
    fn display_video(&mut self, g: &mut Game, v: &mut Video, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // change the view size if needed
        if v.setsizeneeded {
            v.setsizeneeded = false;
            v.r.set_view_size(10, 0);
            v.oldgamestate = -1; // force background redraw
        }
        let viewheight = self.vs.viewheight;
        // save the current screen if about to wipe
        let wipe = self.gamestate != self.wipegamestate;
        if wipe {
            v.wipe_start = v.r.screen.clone();
        }
        // (HU_Erase erases nothing with the full-width view)
        // do buffered drawing
        match self.gamestate {
            GS_LEVEL => {
                if self.gametic != 0 {
                    let redrawsbar = wipe || (viewheight != 200 && v.fullscreen);
                    if let Some(p) = v.st.drawer(&g.world, viewheight == 200, redrawsbar, false, &mut v.r.screen)? {
                        v.set_palette(p);
                    }
                    v.fullscreen = viewheight == 200;
                }
            }
            GS_INTERMISSION => g.world.missing("WI_Drawer"),
            GS_FINALE => g.world.missing("F_Drawer"),
            _ => {
                // D_PageDrawer
                let n = g.wad.get_num_for_name(self.demo.pagename)?;
                let data = g.wad.cache_lump_num(n)?.to_vec();
                draw_patch(&mut v.r.screen, 0, 0, &data, false)?;
            }
        }
        // draw the view directly
        if self.gamestate == GS_LEVEL && self.gametic != 0 {
            let cp = g.world.consoleplayer;
            v.r.render_player_view(&mut g.world, &mut g.rd, &mut g.wad, g.skytexture, g.skyflatnum, cp)?;
            v.hu.drawer(&mut v.r.screen)?;
        }
        // clean up border stuff
        if self.gamestate != v.oldgamestate && self.gamestate != GS_LEVEL {
            v.set_palette(0);
        }
        // (the full-width view has no border to draw)
        v.oldgamestate = self.gamestate;
        self.wipegamestate = self.gamestate;
        // (M_Drawer: no menu; NetUpdate: the clock has not moved)
        if !wipe {
            self.finish_update(g, v, hooks);
            return Ok(());
        }
        // wipe update
        v.wipe_end = v.r.screen.clone();
        v.r.screen.copy_from_slice(&v.wipe_start); // restore start scr.
        let mut wipestart = self.get_time(g) - 1;
        let mut melt = PixelMelt::default();
        let (start, end) = (std::mem::take(&mut v.wipe_start), std::mem::take(&mut v.wipe_end));
        loop {
            let mut nowtime;
            let mut tics;
            loop {
                nowtime = self.get_time(g);
                tics = nowtime - wipestart;
                Self::sleep(g, 1);
                if tics > 0 {
                    break;
                }
            }
            wipestart = nowtime;
            let done = melt.screen_wipe(&mut g.world.rnd, &mut v.r.screen, &start, &end, tics);
            self.finish_update(g, v, hooks);
            if done {
                break;
            }
        }
        Ok(())
    }

    /// `D_Display` as the simulation sees it, without pixels.
    fn display_counts(&mut self, g: &mut Game) {
        let wipe = self.gamestate != self.wipegamestate;
        if self.gamestate == GS_LEVEL && self.gametic != 0 {
            let cp = g.world.consoleplayer;
            render_player_view(&mut g.world, &self.vs, cp);
        }
        self.wipegamestate = self.gamestate;
        if !wipe {
            self.framecount += 1;
            return;
        }
        // wipe update
        let mut wipestart = self.get_time(g) - 1;
        let mut melt = Melt::default();
        loop {
            let mut nowtime;
            let mut tics;
            loop {
                nowtime = self.get_time(g);
                tics = nowtime - wipestart;
                Self::sleep(g, 1);
                if tics > 0 {
                    break;
                }
            }
            wipestart = nowtime;
            let done = melt.screen_wipe(&mut g.world.rnd, 320, 200, tics);
            self.framecount += 1;
            if done {
                break;
            }
        }
    }

    /// `doomgeneric_Tick`.
    pub fn tick(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        self.try_run_tics(g, hooks)?;
        if g.world.unimplemented.is_some() {
            return Ok(());
        }
        g.world.update_sounds();
        self.display(g, hooks)
    }

    /// `D_DoomLoop` up to and including its first `doomgeneric_Tick`.
    pub fn start(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // P_SpawnPlayer of a level D_DoomMain started
        self.st_hu_start(g);
        self.try_run_tics(g, hooks)?;
        // D_StartGameLoop
        self.lasttime = self.adjusted_time(g);
        self.tick(g, hooks)
    }
}

/// The melt of f_wipe.c (`wipe_ScreenWipe` with `wipe_Melt`), without
/// the pixels.
#[derive(Default)]
struct Melt {
    go: bool,
    y: Vec<i32>,
}

impl Melt {
    fn screen_wipe(&mut self, rnd: &mut crate::random::Random, width: i32, height: i32, ticks: i32) -> bool {
        // initial stuff
        if !self.go {
            self.go = true;
            // wipe_initMelt: setup initial column positions
            // (y<0 => not ready to scroll yet)
            let w = width as usize;
            self.y = vec![0; w];
            self.y[0] = -(rnd.m_random() % 16);
            for i in 1..w {
                let r = (rnd.m_random() % 3) - 1;
                self.y[i] = self.y[i - 1] + r;
                if self.y[i] > 0 {
                    self.y[i] = 0;
                } else if self.y[i] == -16 {
                    self.y[i] = -15;
                }
            }
        }
        // wipe_doMelt on width/2 columns (the screen as shorts)
        let mut done = true;
        let mut ticks = ticks;
        while ticks > 0 {
            ticks -= 1;
            for yi in self.y.iter_mut().take(width as usize / 2) {
                if *yi < 0 {
                    *yi += 1;
                    done = false;
                } else if *yi < height {
                    let mut dy = if *yi < 16 { *yi + 1 } else { 8 };
                    if *yi + dy >= height {
                        dy = height - *yi;
                    }
                    *yi += dy;
                    done = false;
                }
            }
        }
        if done {
            self.go = false;
        }
        !self.go
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wad::Wad;

    struct Idle {
        tics_dumped: i32,
    }

    impl Hooks for Idle {
        fn build_ticcmd(&mut self, _maketic: i32) -> TicCmd {
            TicCmd::default()
        }
        fn after_ticker(&mut self, _g: &mut Game, ml: &MainLoop) {
            if ml.gamestate == GS_LEVEL {
                self.tics_dumped += 1;
            }
        }
    }

    /// The reference runs 1364 tics and presents 1442 frames (42 of them
    /// the opening wipe) in 1400 harness ticks when nothing interrupts.
    #[test]
    fn idle_timing() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let args: Vec<Vec<u8>> = ["doomref", "-iwad", path, "-warp", "1", "-nomonsters"]
            .iter()
            .map(|s| s.as_bytes().to_vec())
            .collect();
        let mut g = Game::start(wad, path.as_bytes(), &args).unwrap().unwrap();
        let mut ml = MainLoop::new();
        let mut h = Idle { tics_dumped: 0 };
        ml.start(&mut g, &mut h).unwrap();
        assert_eq!((ml.gametic, ml.framecount), (1, 42));
        for k in 1..=1400u64 {
            let t = 1000 + (k * 1000 / 35) as u32;
            g.world.snd.vclock = g.world.snd.vclock.max(t);
            ml.tick(&mut g, &mut h).unwrap();
        }
        assert!(g.world.unimplemented.is_none());
        assert_eq!((ml.gametic, ml.framecount, h.tics_dumped), (1364, 1442, 1364));
    }
}
