//! `game` mode: `start_engine` then `run_ticks` of ref/harness/dg_harness.c,
//! with an `F` line for every presented frame (`DG_DrawFrame`). Key
//! events are not ported yet: main.rs reports scripts with keys as not
//! implemented, so `G_BuildTiccmd` always sees no input.

use std::io::Write;

use doomrs::display::Video;
use doomrs::game::Game;
use doomrs::mainloop::{Hooks, MainLoop, GS_LEVEL};
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};
use doomrs::world::{TicCmd, GA_NOTHING};

use crate::script::Script;
use crate::wadmode::Stop;

struct GameHooks<'a> {
    out: &'a mut Vec<u8>,
    full: &'a mut Option<Vec<u8>>,
    /// `curtick`.
    tick: i32,
}

impl GameHooks<'_> {
    /// The sound and music device lines written so far.
    fn flush_sound(&mut self, g: &mut Game) {
        for l in g.world.snd.out.drain(..) {
            self.out.extend_from_slice(l.as_bytes());
            self.out.push(b'\n');
        }
    }
}

impl Hooks for GameHooks<'_> {
    fn build_ticcmd(&mut self, _maketic: i32) -> TicCmd {
        // G_BuildTiccmd with no input held.
        TicCmd::default()
    }

    fn after_ticker(&mut self, _g: &mut Game, _ml: &MainLoop) {}

    fn frame(&mut self, g: &mut Game, n: i32, v: &Video) {
        self.flush_sound(g);
        let rgb = v.rgb();
        let h = Fnv64::hash(&rgb);
        let _ = writeln!(self.out, "F {} {} {:016x}", n, self.tick, h);
        if let Some(f) = self.full.as_mut() {
            let _ = writeln!(f, "=== frame {n}");
            f.extend_from_slice(&rgb);
            f.push(b'\n');
        }
    }
}

/// Runs the script; returns (frames, last tick started).
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>) -> Result<(i32, i32), (Stop, i32, i32)> {
    let mut wad = Wad::new();
    match wad.add_file(&sc.wadpath) {
        Ok(true) => {}
        Ok(false) => return Err((Stop::Error(WadError("Game mode indeterminate.".into())), 0, 0)),
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    }
    wad.generate_hash_table();
    let mut argv: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), sc.wadpath.clone()];
    argv.extend(sc.args.iter().cloned());
    let mut ml = MainLoop::new();
    let mut hooks = GameHooks { out, full, tick: 0 };
    let mut g = match Game::new(wad, &sc.wadpath, &argv) {
        Ok(g) => g,
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    };
    let video = match Video::new(&mut g) {
        Ok(v) => v,
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    };
    if g.opts.autostart {
        let (skill, episode, map) = (g.opts.startskill, g.opts.startepisode, g.opts.startmap);
        if let Err(e) = g.init_new(skill, episode, map) {
            hooks.flush_sound(&mut g);
            return Err((Stop::Error(e), 0, 0));
        }
    } else {
        ml.start_title(&mut g);
    }
    ml.video = Some(Box::new(video));
    let fail = |g: &mut Game, hooks: &mut GameHooks, ml: &MainLoop, e: Option<WadError>, k: i32| {
        hooks.flush_sound(g);
        let e = e.unwrap_or_else(|| {
            WadError(format!("not ported yet: {}", g.world.unimplemented.clone().unwrap_or_default()))
        });
        (Stop::Error(e), ml.framecount, k)
    };
    // doomgeneric_Create: D_DoomMain, D_DoomLoop and its first tick.
    if let Err(e) = ml.start(&mut g, &mut hooks) {
        return Err(fail(&mut g, &mut hooks, &ml, Some(e), 0));
    }
    if g.world.unimplemented.is_some() {
        return Err(fail(&mut g, &mut hooks, &ml, None, 0));
    }
    hooks.flush_sound(&mut g);
    let mut c = 0;
    for k in 1..=sc.tics {
        hooks.tick = k;
        let t = 1000u32.wrapping_add(((k as u64 * 1000) / 35) as u32);
        if g.world.snd.vclock < t {
            g.world.snd.vclock = t;
        }
        while c < sc.calls.len() && sc.calls[c].tick <= k {
            let call = sc.calls[c];
            if call.tick == k && ml.gamestate == GS_LEVEL && g.world.gameaction == GA_NOTHING {
                let _ = writeln!(hooks.out, "C {} {}", k, if call.secret { "secretexit" } else { "exit" });
                if call.secret {
                    g.world.secret_exit_level();
                } else {
                    g.world.exit_level();
                }
            }
            c += 1;
        }
        if let Err(e) = ml.tick(&mut g, &mut hooks) {
            return Err(fail(&mut g, &mut hooks, &ml, Some(e), k));
        }
        if g.world.unimplemented.is_some() {
            return Err(fail(&mut g, &mut hooks, &ml, None, k));
        }
        hooks.flush_sound(&mut g);
    }
    Ok((ml.framecount, sc.tics))
}
