//! doomrs-harness <wad-dir> <script> <out>
//!
//! Same command line and same trace as the reference (ref/build/doomref).
//! Exit code 3 means "this mode is not implemented yet": checks report the
//! case as skipped, not failed.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use doomrs as _;

const MODES: [&str; 8] = ["game", "sim", "level", "view", "math", "wad", "patch", "texture"];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: doomrs-harness <wad-dir> <script> <out>");
        return ExitCode::from(2);
    }
    let script = match std::fs::read_to_string(&args[2]) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("doomrs-harness: cannot read script: {e}");
            return ExitCode::from(2);
        }
    };
    if script.lines().next() != Some("doomrs-script 1") {
        eprintln!("doomrs-harness: first line must be 'doomrs-script 1'");
        return ExitCode::from(2);
    }
    let mode = script
        .lines()
        .find_map(|l| l.strip_prefix("mode "))
        .map(str::trim)
        .unwrap_or("");
    if !MODES.contains(&mode) {
        eprintln!("doomrs-harness: unknown mode '{mode}'");
        return ExitCode::from(2);
    }
    eprintln!("doomrs-harness: mode '{mode}' is not implemented yet");
    ExitCode::from(3)
}
