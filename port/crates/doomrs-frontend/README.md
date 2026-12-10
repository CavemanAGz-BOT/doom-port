# doomrs-frontend

`doomrs` — the program a person plays. It runs the doomrs engine (the
`doomrs` crate) in an X11 window at the original's 35 tics per second,
takes the keyboard as doomgeneric's SDL frontend maps it, and plays the
sound effects and the music out loud through PulseAudio (the native
protocol over its Unix socket; this also works with PipeWire's pulse
server). Without a sound server the game runs silent and says why.

The whole crate is safe, standard-library Rust: `#![forbid(unsafe_code)]`,
no dependencies, no build script. The X11 core protocol and the
PulseAudio protocol are spoken directly over a `UnixStream`.

## Running it

```sh
doomrs -iwad freedoom1.wad                  # title screen, then play
doomrs -iwad freedoom1.wad -warp 1 1        # straight into E1M1
doomrs -iwad freedoom1.wad -file mypwad.wad # with a PWAD
```

Without `-iwad` it looks for the usual IWAD names in `$DOOMWADDIR` and
the current directory. The command line is the original's: `-warp E M`,
`-skill N`, `-nomonsters`, `-fast`, `-file PWAD...`, plus `-nomusic`,
`-nosfx` and `-nosound`. This frontend adds `-window` (a 320x200 window
scaled 3x) and `-scale N` (1..8).

## The window

The 320x200 screen is scaled by the largest whole number that fits, with
no smoothing and no aspect correction, centred on black. By default the
window covers the screen and asks for fullscreen, as Doom ports usually
start; `-window` or `-scale N` opens a normal window instead. Resizing,
expose and window close (WM_DELETE_WINDOW) are handled. The X server is
found through `$DISPLAY` (local Unix sockets) with the MIT-MAGIC-COOKIE
from `$XAUTHORITY` or `~/.Xauthority`.

## Keys

Mapped as doomgeneric's SDL frontend maps them (`convertToDoomKey`):

| keys | do |
| --- | --- |
| Up / Down | forward / back |
| Left / Right | turn |
| Ctrl | fire |
| Space | use / open doors |
| Shift | run |
| Alt (with arrows) | strafe |
| Enter, Escape | the menus |
| 1..7, 0 | weapons |
| F1..F12 | help, save, load, ... |
| =, - | big / small screen |
| Tab | automap |
| Backspace | delete in the save-name editor |
| Pause | pause |
| letters, digits | type (savegame names, cheats) |

Losing focus releases every held key, so a key is never stuck down.
X autorepeat arrives as repeated key-downs, as SDL sends them.

## Sound

Sound effects are the engine's DMX lumps through a 16-channel mixer that
follows i_sdlsound.c: expansion to 44100 Hz with the original's
low-pass, the original's stereo separation formula, linked sounds.
Music is the MUS (and MIDI, for Freedoom's D_* lumps) lumps through an
FM synthesiser of the port's own, in the manner of i_oplmusic.c with the
GENMIDI bank: two-operator OPL2-style voices, fixed-pitch percussion,
double voices, pitch bend, pause/resume/loop and the music volume.

Not done yet: mouse and joystick input, and ALSA output for systems
without a PulseAudio or PipeWire server.