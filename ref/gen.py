#!/usr/bin/env python3
"""Writes harness scripts (spec/HARNESS.md) for one check profile.

    python3 ref/gen.py <profile> <seed> <count> <out-dir>

Every script is a pure function of (profile, seed, case number) and the
WADs in ref/wads, so two verifiers given the same seed write the same files.
"""
import os
import random
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
WADS = os.path.join(HERE, "wads")
IWADS = ["freedoom1.wad", "freedoom2.wad"]

KEY_RIGHT, KEY_LEFT, KEY_UP, KEY_DOWN = 0xAE, 0xAC, 0xAD, 0xAF
KEY_STRAFE_L, KEY_STRAFE_R, KEY_USE, KEY_FIRE = 0xA0, 0xA1, 0xA2, 0xA3
KEY_ESCAPE, KEY_ENTER, KEY_TAB, KEY_BACKSPACE = 27, 13, 9, 0x7F
KEY_RSHIFT, KEY_RALT, KEY_PAUSE = 0x80 + 0x36, 0x80 + 0x38, 0xFF
KEY_F = [0x80 + c for c in (0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57)]


# ---------------------------------------------------------------- WAD reading

_wad_cache = {}


def wad(name):
    if name not in _wad_cache:
        with open(os.path.join(WADS, name), "rb") as f:
            data = f.read()
        n, ofs = struct.unpack_from("<ii", data, 4)
        lumps = []
        for i in range(n):
            pos, size, raw = struct.unpack_from("<ii8s", data, ofs + 16 * i)
            lumps.append((raw.split(b"\0")[0].decode("latin-1").upper(), pos, size))
        _wad_cache[name] = (data, lumps)
    return _wad_cache[name]


def lump_index(lumps, name):
    """Last lump with this name, as the engine's hash lookup finds it."""
    for i in range(len(lumps) - 1, -1, -1):
        if lumps[i][0] == name:
            return i
    return -1


def between(lumps, start, end):
    a, b = lump_index(lumps, start), lump_index(lumps, end)
    return [l for l in lumps[a + 1:b] if l[2] > 0] if 0 <= a < b else []


def patch_header(data, lump):
    _, pos, size = lump
    if size < 8:
        return None
    w, h, lo, to = struct.unpack_from("<hhhh", data, pos)
    if not (0 < w <= 320 and 0 < h <= 200) or size < 8 + 4 * w:
        return None
    for c in range(w):
        (co,) = struct.unpack_from("<i", data, pos + 8 + 4 * c)
        if not (8 + 4 * w <= co < size):
            return None
    return w, h, lo, to


def patches(name):
    data, lumps = wad(name)
    found = {}
    cands = between(lumps, "S_START", "S_END") + between(lumps, "P_START", "P_END")
    cands += [l for l in lumps if l[0][:2] in ("M_", "ST", "WI", "AM", "BR", "CW", "EN", "HE", "TI", "IN", "VI")]
    for l in cands:
        hdr = patch_header(data, l)
        if hdr and l[0] not in found and lump_index(lumps, l[0]) >= 0:
            # use the header of the lump the engine will actually load
            real = lumps[lump_index(lumps, l[0])]
            hdr = patch_header(data, real)
            if hdr:
                found[l[0]] = hdr
    return sorted(found.items())


def texture_names(name):
    data, lumps = wad(name)
    out = []
    for t in ("TEXTURE1", "TEXTURE2"):
        i = lump_index(lumps, t)
        if i < 0:
            continue
        _, pos, size = lumps[i]
        (n,) = struct.unpack_from("<i", data, pos)
        for k in range(n):
            (o,) = struct.unpack_from("<i", data, pos + 4 + 4 * k)
            out.append(data[pos + o:pos + o + 8].split(b"\0")[0].decode("latin-1").upper())
    return out


def flat_names(name):
    _, lumps = wad(name)
    return [l[0] for l in between(lumps, "F_START", "F_END") if l[2] == 4096]


def maps(name):
    _, lumps = wad(name)
    names = {l[0] for l in lumps}
    if name == "freedoom1.wad":
        return [(e, m) for e in range(1, 5) for m in range(1, 10) if "E%dM%d" % (e, m) in names]
    return [(m,) for m in range(1, 33) if "MAP%02d" % m in names]


def warp_args(r, iwad):
    mp = r.choice(maps(iwad))
    return ["-warp"] + [str(x) for x in mp]


# ---------------------------------------------------------------- profiles


def header(lines, mode, iwad, args=(), tics=None):
    lines += ["doomrs-script 1", "mode " + mode, "iwad " + iwad]
    lines += ["arg " + a for a in args]
    if tics is not None:
        lines.append("tics %d" % tics)


def rint32(r):
    k = r.random()
    if k < 0.3:
        return r.randint(-(1 << 16), 1 << 16)
    if k < 0.6:
        return r.randint(-(1 << 24), 1 << 24)
    return r.randint(-(1 << 31) + 1, (1 << 31) - 1)


def gen_math(r):
    L = []
    header(L, "math", "freedoom2.wad")
    for _ in range(400):
        op = r.choice(["fixedmul", "fixeddiv", "pointtoangle", "pointtodist", "aproxdist", "slopediv",
                       "finesine", "finetangent", "tantoangle", "divlineside", "prandom", "mrandom",
                       "clearrandom"])
        if op in ("fixedmul", "fixeddiv", "aproxdist"):
            b = rint32(r)
            if op == "fixeddiv" and b == 0:
                b = 1
            L.append("%s %d %d" % (op, rint32(r), b))
        elif op in ("pointtoangle", "pointtodist"):
            # coordinates within a map (+-32768 units), as the engine sees them
            L.append("%s %d %d %d %d" % ((op,) + tuple(r.randint(-(1 << 31) // 2, (1 << 31) // 2) for _ in range(4))))
        elif op == "slopediv":
            L.append("slopediv %d %d" % (r.randint(0, (1 << 32) - 1), r.randint(0, (1 << 32) - 1)))
        elif op == "finesine":
            L.append("finesine %d" % r.randint(0, 10239))
        elif op == "finetangent":
            L.append("finetangent %d" % r.randint(0, 4095))
        elif op == "tantoangle":
            L.append("tantoangle %d" % r.randint(0, 2047))
        elif op == "divlineside":
            L.append("divlineside " + " ".join(str(r.randint(-(1 << 29), 1 << 29)) for _ in range(6)))
        elif op in ("prandom", "mrandom"):
            L.append("%s %d" % (op, r.randint(1, 40)))
        else:
            L.append("clearrandom")
    return L


def gen_wad(r):
    iwad = r.choice(IWADS)
    _, lumps = wad(iwad)
    L = []
    header(L, "wad", iwad)
    for _ in range(120):
        k = r.random()
        if k < 0.6:
            L.append("name " + r.choice(lumps)[0])
        elif k < 0.75:
            L.append("name " + "".join(r.choice("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_") for _ in range(r.randint(1, 8))))
        else:
            L.append("num %d" % r.randint(-2, len(lumps) + 2))
    return L


def gen_patch(r):
    iwad = r.choice(IWADS)
    ps = patches(iwad)
    L = []
    header(L, "patch", iwad)
    for _ in range(12):
        L.append("clear %d" % r.randint(0, 255))
        for _ in range(r.randint(1, 12)):
            name, (w, h, lo, to) = r.choice(ps)
            # x - leftoffset in [0, 320 - w], y - topoffset in [0, 200 - h]
            op = r.choice(["patch", "patchflip"])
            x = r.randint(0, 320 - w) + lo
            y = r.randint(0, 200 - h) + to
            L.append("%s %s %d %d" % (op, name, x, y))
        L.append("hash 0")
    return L


def gen_texture(r):
    iwad = r.choice(IWADS)
    _, lumps = wad(iwad)
    tex = texture_names(iwad)
    flats = flat_names(iwad)
    nspritelumps = len(lumps[lump_index(lumps, "S_START") + 1:lump_index(lumps, "S_END")])
    L = []
    header(L, "texture", iwad)
    L.append("counts 0")
    L.append("colormaps 0")
    for _ in range(60):
        k = r.random()
        if k < 0.45:
            L.append("texture " + (r.choice(tex) if r.random() < 0.95 else "NOSUCHTX"))
        elif k < 0.7:
            L.append("flat " + r.choice(flats))
        elif k < 0.85:
            L.append("spritelump %d" % r.randint(0, nspritelumps - 1))
        else:
            L.append("sprite %d" % r.randint(0, 137))
    return L


def gen_level(r):
    iwad = r.choice(IWADS)
    args = warp_args(r, iwad) + ["-skill", str(r.randint(1, 5))]
    if r.random() < 0.3:
        args.append("-nomonsters")
    L = []
    header(L, "level", iwad, args)
    return L


def gen_view(r):
    iwad = r.choice(IWADS)
    args = warp_args(r, iwad) + ["-skill", str(r.randint(1, 5))]
    L = []
    header(L, "view", iwad, args)
    for _ in range(24):
        fixed = 0 if r.random() < 0.85 else r.randint(1, 32)
        L.append("view %d %d %d %d %d %d" % (r.randint(0, 1 << 20), r.randint(0, (1 << 32) - 1),
                                             r.choice([3, 5, 7, 9, 10, 11, 11, 11]), r.randint(0, 1),
                                             r.randint(0, 2), fixed))
    return L


def sim_cmds(r, n, combat):
    out = []
    t = 0
    while t < n:
        hold = r.randint(3, 40)
        fwd = r.choice([0, 25, 50, -25, -50, r.randint(-50, 50)])
        side = r.choice([0, 0, 24, -24, 40, -40])
        turn = r.choice([0, 0, 256, -256, 640, -640, 1280, -1280])
        for _ in range(hold):
            if t >= n:
                break
            b = 0
            if r.random() < (0.25 if combat else 0.03):
                b |= 1  # BT_ATTACK
            if r.random() < 0.06:
                b |= 2  # BT_USE
            if r.random() < 0.01:
                b |= 4 | (r.randint(0, 6) << 3)  # BT_CHANGE + weapon
            if fwd or side or turn or b:
                out.append("cmd %d %d %d %d %d" % (t, fwd, side, turn, b))
            t += 1
    return out


def gen_sim(r, combat):
    iwad = r.choice(IWADS)
    args = warp_args(r, iwad) + ["-skill", str(r.randint(1, 5))]
    if not combat:
        args.append("-nomonsters")
    elif r.random() < 0.15:
        args.append(r.choice(["-fast", "-respawn"]))
    tics = 1400
    L = []
    header(L, "sim", iwad, args, tics)
    L += sim_cmds(r, tics + 200, combat)
    return L


class Keys:
    def __init__(self, r):
        self.r, self.ev, self.down = r, [], set()

    def tap(self, t, k, hold=None):
        h = hold if hold is not None else self.r.randint(1, 4)
        self.ev.append((t, 1, k))
        self.ev.append((t + h, 0, k))

    def lines(self):
        self.ev.sort(key=lambda e: e[0])  # stable: keeps tap order within a tick
        return ["key %d %s %d" % (t, "down" if p else "up", k) for t, p, k in self.ev]


def play_keys(K, r, t0, t1, menus=0.0):
    moves = [KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_STRAFE_L, KEY_STRAFE_R]
    t = t0
    while t < t1:
        k = r.random()
        if k < 0.45:
            K.tap(t, r.choice(moves), r.randint(3, 50))
        elif k < 0.6:
            K.tap(t, KEY_FIRE, r.randint(1, 30))
        elif k < 0.7:
            K.tap(t, KEY_USE, r.randint(1, 3))
        elif k < 0.75:
            K.tap(t, ord(str(r.randint(1, 7))))
        elif k < 0.79:
            K.tap(t, KEY_RSHIFT, r.randint(5, 60))
        elif k < 0.82:
            K.tap(t, KEY_TAB)
        elif k < 0.84:
            K.tap(t, r.choice([ord("="), ord("-")]))
        elif k < 0.85:
            K.tap(t, KEY_PAUSE)
        elif k < 0.86:
            # a cheat code, typed one key per tick
            for i, c in enumerate(r.choice(["iddqd", "idkfa", "idfa", "idbehold", "idbeholdv", "idchoppers",
                                            "iddt", "idclip", "idmypos"])):
                K.tap(t + 2 * i, ord(c), 1)
        elif k < 0.86 + menus * 0.1:
            # save to a slot (F2, pick slot, type a name, enter), or quicksave/quickload/load
            m = r.random()
            if m < 0.4:
                seq = [KEY_F[1]] + [KEY_DOWN] * r.randint(0, 5) + [KEY_ENTER] + \
                      [ord(c) for c in r.choice(["a", "slot", "zz9", "e1"])] + [KEY_ENTER]
            elif m < 0.7:
                seq = [KEY_F[2]] + [KEY_DOWN] * r.randint(0, 5) + [KEY_ENTER]
            elif m < 0.85:
                seq = [KEY_F[5], KEY_ENTER, ord("y")]
            else:
                seq = [KEY_F[8], ord("y")]
            for i, c in enumerate(seq):
                K.tap(t + 3 * i, c, 1)
            t += 3 * len(seq)
        elif k < 0.86 + menus:
            K.tap(t, r.choice([KEY_ESCAPE, KEY_ENTER, KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_BACKSPACE,
                               ord("y"), ord("n")] + KEY_F[:9]))
        t += r.randint(1, 25)


def gen_game(r, kind):
    iwad = r.choice(IWADS)
    L = []
    K = Keys(r)
    calls = []
    if kind == "attract":
        args, tics = [], 2500
    elif kind == "play":
        args = warp_args(r, iwad) + ["-skill", str(r.randint(1, 5))]
        tics = 2000
        play_keys(K, r, r.randint(1, 40), tics)
    elif kind == "menus":
        args, tics = ([] if r.random() < 0.6 else warp_args(r, iwad)), 2000
        play_keys(K, r, r.randint(1, 40), tics, menus=0.5)
    else:  # finish: complete levels, see intermissions and finales
        if iwad == "freedoom1.wad" and r.random() < 0.5:
            mp = r.choice([(e, 8) for e in range(1, 5)])
        elif iwad == "freedoom2.wad" and r.random() < 0.5:
            mp = (r.choice([6, 11, 15, 20, 30, 31]),)
        else:
            mp = r.choice(maps(iwad))
        args = ["-warp"] + [str(x) for x in mp] + ["-skill", str(r.randint(1, 5))]
        tics = 2600
        t = r.randint(20, 300)
        while t < tics:
            calls.append("call %d %s" % (t, "secretexit" if r.random() < 0.25 else "exit"))
            # skip through the intermission now and then
            for i in range(r.randint(0, 4)):
                K.tap(t + r.randint(40, 400), r.choice([KEY_USE, KEY_FIRE, KEY_ENTER]))
            t += r.randint(300, 900)
        play_keys(K, r, 1, tics)
    header(L, "game", iwad, args, tics)
    L += calls
    L += K.lines()
    return L


PROFILES = {
    "math": gen_math,
    "wad": gen_wad,
    "patch": gen_patch,
    "texture": gen_texture,
    "level": gen_level,
    "view": gen_view,
    "sim_move": lambda r: gen_sim(r, False),
    "sim_combat": lambda r: gen_sim(r, True),
    "game_attract": lambda r: gen_game(r, "attract"),
    "game_play": lambda r: gen_game(r, "play"),
    "game_menus": lambda r: gen_game(r, "menus"),
    "game_finish": lambda r: gen_game(r, "finish"),
}


def main():
    if len(sys.argv) != 5 or sys.argv[1] not in PROFILES:
        sys.exit("usage: gen.py <%s> <seed> <count> <out-dir>" % "|".join(PROFILES))
    profile, seed, count, outdir = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    os.makedirs(outdir, exist_ok=True)
    for i in range(count):
        r = random.Random("%s:%d:%d" % (profile, seed, i))
        with open(os.path.join(outdir, "%s-%03d" % (profile, i)), "w") as f:
            f.write("\n".join(PROFILES[profile](r)) + "\n")


if __name__ == "__main__":
    main()
