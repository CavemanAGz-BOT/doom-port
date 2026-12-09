// doomrs reference harness: runs doomgeneric (the original) headless and
// writes the trace that spec/HARNESS.md defines. GPL-2.0, like doomgeneric.
//
// Usage: doomref [--full FILE] <wad-dir> <script> <out>
//
// This file IS the definition of every trace line. Where spec/HARNESS.md
// and this file disagree, this file wins.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stdarg.h>
#include <limits.h>

#include "doomgeneric.h"
#include "doomdef.h"
#include "doomstat.h"
#include "d_player.h"
#include "d_event.h"
#include "g_game.h"
#include "i_sound.h"
#include "i_system.h"
#include "i_video.h"
#include "info.h"
#include "m_fixed.h"
#include "m_random.h"
#include "p_local.h"
#include "p_spec.h"
#include "r_data.h"
#include "r_local.h"
#include "r_main.h"
#include "r_things.h"
#include "sounds.h"
#include "tables.h"
#include "v_video.h"
#include "w_wad.h"
#include "z_zone.h"

// Engine globals the headers do not export.
extern int prndindex, rndindex;
extern gameaction_t gameaction;
extern int numtextures, numflats, firstflat, numspritelumps;
extern struct texture_s **textures;
extern int *texturecompositesize;
extern short **texturecolumnlump;
extern unsigned short **texturecolumnofs;
extern byte **texturecomposite;
extern int *texturewidthmask;
extern fixed_t *spritewidth, *spriteoffset, *spritetopoffset;
extern lighttable_t *colormaps;
void T_FireFlicker(fireflicker_t *flick);
void R_ExecuteSetViewSize(void);

// Linked with -Wl,--wrap=malloc: every malloc'd block starts zeroed, so
// the original's reads of memory it never wrote are deterministic.
void *__wrap_malloc(size_t n) { return calloc(1, n ? n : 1); }

// ---------------------------------------------------------------- output

static FILE *out;
static FILE *full;          // optional: full text of every hashed dump

static void emit(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    vfprintf(out, fmt, ap);
    va_end(ap);
}

// FNV-1a, 64 bit: offset 0xcbf29ce484222325, prime 0x100000001b3.
static uint64_t fnv(uint64_t h, const void *p, size_t n)
{
    const unsigned char *b = p;
    size_t i;
    for (i = 0; i < n; ++i)
    {
        h ^= b[i];
        h *= 0x100000001b3ULL;
    }
    return h;
}
#define FNV0 0xcbf29ce484222325ULL

// A text buffer that is hashed (and optionally written to --full).
static char *tb;
static size_t tblen, tbcap;

static void tb_reset(void) { tblen = 0; }
static void tb_add(const char *fmt, ...)
{
    va_list ap;
    int n;
    for (;;)
    {
        va_start(ap, fmt);
        n = vsnprintf(tb + tblen, tbcap - tblen, fmt, ap);
        va_end(ap);
        if (n >= 0 && tblen + (size_t) n < tbcap)
        {
            tblen += n;
            return;
        }
        tbcap = tbcap ? tbcap * 2 : 1 << 20;
        tb = realloc(tb, tbcap);
    }
}
static uint64_t tb_hash(const char *label)
{
    if (full)
    {
        fprintf(full, "=== %s\n", label);
        fwrite(tb, 1, tblen, full);
    }
    return fnv(FNV0, tb, tblen);
}

// ---------------------------------------------------------------- script

enum { M_GAME, M_SIM, M_LEVEL, M_VIEW, M_MATH, M_WAD, M_PATCH, M_TEXTURE };
static const char *modenames[] = { "game", "sim", "level", "view", "math", "wad", "patch", "texture", NULL };
static int mode = -1;

static char wadpath[4096];
static char *args[64];
static int nargs;
static int tics;

typedef struct { int tick, pressed, key; } keyev_t;
static keyev_t *keys; static int nkeys, capkeys;
typedef struct { int tick, secret; } callev_t;
static callev_t *calls; static int ncalls, capcalls;
typedef struct { int fwd, side, turn, buttons; } scmd_t;
static scmd_t *cmds; static int ncmds;
static char **ops; static int nops, capops;

static void die(const char *msg)
{
    fprintf(stderr, "doomref: %s\n", msg);
    exit(2);
}

static void read_script(const char *path, const char *waddir)
{
    FILE *f = fopen(path, "r");
    char line[512];
    int lineno = 0;
    if (!f) die("cannot open script");
    while (fgets(line, sizeof line, f))
    {
        char w[64], a[64], b[64];
        int t, x[4];
        ++lineno;
        line[strcspn(line, "\r\n")] = 0;
        if (lineno == 1)
        {
            if (strcmp(line, "doomrs-script 1")) die("first line must be 'doomrs-script 1'");
            continue;
        }
        if (line[0] == 0 || line[0] == '#') continue;
        if (sscanf(line, "%63s", w) != 1) continue;
        if (!strcmp(w, "mode"))
        {
            int i;
            sscanf(line, "mode %63s", a);
            for (i = 0; modenames[i]; ++i) if (!strcmp(modenames[i], a)) mode = i;
            if (mode < 0) die("unknown mode");
        }
        else if (!strcmp(w, "iwad"))
        {
            sscanf(line, "iwad %63s", a);
            if (strchr(a, '/')) die("iwad must be a bare file name");
            snprintf(wadpath, sizeof wadpath, "%s/%s", waddir, a);
        }
        else if (!strcmp(w, "arg"))
        {
            sscanf(line, "arg %63s", a);
            if (nargs >= 60) die("too many args");
            args[nargs++] = strdup(a);
        }
        else if (!strcmp(w, "tics"))
        {
            sscanf(line, "tics %d", &tics);
        }
        else if (!strcmp(w, "key"))
        {
            if (sscanf(line, "key %d %63s %d", &t, a, &x[0]) != 3) die("bad key line");
            if (nkeys == capkeys) keys = realloc(keys, (capkeys = capkeys * 2 + 64) * sizeof *keys);
            keys[nkeys].tick = t;
            keys[nkeys].pressed = !strcmp(a, "down");
            keys[nkeys].key = x[0] & 0xff;
            ++nkeys;
        }
        else if (!strcmp(w, "call"))
        {
            if (sscanf(line, "call %d %63s", &t, a) != 2) die("bad call line");
            if (ncalls == capcalls) calls = realloc(calls, (capcalls = capcalls * 2 + 16) * sizeof *calls);
            calls[ncalls].tick = t;
            calls[ncalls].secret = !strcmp(a, "secretexit");
            ++ncalls;
        }
        else if (!strcmp(w, "cmd"))
        {
            if (sscanf(line, "cmd %d %d %d %d %d", &t, &x[0], &x[1], &x[2], &x[3]) != 5) die("bad cmd line");
            if (t < 0 || t > 1000000) die("cmd tic out of range");
            if (t >= ncmds)
            {
                cmds = realloc(cmds, (t + 1) * sizeof *cmds);
                memset(cmds + ncmds, 0, (t + 1 - ncmds) * sizeof *cmds);
                ncmds = t + 1;
            }
            cmds[t].fwd = x[0]; cmds[t].side = x[1]; cmds[t].turn = x[2]; cmds[t].buttons = x[3];
        }
        else
        {
            (void) b;
            if (nops == capops) ops = realloc(ops, (capops = capops * 2 + 64) * sizeof *ops);
            ops[nops++] = strdup(line);
        }
    }
    fclose(f);
    if (mode < 0) die("no mode line");
    if (!wadpath[0]) die("no iwad line");
}

// ---------------------------------------------------------------- platform

// Virtual clock (milliseconds). Starts at 1000. DG_SleepMs advances it; the
// main loop moves it forward to 1000 + floor(k * 1000 / 35) before top-level
// tick k.
static uint32_t vclock = 1000;
static int curtick;
static int framecount;
static int keypos;
static unsigned char pal[256][3];
static int quitting;

void DG_Init(void) {}
void DG_SetWindowTitle(const char *title) { (void) title; }
void DG_SleepMs(uint32_t ms) { vclock += ms; }
uint32_t DG_GetTicksMs(void) { return vclock; }

void DG_HarnessPalette(int i, int r, int g, int b)
{
    pal[i][0] = r; pal[i][1] = g; pal[i][2] = b;
}

// Keys scheduled for tick k become available at the start of tick k, in
// script order. One event per call, as doomgeneric's platform layer does.
static int keyavail;  // number of keys[] whose tick <= curtick

int DG_GetKey(int *pressed, unsigned char *key)
{
    if (keypos >= keyavail) return 0;
    *pressed = keys[keypos].pressed;
    *key = (unsigned char) keys[keypos].key;
    ++keypos;
    return 1;
}

// One F line per presented frame: FNV-1a over 320*200 RGB triples (the
// gamma-corrected palette colour of each pixel, row-major from top-left).
void DG_DrawFrame(void)
{
    uint64_t h = FNV0;
    int i;
    unsigned char rgb[SCREENWIDTH * 3];
    if (mode != M_GAME)
    {
        ++framecount;
        return;
    }
    for (i = 0; i < SCREENHEIGHT; ++i)
    {
        int x;
        for (x = 0; x < SCREENWIDTH; ++x)
        {
            byte c = I_VideoBuffer[i * SCREENWIDTH + x];
            rgb[x * 3] = pal[c][0]; rgb[x * 3 + 1] = pal[c][1]; rgb[x * 3 + 2] = pal[c][2];
        }
        h = fnv(h, rgb, sizeof rgb);
    }
    emit("F %d %d %016llx\n", framecount, curtick, (unsigned long long) h);
    if (full)
    {
        fprintf(full, "=== frame %d\n", framecount);
        for (i = 0; i < SCREENWIDTH * SCREENHEIGHT; ++i)
        {
            byte c = I_VideoBuffer[i];
            fputc(pal[c][0], full); fputc(pal[c][1], full); fputc(pal[c][2], full);
        }
        fputc('\n', full);
    }
    ++framecount;
}

// ---------------------------------------------------------------- sound
//
// The harness sound device logs every call. A started sound "plays" until
// the virtual clock reaches start + floor(samples * 1000 / rate), where rate
// and samples are the DMX lump's header fields (u16 at offset 2, u32 at
// offset 4). A sound whose lump is missing or shorter than 8 bytes plays 0 ms.

#define NCH 16
static uint32_t chan_end[NCH];

static snddevice_t dg_devices[] = { SNDDEVICE_SB };

// Config variables i_sound.c binds; normally defined by the SDL sound module.
int use_libsamplerate = 0;
float libsamplerate_scale = 0.65f;

static boolean snd_init(boolean prefix) { (void) prefix; return true; }
static void snd_shutdown(void) {}
static int snd_lumpnum(sfxinfo_t *sfx)
{
    char name[16];
    snprintf(name, sizeof name, "ds%s", sfx->name);
    return W_CheckNumForName(name);
}
static void snd_update(void) {}
static void snd_params(int ch, int vol, int sep)
{
    emit("S param %d %d %d\n", ch, vol, sep);
}
static int snd_start(sfxinfo_t *sfx, int ch, int vol, int sep)
{
    int lump = snd_lumpnum(sfx);
    uint32_t len = 0;
    emit("S start %s %d %d %d\n", sfx->name, ch, vol, sep);
    if (lump >= 0 && W_LumpLength(lump) >= 8)
    {
        const byte *d = W_CacheLumpNum(lump, PU_STATIC);
        uint32_t rate = d[2] | (d[3] << 8);
        uint32_t samples = d[4] | (d[5] << 8) | (d[6] << 16) | ((uint32_t) d[7] << 24);
        if (rate) len = (uint32_t) (((uint64_t) samples * 1000) / rate);
        W_ReleaseLumpNum(lump);
    }
    if (ch >= 0 && ch < NCH) chan_end[ch] = vclock + len;
    return ch;
}
static void snd_stop(int ch)
{
    emit("S stop %d\n", ch);
    if (ch >= 0 && ch < NCH) chan_end[ch] = 0;
}
static boolean snd_playing(int ch)
{
    return ch >= 0 && ch < NCH && vclock < chan_end[ch];
}
static void snd_cache(sfxinfo_t *s, int n) { (void) s; (void) n; }

sound_module_t DG_sound_module = {
    dg_devices, 1, snd_init, snd_shutdown, snd_lumpnum, snd_update,
    snd_params, snd_start, snd_stop, snd_playing, snd_cache,
};

static int music_playing;
static boolean mus_init(void) { return true; }
static void mus_shutdown(void) {}
static void mus_volume(int v) { emit("M volume %d\n", v); }
static void mus_pause(void) { emit("M pause\n"); }
static void mus_resume(void) { emit("M resume\n"); }
static void *mus_register(void *data, int len)
{
    emit("M register %d %016llx\n", len, (unsigned long long) fnv(FNV0, data, len));
    return (void *) 1;
}
static void mus_unregister(void *h) { (void) h; emit("M unregister\n"); }
static void mus_play(void *h, boolean loop) { (void) h; music_playing = 1; emit("M play %d\n", loop ? 1 : 0); }
static void mus_stop(void) { music_playing = 0; emit("M stop\n"); }
static boolean mus_isplaying(void) { return music_playing; }
static void mus_poll(void) {}

music_module_t DG_music_module = {
    dg_devices, 1, mus_init, mus_shutdown, mus_volume, mus_pause, mus_resume,
    mus_register, mus_unregister, mus_play, mus_stop, mus_isplaying, mus_poll,
};

// ---------------------------------------------------------------- state dump

static int thinker_index(thinker_t *t)
{
    thinker_t *th;
    int i = 0;
    if (!t) return -1;
    for (th = thinkercap.next; th != &thinkercap; th = th->next, ++i)
        if (th == t) return i;
    return -2;   // not in the list (dangling)
}
#define TI(p) thinker_index((thinker_t *) (p))
#define SEC(p) ((p) ? (int) ((sector_t *) (p) - sectors) : -1)

static int in_list(void **list, int n, void *p)
{
    int i;
    for (i = 0; i < n; ++i) if (list[i] == p) return 1;
    return 0;
}

// The dynamic state of the level: everything a tic can change.
static void dump_state(void)
{
    thinker_t *th;
    int i, j;
    player_t *p = &players[consoleplayer];

    tb_add("globals %d %d %d %d %d %d %d %d %d %d\n", gamestate, leveltime, prndindex, rndindex,
           totalkills, totalitems, totalsecret, gameepisode, gamemap, gameskill);
    tb_add("player %d %d %d %d %d %d %d %d %d %d %d\n", TI(p->mo), p->playerstate, p->viewz, p->viewheight,
           p->deltaviewheight, p->bob, p->health, p->armorpoints, p->armortype, p->backpack, p->cheats);
    tb_add("player.powers");
    for (i = 0; i < NUMPOWERS; ++i) tb_add(" %d", p->powers[i]);
    tb_add("\nplayer.cards");
    for (i = 0; i < NUMCARDS; ++i) tb_add(" %d", p->cards[i]);
    tb_add("\nplayer.weapons %d %d", p->readyweapon, p->pendingweapon);
    for (i = 0; i < NUMWEAPONS; ++i) tb_add(" %d", p->weaponowned[i]);
    tb_add("\nplayer.ammo");
    for (i = 0; i < NUMAMMO; ++i) tb_add(" %d/%d", p->ammo[i], p->maxammo[i]);
    tb_add("\nplayer.misc %d %d %d %d %d %d %d %d %d %d %d %d\n", p->attackdown, p->usedown, p->refire,
           p->killcount, p->itemcount, p->secretcount, p->damagecount, p->bonuscount, TI(p->attacker),
           p->extralight, p->fixedcolormap, p->didsecret);
    tb_add("player.message %s\n", p->message ? p->message : "-");
    for (i = 0; i < NUMPSPRITES; ++i)
        tb_add("player.psp %d %d %d %d\n", p->psprites[i].state ? (int) (p->psprites[i].state - states) : -1,
               p->psprites[i].tics, p->psprites[i].sx, p->psprites[i].sy);

    for (th = thinkercap.next, i = 0; th != &thinkercap; th = th->next, ++i)
    {
        if (th->function.acp1 == (actionf_p1) P_MobjThinker)
        {
            mobj_t *m = (mobj_t *) th;
            tb_add("%d mobj %d %d %d %d %u %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d\n", i,
                   m->type, m->x, m->y, m->z, m->angle, m->sprite, m->frame,
                   m->subsector ? (int) (m->subsector - subsectors) : -1,
                   m->floorz, m->ceilingz, m->radius, m->height, m->momx, m->momy, m->momz,
                   m->tics, m->state ? (int) (m->state - states) : -1, m->flags, m->health,
                   m->movedir, m->movecount, TI(m->target), m->reactiontime, m->threshold,
                   m->lastlook, TI(m->tracer));
        }
        else if (th->function.acp1 == (actionf_p1) T_MoveCeiling
                 || (th->function.acv == NULL && in_list((void **) activeceilings, MAXCEILINGS, th)))
        {
            ceiling_t *c = (ceiling_t *) th;
            tb_add("%d ceiling %d %d %d %d %d %d %d %d %d %d\n", i, th->function.acv != NULL, c->type,
                   SEC(c->sector), c->bottomheight, c->topheight, c->speed, c->crush, c->direction,
                   c->tag, c->olddirection);
        }
        else if (th->function.acp1 == (actionf_p1) T_VerticalDoor)
        {
            vldoor_t *d = (vldoor_t *) th;
            tb_add("%d door %d %d %d %d %d %d %d\n", i, d->type, SEC(d->sector), d->topheight, d->speed,
                   d->direction, d->topwait, d->topcountdown);
        }
        else if (th->function.acp1 == (actionf_p1) T_MoveFloor)
        {
            floormove_t *f = (floormove_t *) th;
            tb_add("%d floor %d %d %d %d %d %d %d %d\n", i, f->type, f->crush, SEC(f->sector), f->direction,
                   f->newspecial, f->texture, f->floordestheight, f->speed);
        }
        else if (th->function.acp1 == (actionf_p1) T_PlatRaise
                 || (th->function.acv == NULL && in_list((void **) activeplats, MAXPLATS, th)))
        {
            plat_t *q = (plat_t *) th;
            tb_add("%d plat %d %d %d %d %d %d %d %d %d %d %d %d\n", i, th->function.acv != NULL, SEC(q->sector),
                   q->speed, q->low, q->high, q->wait, q->count, q->status, q->oldstatus, q->crush, q->tag,
                   q->type);
        }
        else if (th->function.acp1 == (actionf_p1) T_LightFlash)
        {
            lightflash_t *l = (lightflash_t *) th;
            tb_add("%d lightflash %d %d %d %d %d %d\n", i, SEC(l->sector), l->count, l->maxlight, l->minlight,
                   l->maxtime, l->mintime);
        }
        else if (th->function.acp1 == (actionf_p1) T_StrobeFlash)
        {
            strobe_t *s = (strobe_t *) th;
            tb_add("%d strobe %d %d %d %d %d %d\n", i, SEC(s->sector), s->count, s->minlight, s->maxlight,
                   s->darktime, s->brighttime);
        }
        else if (th->function.acp1 == (actionf_p1) T_Glow)
        {
            glow_t *g = (glow_t *) th;
            tb_add("%d glow %d %d %d %d\n", i, SEC(g->sector), g->minlight, g->maxlight, g->direction);
        }
        else if (th->function.acp1 == (actionf_p1) T_FireFlicker)
        {
            fireflicker_t *f = (fireflicker_t *) th;
            tb_add("%d flicker %d %d %d %d\n", i, SEC(f->sector), f->count, f->maxlight, f->minlight);
        }
        else if (th->function.acv == (actionf_v) (-1))
        {
            tb_add("%d removed\n", i);
        }
        else
        {
            tb_add("%d other\n", i);
        }
    }

    for (i = 0; i < numsectors; ++i)
    {
        sector_t *s = &sectors[i];
        tb_add("sector %d %d %d %d %d %d %d %d %d %d\n", i, s->floorheight, s->ceilingheight, s->floorpic,
               s->ceilingpic, s->lightlevel, s->special, s->tag, s->soundtraversed, TI(s->specialdata));
        tb_add("sector.soundtarget %d %d\n", i, TI(s->soundtarget));
    }
    for (i = 0; i < numlines; ++i)
        tb_add("line %d %d %d\n", i, lines[i].flags, lines[i].special);
    for (i = 0; i < numsides; ++i)
        tb_add("side %d %d %d %d %d %d\n", i, sides[i].textureoffset, sides[i].rowoffset,
               sides[i].toptexture, sides[i].bottomtexture, sides[i].midtexture);
    for (i = 0; i < MAXBUTTONS; ++i)
        if (buttonlist[i].btimer)
            tb_add("button %d %d %d %d %d\n", i, buttonlist[i].line ? (int) (buttonlist[i].line - lines) : -1,
                   buttonlist[i].where, buttonlist[i].btexture, buttonlist[i].btimer);
    for (j = 0; j < numsectors; ++j)
    {
        mobj_t *m;
        tb_add("sector.things %d", j);
        for (m = sectors[j].thinglist; m; m = m->snext) tb_add(" %d", TI(m));
        tb_add("\n");
    }
}

// The level as P_SetupLevel built it: one hash per section.
static void dump_level(void)
{
    int i, j;

    tb_reset();
    for (i = 0; i < numvertexes; ++i) tb_add("%d %d\n", vertexes[i].x, vertexes[i].y);
    emit("vertexes %d %016llx\n", numvertexes, (unsigned long long) tb_hash("vertexes"));

    tb_reset();
    for (i = 0; i < numsectors; ++i)
    {
        sector_t *s = &sectors[i];
        tb_add("%d %d %d %d %d %d %d %d %d %d %d %d %d %d", s->floorheight, s->ceilingheight, s->floorpic,
               s->ceilingpic, s->lightlevel, s->special, s->tag, s->linecount, s->blockbox[0], s->blockbox[1],
               s->blockbox[2], s->blockbox[3], s->soundorg.x, s->soundorg.y);
        for (j = 0; j < s->linecount; ++j) tb_add(" %d", (int) (s->lines[j] - lines));
        tb_add("\n");
    }
    emit("sectors %d %016llx\n", numsectors, (unsigned long long) tb_hash("sectors"));

    tb_reset();
    for (i = 0; i < numsides; ++i)
        tb_add("%d %d %d %d %d %d\n", sides[i].textureoffset, sides[i].rowoffset, sides[i].toptexture,
               sides[i].bottomtexture, sides[i].midtexture, SEC(sides[i].sector));
    emit("sides %d %016llx\n", numsides, (unsigned long long) tb_hash("sides"));

    tb_reset();
    for (i = 0; i < numlines; ++i)
    {
        line_t *l = &lines[i];
        tb_add("%d %d %d %d %d %d %d %d %d %d %d %d %d %d %d %d\n", (int) (l->v1 - vertexes),
               (int) (l->v2 - vertexes), l->dx, l->dy, l->flags, l->special, l->tag, l->sidenum[0],
               l->sidenum[1], l->bbox[0], l->bbox[1], l->bbox[2], l->bbox[3], l->slopetype,
               SEC(l->frontsector), SEC(l->backsector));
    }
    emit("lines %d %016llx\n", numlines, (unsigned long long) tb_hash("lines"));

    tb_reset();
    for (i = 0; i < numsegs; ++i)
    {
        seg_t *s = &segs[i];
        tb_add("%d %d %d %u %d %d %d %d\n", (int) (s->v1 - vertexes), (int) (s->v2 - vertexes), s->offset,
               s->angle, (int) (s->sidedef - sides), (int) (s->linedef - lines), SEC(s->frontsector),
               SEC(s->backsector));
    }
    emit("segs %d %016llx\n", numsegs, (unsigned long long) tb_hash("segs"));

    tb_reset();
    for (i = 0; i < numsubsectors; ++i)
        tb_add("%d %d %d\n", SEC(subsectors[i].sector), subsectors[i].numlines, subsectors[i].firstline);
    emit("subsectors %d %016llx\n", numsubsectors, (unsigned long long) tb_hash("subsectors"));

    tb_reset();
    for (i = 0; i < numnodes; ++i)
    {
        node_t *n = &nodes[i];
        tb_add("%d %d %d %d", n->x, n->y, n->dx, n->dy);
        for (j = 0; j < 4; ++j) tb_add(" %d", n->bbox[0][j]);
        for (j = 0; j < 4; ++j) tb_add(" %d", n->bbox[1][j]);
        tb_add(" %d %d\n", n->children[0], n->children[1]);
    }
    emit("nodes %d %016llx\n", numnodes, (unsigned long long) tb_hash("nodes"));

    {
        // The blockmap after loading: origin, size, and every block's line
        // list (offsets resolved, -1 terminated lists as stored).
        tb_reset();
        tb_add("%d %d %d %d\n", bmaporgx, bmaporgy, bmapwidth, bmapheight);
        for (i = 0; i < bmapwidth * bmapheight; ++i)
        {
            short *list = blockmaplump + blockmap[i];
            tb_add("%d:", i);
            for (; *list != -1; ++list) tb_add(" %d", *list);
            tb_add("\n");
        }
        emit("blockmap %d %016llx\n", bmapwidth * bmapheight, (unsigned long long) tb_hash("blockmap"));
    }

    {
        int n = (numsectors * numsectors + 7) / 8;
        emit("reject %d %016llx\n", n, (unsigned long long) fnv(FNV0, rejectmatrix, n));
    }

    tb_reset();
    dump_state();
    emit("state %016llx\n", (unsigned long long) tb_hash("state"));
}

// ---------------------------------------------------------------- hooks

void DG_HarnessTiccmd(ticcmd_t *cmd, int maketic)
{
    if (mode != M_SIM) return;
    cmd->forwardmove = 0; cmd->sidemove = 0; cmd->angleturn = 0; cmd->buttons = 0; cmd->chatchar = 0;
    if (maketic >= 0 && maketic < ncmds)
    {
        cmd->forwardmove = (signed char) cmds[maketic].fwd;
        cmd->sidemove = (signed char) cmds[maketic].side;
        cmd->angleturn = (short) cmds[maketic].turn;
        cmd->buttons = (byte) cmds[maketic].buttons;
    }
}

void DG_HarnessAfterTicker(void)
{
    if (mode != M_SIM || gamestate != GS_LEVEL) return;
    tb_reset();
    dump_state();
    {
        char label[64];
        snprintf(label, sizeof label, "tic %d", gametic);
        emit("T %d %d %016llx\n", gametic, leveltime, (unsigned long long) tb_hash(label));
    }
}

// doomgeneric's I_Quit runs the exit functions and returns. The harness
// ends the run there: it registers this last, so it runs first.
static void on_quit(void)
{
    quitting = 1;
    exit(0);
}

static void on_exit_any(void)
{
    if (!out) return;
    emit("END %s frames=%d tick=%d\n", quitting ? "quit" : "error", framecount, curtick);
    fclose(out);
    out = NULL;
    if (full) { fclose(full); full = NULL; }
}

// ---------------------------------------------------------------- engine modes

static void start_engine(void)
{
    static char *argv[80];
    int argc = 0, i;
    argv[argc++] = "doomref";
    argv[argc++] = "-iwad";
    argv[argc++] = wadpath;
    for (i = 0; i < nargs; ++i) argv[argc++] = args[i];
    argv[argc] = NULL;
    keyavail = 0;
    while (keyavail < nkeys && keys[keyavail].tick <= 0) ++keyavail;
    doomgeneric_Create(argc, argv);
    I_AtExit(on_quit, false);
}

static void run_ticks(void)
{
    int k, c = 0;
    for (k = 1; k <= tics; ++k)
    {
        uint32_t t = 1000 + (uint32_t) (((uint64_t) k * 1000) / 35);
        curtick = k;
        if (vclock < t) vclock = t;
        while (keyavail < nkeys && keys[keyavail].tick <= k) ++keyavail;
        for (; c < ncalls && calls[c].tick <= k; ++c)
        {
            if (calls[c].tick == k && gamestate == GS_LEVEL && gameaction == ga_nothing)
            {
                emit("C %d %s\n", k, calls[c].secret ? "secretexit" : "exit");
                if (calls[c].secret) G_SecretExitLevel(); else G_ExitLevel();
            }
        }
        doomgeneric_Tick();
    }
    quitting = 1;
    emit("END done frames=%d tick=%d\n", framecount, curtick);
    fclose(out);
    out = NULL;
}

static void op_view(void)
{
    int i, n = 0;
    player_t *p = &players[consoleplayer];
    for (i = 0; i < nops; ++i)
    {
        int ss, size, detail, extralight, fixedcm, k;
        unsigned int ang;
        int64_t sx = 0, sy = 0;
        mobj_t *mo = p->mo;
        subsector_t *sub;
        fixed_t x, y, z;
        uint64_t h;
        if (sscanf(ops[i], "view %d %u %d %d %d %d", &ss, &ang, &size, &detail, &extralight, &fixedcm) != 6)
            die("bad view line");
        sub = &subsectors[((ss % numsubsectors) + numsubsectors) % numsubsectors];
        for (k = 0; k < sub->numlines; ++k)
        {
            sx += segs[sub->firstline + k].v1->x;
            sy += segs[sub->firstline + k].v1->y;
        }
        x = (fixed_t) (sx / sub->numlines);
        y = (fixed_t) (sy / sub->numlines);
        P_UnsetThingPosition(mo);
        mo->x = x; mo->y = y;
        P_SetThingPosition(mo);
        z = mo->subsector->sector->floorheight;
        mo->z = z;
        mo->angle = ang;
        p->viewz = z + 41 * FRACUNIT;
        if (p->viewz > mo->subsector->sector->ceilingheight - 4 * FRACUNIT)
            p->viewz = mo->subsector->sector->ceilingheight - 4 * FRACUNIT;
        p->extralight = extralight;
        p->fixedcolormap = fixedcm;
        R_SetViewSize(size, detail);
        R_ExecuteSetViewSize();
        memset(I_VideoBuffer, 0, SCREENWIDTH * SCREENHEIGHT);
        R_RenderPlayerView(p);
        h = fnv(FNV0, I_VideoBuffer, SCREENWIDTH * SCREENHEIGHT);
        if (full)
        {
            fprintf(full, "=== view %d\n", n);
            fwrite(I_VideoBuffer, 1, SCREENWIDTH * SCREENHEIGHT, full);
            fputc('\n', full);
        }
        emit("V %d %d %d %016llx\n", n++, x, y, (unsigned long long) h);
    }
}

// ---------------------------------------------------------------- data modes

static void data_init(void)
{
    Z_Init();
    if (!W_AddFile(wadpath)) die("cannot open iwad");
    W_GenerateHashTable();
}

static int parse_int(const char *s) { return (int) strtol(s, NULL, 0); }

static void op_math(void)
{
    int i;
    M_ClearRandom();
    for (i = 0; i < nops; ++i)
    {
        char op[32];
        long long a[6] = {0};
        int n = sscanf(ops[i], "%31s %lld %lld %lld %lld %lld %lld", op, &a[0], &a[1], &a[2], &a[3], &a[4], &a[5]);
        if (n < 1) continue;
        if (!strcmp(op, "fixedmul")) emit("%d\n", FixedMul((fixed_t) a[0], (fixed_t) a[1]));
        else if (!strcmp(op, "fixeddiv")) emit("%d\n", FixedDiv((fixed_t) a[0], (fixed_t) a[1]));
        else if (!strcmp(op, "pointtoangle"))
            emit("%u\n", R_PointToAngle2((fixed_t) a[0], (fixed_t) a[1], (fixed_t) a[2], (fixed_t) a[3]));
        else if (!strcmp(op, "pointtodist"))
        {
            viewx = (fixed_t) a[0]; viewy = (fixed_t) a[1];
            emit("%d\n", R_PointToDist((fixed_t) a[2], (fixed_t) a[3]));
        }
        else if (!strcmp(op, "aproxdist")) emit("%d\n", P_AproxDistance((fixed_t) a[0], (fixed_t) a[1]));
        else if (!strcmp(op, "slopediv")) emit("%d\n", SlopeDiv((unsigned) a[0], (unsigned) a[1]));
        else if (!strcmp(op, "finesine")) emit("%d\n", finesine[((a[0] % (5 * FINEANGLES / 4)) + (5 * FINEANGLES / 4)) % (5 * FINEANGLES / 4)]);
        else if (!strcmp(op, "finetangent")) emit("%d\n", finetangent[a[0] & (FINEANGLES / 2 - 1)]);
        else if (!strcmp(op, "tantoangle")) emit("%u\n", tantoangle[a[0] & 2047]);
        else if (!strcmp(op, "divlineside"))
        {
            divline_t d;
            d.x = (fixed_t) a[2]; d.y = (fixed_t) a[3]; d.dx = (fixed_t) a[4]; d.dy = (fixed_t) a[5];
            emit("%d\n", P_PointOnDivlineSide((fixed_t) a[0], (fixed_t) a[1], &d));
        }
        else if (!strcmp(op, "prandom")) { int k; for (k = 0; k < a[0]; ++k) emit("%d%c", P_Random(), k + 1 < a[0] ? ' ' : '\n'); }
        else if (!strcmp(op, "mrandom")) { int k; for (k = 0; k < a[0]; ++k) emit("%d%c", M_Random(), k + 1 < a[0] ? ' ' : '\n'); }
        else if (!strcmp(op, "clearrandom")) { M_ClearRandom(); emit("ok\n"); }
        else die("unknown math op");
    }
}

static void op_wad(void)
{
    int i;
    data_init();
    emit("numlumps %u\n", numlumps);
    for (i = 0; i < nops; ++i)
    {
        char op[32], a[64];
        if (sscanf(ops[i], "%31s %63s", op, a) != 2) die("bad wad line");
        if (!strcmp(op, "name"))
        {
            int n = W_CheckNumForName(a);
            if (n < 0) emit("%s -1\n", a);
            else
            {
                int len = W_LumpLength(n);
                byte *d = W_CacheLumpNum(n, PU_STATIC);
                emit("%s %d %d %016llx\n", a, n, len, (unsigned long long) fnv(FNV0, d, len));
                W_ReleaseLumpNum(n);
            }
        }
        else if (!strcmp(op, "num"))
        {
            int n = parse_int(a);
            if (n < 0 || (unsigned) n >= numlumps) emit("%d -\n", n);
            else
            {
                char name[9];
                int len = W_LumpLength(n);
                byte *d = W_CacheLumpNum(n, PU_STATIC);
                memcpy(name, lumpinfo[n].name, 8); name[8] = 0;
                emit("%d %s %d %016llx\n", n, name[0] ? name : "-", len, (unsigned long long) fnv(FNV0, d, len));
                W_ReleaseLumpNum(n);
            }
        }
        else die("unknown wad op");
    }
}

static void op_patch(void)
{
    int i;
    static byte buf[SCREENWIDTH * SCREENHEIGHT];
    data_init();
    V_UseBuffer(buf);
    for (i = 0; i < nops; ++i)
    {
        char op[32], name[64];
        int x = 0, y = 0;
        int n = sscanf(ops[i], "%31s %63s %d %d", op, name, &x, &y);
        if (n < 1) continue;
        if (!strcmp(op, "clear")) memset(buf, parse_int(name) & 255, sizeof buf);
        else if (!strcmp(op, "patch") || !strcmp(op, "patchflip"))
        {
            patch_t *p;
            if (n != 4) die("bad patch line");
            p = W_CacheLumpName(name, PU_STATIC);
            if (!strcmp(op, "patch")) V_DrawPatch(x, y, p); else V_DrawPatchFlipped(x, y, p);
        }
        else if (!strcmp(op, "hash"))
        {
            emit("%016llx\n", (unsigned long long) fnv(FNV0, buf, sizeof buf));
            if (full) { fprintf(full, "=== screen\n"); fwrite(buf, 1, sizeof buf, full); fputc('\n', full); }
        }
        else die("unknown patch op");
    }
}

typedef struct { short originx, originy; int patch; } h_texpatch_t;
typedef struct h_texture_s { char name[8]; short width, height; int index; struct h_texture_s *next;
                             short patchcount; h_texpatch_t patches[1]; } h_texture_t;

static void op_texture(void)
{
    int i;
    data_init();
    R_InitData();
    R_InitSprites(sprnames);
    for (i = 0; i < nops; ++i)
    {
        char op[32], a[64];
        int n = sscanf(ops[i], "%31s %63s", op, a);
        if (n < 1) continue;
        if (!strcmp(op, "counts"))
            emit("textures %d flats %d first %d spritelumps %d sprites %d\n", numtextures, numflats, firstflat,
                 numspritelumps, numsprites);
        else if (!strcmp(op, "texture"))
        {
            int t = R_CheckTextureNumForName(a);
            h_texture_t *tx;
            int c;
            uint64_t h = FNV0;
            if (t < 0) { emit("%s -1\n", a); continue; }
            tx = (h_texture_t *) (void *) textures[t];
            for (c = 0; c < tx->width; ++c)
            {
                int lump = texturecolumnlump[t][c];
                int ofs = texturecolumnofs[t][c];
                h = fnv(h, &lump, 4);
                h = fnv(h, &ofs, 4);
            }
            if (texturecompositesize[t] > 0)
            {
                // R_GetColumn builds the composite when it reads a column
                // that has no single patch (lump -1).
                for (c = 0; c < tx->width && !texturecomposite[t]; ++c)
                    if (texturecolumnlump[t][c] == -1) R_GetColumn(t, c);
                if (!texturecomposite[t]) die("composite was not built");
                h = fnv(h, texturecomposite[t], texturecompositesize[t]);
            }
            emit("%s %d %d %d %d %d %d %016llx\n", a, t, tx->width, tx->height, tx->patchcount, texturewidthmask[t],
                 texturecompositesize[t], (unsigned long long) h);
        }
        else if (!strcmp(op, "flat"))
        {
            int f = W_CheckNumForName(a) < 0 ? -1 : R_FlatNumForName(a);
            if (f < 0) emit("%s -1\n", a);
            else
            {
                byte *d = W_CacheLumpNum(firstflat + f, PU_STATIC);
                emit("%s %d %016llx\n", a, f, (unsigned long long) fnv(FNV0, d, 4096));
            }
        }
        else if (!strcmp(op, "colormaps"))
            emit("colormaps %016llx\n", (unsigned long long) fnv(FNV0, colormaps, 34 * 256));
        else if (!strcmp(op, "spritelump"))
        {
            int k = parse_int(a);
            if (k < 0 || k >= numspritelumps) die("spritelump out of range");
            emit("spritelump %d %d %d %d\n", k, spritewidth[k], spriteoffset[k], spritetopoffset[k]);
        }
        else if (!strcmp(op, "sprite"))
        {
            int k = parse_int(a), f, r;
            if (k < 0 || k >= numsprites) die("sprite out of range");
            emit("sprite %d %d", k, sprites[k].numframes);
            for (f = 0; f < sprites[k].numframes; ++f)
            {
                spriteframe_t *sf = &sprites[k].spriteframes[f];
                emit(" [%d", sf->rotate);
                for (r = 0; r < 8; ++r) emit(" %d/%d", sf->lump[r], sf->flip[r]);
                emit("]");
            }
            emit("\n");
        }
        else die("unknown texture op");
    }
}

// ---------------------------------------------------------------- main

int main(int argc, char **argv)
{
    const char *fullpath = NULL;
    int a = 1;
    if (argc > 2 && !strcmp(argv[1], "--full")) { fullpath = argv[2]; a = 3; }
    if (argc - a != 3)
    {
        fprintf(stderr, "usage: doomref [--full FILE] <wad-dir> <script> <out>\n");
        return 2;
    }
    read_script(argv[a + 1], argv[a]);
    out = fopen(argv[a + 2], "w");
    if (!out) die("cannot write output");
    if (fullpath && !(full = fopen(fullpath, "wb"))) die("cannot write --full file");
    emit("doomrs-trace 1 %s\n", modenames[mode]);
    atexit(on_exit_any);

    switch (mode)
    {
    case M_GAME:
    case M_SIM:
        start_engine();
        run_ticks();
        break;
    case M_LEVEL:
        start_engine();
        dump_level();
        break;
    case M_VIEW:
        start_engine();
        op_view();
        break;
    case M_MATH: op_math(); break;
    case M_WAD: op_wad(); break;
    case M_PATCH: op_patch(); break;
    case M_TEXTURE: op_texture(); break;
    }
    if (out)
    {
        quitting = 1;
        emit("END done frames=%d tick=%d\n", framecount, curtick);
        fclose(out);
        out = NULL;
    }
    if (full) { fclose(full); full = NULL; }
    return 0;
}
