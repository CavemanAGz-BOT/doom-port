//! Texture, flat, sprite-lump and colormap setup: r_data.c (`R_InitData`)
//! and the sprite definitions of r_things.c (`R_InitSprites`).
//!
//! Lumps are read as the original reads them from zone memory: every block
//! is followed by 256 zero bytes, so a read past the end of a lump gives
//! zeros (see spec/HARNESS.md). Reads further out than that, which the
//! original would take from unrelated memory, also give zeros here, and a
//! column walk that runs off that far stops as if it met the 0xff end mark.

use crate::wad::{lump_name_hash, Wad, WadError};

/// Zero bytes that follow every zone block.
const ZONE_PAD: usize = 256;

fn byte_at(d: &[u8], at: i64) -> u8 {
    if at < 0 {
        return 0;
    }
    d.get(at as usize).copied().unwrap_or(0)
}

fn i16_at(d: &[u8], at: i64) -> i16 {
    i16::from_le_bytes([byte_at(d, at), byte_at(d, at + 1)])
}

fn i32_at(d: &[u8], at: i64) -> i32 {
    i32::from_le_bytes([byte_at(d, at), byte_at(d, at + 1), byte_at(d, at + 2), byte_at(d, at + 3)])
}

/// `strncasecmp(a, b, n) == 0`, a missing byte counting as NUL.
fn names_equal_n(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        let ca = a.get(i).copied().unwrap_or(0);
        let cb = b.get(i).copied().unwrap_or(0);
        if ca.to_ascii_lowercase() != cb.to_ascii_lowercase() {
            return false;
        }
        if ca == 0 {
            return true;
        }
    }
    true
}

/// The name as `%s` prints a `char[8]` that may lack its NUL.
fn name8(n: &[u8; 8]) -> String {
    let end = n.iter().position(|&c| c == 0).unwrap_or(8);
    String::from_utf8_lossy(&n[..end]).into_owned()
}

/// `texpatch_t`.
#[derive(Clone, Copy, Debug)]
pub struct TexPatch {
    pub originx: i16,
    pub originy: i16,
    pub patch: i32,
}

/// `texture_t`.
#[derive(Clone, Debug)]
pub struct Texture {
    pub name: [u8; 8],
    pub width: i16,
    pub height: i16,
    pub index: i32,
    pub patchcount: i16,
    pub patches: Vec<TexPatch>,
}

/// `spriteframe_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteFrame {
    /// -1 (no lump seen), 0 (one lump for all angles) or 1 (8 rotations).
    pub rotate: i32,
    pub lump: [i16; 8],
    pub flip: [u8; 8],
}

impl SpriteFrame {
    /// What `memset(sprtemp, -1, ...)` leaves.
    const UNSET: SpriteFrame = SpriteFrame { rotate: -1, lump: [-1; 8], flip: [0xff; 8] };
}

/// `spritedef_t`.
#[derive(Clone, Debug, Default)]
pub struct SpriteDef {
    pub frames: Vec<SpriteFrame>,
}

/// Everything `R_InitData` and `R_InitSprites` set up.
#[derive(Debug, Default)]
pub struct RData {
    pub textures: Vec<Texture>,
    hashtable: Vec<Vec<usize>>,
    pub texturewidthmask: Vec<i32>,
    pub textureheight: Vec<i32>,
    pub texturecompositesize: Vec<i32>,
    pub texturecolumnlump: Vec<Vec<i16>>,
    pub texturecolumnofs: Vec<Vec<u16>>,
    pub texturecomposite: Vec<Option<Vec<u8>>>,
    pub texturetranslation: Vec<i32>,

    pub firstflat: i32,
    pub lastflat: i32,
    pub numflats: i32,
    pub flattranslation: Vec<i32>,

    pub firstspritelump: i32,
    pub lastspritelump: i32,
    pub numspritelumps: i32,
    pub spritewidth: Vec<i32>,
    pub spriteoffset: Vec<i32>,
    pub spritetopoffset: Vec<i32>,

    /// The COLORMAP lump followed by its zone padding.
    pub colormaps: Vec<u8>,

    pub sprites: Vec<SpriteDef>,
}

/// A copy of a lump's bytes (a cached lump stays valid in the original).
fn lump_bytes(wad: &mut Wad, lump: i32) -> Result<Vec<u8>, WadError> {
    Ok(wad.cache_lump_num(lump)?.to_vec())
}

/// `R_DrawColumnInCache`: the posts of the column at `col` in `patch`,
/// clipped to `cacheheight`, into `cache[base..]`.
fn draw_column_in_cache(patch: &[u8], mut col: i64, cache: &mut [u8], base: i64, originy: i32, cacheheight: i32) {
    let limit = patch.len() as i64 + ZONE_PAD as i64;
    loop {
        if col < 0 || col >= limit {
            return;
        }
        let topdelta = byte_at(patch, col);
        if topdelta == 0xff {
            return;
        }
        let length = byte_at(patch, col + 1);
        let source = col + 3;
        let mut count = i32::from(length);
        let mut position = originy.wrapping_add(i32::from(topdelta));
        if position < 0 {
            count = count.wrapping_add(position);
            position = 0;
        }
        if position.wrapping_add(count) > cacheheight {
            count = cacheheight.wrapping_sub(position);
        }
        for k in 0..count.max(0) as i64 {
            let dst = base + i64::from(position) + k;
            if dst >= 0 && (dst as usize) < cache.len() {
                cache[dst as usize] = byte_at(patch, source + k);
            }
        }
        col += i64::from(length) + 4;
    }
}

impl RData {
    /// `R_InitData` (textures, flats, sprite lumps, colormaps) followed by
    /// `R_InitSprites(namelist)`.
    pub fn init(wad: &mut Wad, namelist: &[&[u8]]) -> Result<RData, WadError> {
        let mut r = RData::default();
        r.init_textures(wad)?;
        r.init_flats(wad)?;
        r.init_sprite_lumps(wad)?;
        r.init_colormaps(wad)?;
        r.init_sprite_defs(wad, namelist)?;
        Ok(r)
    }

    /// `R_InitTextures`.
    fn init_textures(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let names = wad.cache_lump_name(b"PNAMES")?.to_vec();
        let nummappatches = i32_at(&names, 0);
        let mut patchlookup = Vec::with_capacity(nummappatches.max(0) as usize);
        for i in 0..i64::from(nummappatches.max(0)) {
            // M_StringCopy into name[9]: up to 8 characters, stops at NUL.
            let mut name = Vec::with_capacity(8);
            for k in 0..8 {
                let c = byte_at(&names, 4 + i * 8 + k);
                if c == 0 {
                    break;
                }
                name.push(c);
            }
            patchlookup.push(wad.check_num_for_name(&name));
        }

        let t1 = wad.get_num_for_name(b"TEXTURE1")?;
        let maptex1 = lump_bytes(wad, t1)?;
        let numtextures1 = i32_at(&maptex1, 0);
        let maxoff1 = wad.lump_length(t1 as u32)?;
        let (maptex2, numtextures2, maxoff2) = if wad.check_num_for_name(b"TEXTURE2") != -1 {
            let t2 = wad.get_num_for_name(b"TEXTURE2")?;
            let m = lump_bytes(wad, t2)?;
            let n = i32_at(&m, 0);
            let mo = wad.lump_length(t2 as u32)?;
            (Some(m), n, mo)
        } else {
            (None, 0, 0)
        };
        let numtextures = numtextures1.wrapping_add(numtextures2);
        let nt = numtextures.max(0) as usize;

        // The "really complex printing" needs both markers.
        wad.get_num_for_name(b"S_START")?;
        wad.get_num_for_name(b"S_END")?;

        self.textures = Vec::with_capacity(nt);
        self.texturecolumnlump = Vec::with_capacity(nt);
        self.texturecolumnofs = Vec::with_capacity(nt);
        self.texturewidthmask = Vec::with_capacity(nt);
        self.textureheight = Vec::with_capacity(nt);

        let empty: Vec<u8> = Vec::new();
        let mut maptex: &[u8] = &maptex1;
        let mut maxoff = maxoff1;
        let mut directory: i64 = 4;
        for i in 0..numtextures.max(0) {
            if i == numtextures1 {
                maptex = maptex2.as_deref().unwrap_or(&empty);
                maxoff = maxoff2;
                directory = 4;
            }
            let offset = i32_at(maptex, directory);
            directory += 4;
            if offset > maxoff {
                return Err(WadError("R_InitTextures: bad texture directory".into()));
            }
            let mt = i64::from(offset);
            let mut name = [0u8; 8];
            for (k, b) in name.iter_mut().enumerate() {
                *b = byte_at(maptex, mt + k as i64);
            }
            let width = i16_at(maptex, mt + 12);
            let height = i16_at(maptex, mt + 14);
            let patchcount = i16_at(maptex, mt + 20);
            let mut patches = Vec::with_capacity(patchcount.max(0) as usize);
            for j in 0..i64::from(patchcount.max(0)) {
                let mp = mt + 22 + j * 10;
                let originx = i16_at(maptex, mp);
                let originy = i16_at(maptex, mp + 2);
                let pidx = i16_at(maptex, mp + 4);
                let patch = if pidx >= 0 { patchlookup.get(pidx as usize).copied().unwrap_or(0) } else { 0 };
                if patch == -1 {
                    return Err(WadError(format!("R_InitTextures: Missing patch in texture {}", name8(&name))));
                }
                patches.push(TexPatch { originx, originy, patch });
            }
            let w = width.max(0) as usize;
            self.texturecolumnlump.push(vec![0; w]);
            self.texturecolumnofs.push(vec![0; w]);
            let mut j: i32 = 1;
            while j * 2 <= i32::from(width) {
                j <<= 1;
            }
            self.texturewidthmask.push(j - 1);
            self.textureheight.push(i32::from(height).wrapping_shl(16));
            self.textures.push(Texture { name, width, height, index: 0, patchcount, patches });
        }

        self.texturecomposite = vec![None; nt];
        self.texturecompositesize = vec![0; nt];
        for i in 0..nt {
            self.generate_lookup(wad, i)?;
        }
        self.texturetranslation = (0..=numtextures.max(0)).map(|i| if i < numtextures { i } else { 0 }).collect();
        self.generate_texture_hash_table();
        Ok(())
    }

    /// `R_GenerateLookup`.
    fn generate_lookup(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        self.texturecomposite[texnum] = None;
        self.texturecompositesize[texnum] = 0;
        let tex = &self.textures[texnum];
        let width = i32::from(tex.width);
        let height = i32::from(tex.height);
        let mut patchcount = vec![0u8; width.max(0) as usize];
        let patches = tex.patches.clone();
        for p in &patches {
            let realpatch = lump_bytes(wad, p.patch)?;
            let x1 = i32::from(p.originx);
            let mut x2 = x1 + i32::from(i16_at(&realpatch, 0));
            let mut x = x1.max(0);
            if x2 > width {
                x2 = width;
            }
            while x < x2 {
                let xu = x as usize;
                patchcount[xu] = patchcount[xu].wrapping_add(1);
                self.texturecolumnlump[texnum][xu] = p.patch as i16;
                let co = i32_at(&realpatch, 8 + 4 * i64::from(x - x1));
                self.texturecolumnofs[texnum][xu] = co.wrapping_add(3) as u16;
                x += 1;
            }
        }
        for x in 0..width.max(0) as usize {
            if patchcount[x] == 0 {
                // The original prints a warning and gives up on the texture.
                return Ok(());
            }
            if patchcount[x] > 1 {
                self.texturecolumnlump[texnum][x] = -1;
                self.texturecolumnofs[texnum][x] = self.texturecompositesize[texnum] as u16;
                if self.texturecompositesize[texnum] > 0x10000 - height {
                    return Err(WadError(format!("R_GenerateLookup: texture {texnum} is >64k")));
                }
                self.texturecompositesize[texnum] += height;
            }
        }
        Ok(())
    }

    /// `R_GenerateComposite`.
    fn generate_composite(&mut self, wad: &mut Wad, texnum: usize) -> Result<(), WadError> {
        let size = self.texturecompositesize[texnum].max(0) as usize;
        // Zone memory starts zeroed and is followed by the zero pad.
        let mut block = vec![0u8; size + ZONE_PAD];
        let tex = &self.textures[texnum];
        let width = i32::from(tex.width);
        let height = i32::from(tex.height);
        let patches = tex.patches.clone();
        for p in &patches {
            let realpatch = lump_bytes(wad, p.patch)?;
            let x1 = i32::from(p.originx);
            let mut x2 = x1 + i32::from(i16_at(&realpatch, 0));
            let mut x = x1.max(0);
            if x2 > width {
                x2 = width;
            }
            while x < x2 {
                let xu = x as usize;
                if self.texturecolumnlump[texnum][xu] < 0 {
                    let col = i64::from(i32_at(&realpatch, 8 + 4 * i64::from(x - x1)));
                    let base = i64::from(self.texturecolumnofs[texnum][xu]);
                    draw_column_in_cache(&realpatch, col, &mut block, base, i32::from(p.originy), height);
                }
                x += 1;
            }
        }
        block.truncate(size);
        self.texturecomposite[texnum] = Some(block);
        Ok(())
    }

    /// `R_GetColumn`, for its side effect: builds the composite when the
    /// column has no single patch. Returns the column's lump (> 0) or -1
    /// when it reads from the composite, with the offset.
    pub fn get_column(&mut self, wad: &mut Wad, tex: usize, col: i32) -> Result<(i32, i32), WadError> {
        let col = (col & self.texturewidthmask[tex]) as usize;
        let lump = i32::from(self.texturecolumnlump[tex][col]);
        let ofs = i32::from(self.texturecolumnofs[tex][col]);
        if lump > 0 {
            wad.cache_lump_num(lump)?;
            return Ok((lump, ofs));
        }
        if self.texturecomposite[tex].is_none() {
            self.generate_composite(wad, tex)?;
        }
        Ok((-1, ofs))
    }

    /// `GenerateTextureHashTable`: chains keep list order, so the first of
    /// two textures with the same name wins.
    fn generate_texture_hash_table(&mut self) {
        let n = self.textures.len();
        self.hashtable = vec![Vec::new(); n];
        for i in 0..n {
            self.textures[i].index = i as i32;
            let key = (lump_name_hash(&self.textures[i].name) % n as u32) as usize;
            self.hashtable[key].push(i);
        }
    }

    /// `R_CheckTextureNumForName`.
    pub fn check_texture_num_for_name(&self, name: &[u8]) -> i32 {
        if name.first() == Some(&b'-') {
            return 0;
        }
        let n = self.textures.len();
        if n == 0 {
            // The original divides by zero here.
            return -1;
        }
        let key = (lump_name_hash(name) % n as u32) as usize;
        for &i in &self.hashtable[key] {
            if names_equal_n(&self.textures[i].name, name, 8) {
                return self.textures[i].index;
            }
        }
        -1
    }

    /// `R_InitFlats`.
    fn init_flats(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        self.firstflat = wad.get_num_for_name(b"F_START")? + 1;
        self.lastflat = wad.get_num_for_name(b"F_END")? - 1;
        self.numflats = self.lastflat - self.firstflat + 1;
        self.flattranslation = (0..=self.numflats.max(0)).map(|i| if i < self.numflats { i } else { 0 }).collect();
        Ok(())
    }

    /// `R_FlatNumForName`.
    pub fn flat_num_for_name(&self, wad: &Wad, name: &[u8]) -> Result<i32, WadError> {
        let i = wad.check_num_for_name(name);
        if i == -1 {
            let n = &name[..name.len().min(8)];
            return Err(WadError(format!("R_FlatNumForName: {} not found", String::from_utf8_lossy(n))));
        }
        Ok(i - self.firstflat)
    }

    /// `R_InitSpriteLumps`.
    fn init_sprite_lumps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        self.firstspritelump = wad.get_num_for_name(b"S_START")? + 1;
        self.lastspritelump = wad.get_num_for_name(b"S_END")? - 1;
        self.numspritelumps = self.lastspritelump - self.firstspritelump + 1;
        let n = self.numspritelumps.max(0) as usize;
        self.spritewidth = Vec::with_capacity(n);
        self.spriteoffset = Vec::with_capacity(n);
        self.spritetopoffset = Vec::with_capacity(n);
        for i in 0..self.numspritelumps.max(0) {
            let p = wad.cache_lump_num(self.firstspritelump + i)?;
            self.spritewidth.push(i32::from(i16_at(p, 0)).wrapping_shl(16));
            self.spriteoffset.push(i32::from(i16_at(p, 4)).wrapping_shl(16));
            self.spritetopoffset.push(i32::from(i16_at(p, 6)).wrapping_shl(16));
        }
        Ok(())
    }

    /// `R_InitColormaps`.
    fn init_colormaps(&mut self, wad: &mut Wad) -> Result<(), WadError> {
        let lump = wad.get_num_for_name(b"COLORMAP")?;
        let mut c = lump_bytes(wad, lump)?;
        c.resize(c.len() + ZONE_PAD, 0);
        self.colormaps = c;
        Ok(())
    }

    /// `R_InitSpriteDefs` (what `R_InitSprites` does that the trace sees).
    fn init_sprite_defs(&mut self, wad: &Wad, namelist: &[&[u8]]) -> Result<(), WadError> {
        self.sprites = Vec::with_capacity(namelist.len());
        let start = self.firstspritelump - 1;
        let end = self.lastspritelump + 1;
        for &spritename in namelist {
            let mut sprtemp = [SpriteFrame::UNSET; 29];
            let mut maxframe: i32 = -1;
            let sname = String::from_utf8_lossy(spritename).into_owned();
            for l in (start + 1)..end {
                let li = &wad.lumps[l as usize];
                if !names_equal_n(&li.name, spritename, 4) {
                    continue;
                }
                let nm = li.name;
                // `char` is signed on the reference's targets.
                let frame = i32::from(nm[4] as i8) - i32::from(b'A');
                let rotation = i32::from(nm[5] as i8) - i32::from(b'0');
                self.install_sprite_lump(&mut sprtemp, &mut maxframe, &sname, l, frame, rotation, false)?;
                if nm[6] != 0 {
                    let frame = i32::from(nm[6] as i8) - i32::from(b'A');
                    let rotation = i32::from(nm[7] as i8) - i32::from(b'0');
                    self.install_sprite_lump(&mut sprtemp, &mut maxframe, &sname, l, frame, rotation, true)?;
                }
            }
            if maxframe == -1 {
                self.sprites.push(SpriteDef::default());
                continue;
            }
            maxframe += 1;
            for (frame, f) in sprtemp.iter().enumerate().take(maxframe as usize) {
                let fc = char::from(b'A'.wrapping_add(frame as u8));
                match f.rotate {
                    -1 => {
                        return Err(WadError(format!("R_InitSprites: No patches found for {sname} frame {fc}")));
                    }
                    1 => {
                        if f.lump.contains(&-1) {
                            return Err(WadError(format!(
                                "R_InitSprites: Sprite {sname} frame {fc} is missing rotations"
                            )));
                        }
                    }
                    _ => {}
                }
            }
            self.sprites.push(SpriteDef { frames: sprtemp[..maxframe as usize].to_vec() });
        }
        Ok(())
    }

    /// `R_InstallSpriteLump`.
    #[allow(clippy::too_many_arguments)]
    fn install_sprite_lump(
        &self,
        sprtemp: &mut [SpriteFrame; 29],
        maxframe: &mut i32,
        spritename: &str,
        lump: i32,
        frame: i32,
        rotation: i32,
        flipped: bool,
    ) -> Result<(), WadError> {
        // Both are `unsigned` parameters in the original.
        let (frame, rotation) = (frame as u32, rotation as u32);
        if frame >= 29 || rotation > 8 {
            return Err(WadError(format!("R_InstallSpriteLump: Bad frame characters in lump {lump}")));
        }
        if frame as i32 > *maxframe {
            *maxframe = frame as i32;
        }
        let fc = char::from(b'A' + frame as u8);
        let f = &mut sprtemp[frame as usize];
        let rel = (lump - self.firstspritelump) as i16;
        if rotation == 0 {
            if f.rotate == 0 {
                return Err(WadError(format!("R_InitSprites: Sprite {spritename} frame {fc} has multip rot=0 lump")));
            }
            if f.rotate == 1 {
                return Err(WadError(format!(
                    "R_InitSprites: Sprite {spritename} frame {fc} has rotations and a rot=0 lump"
                )));
            }
            f.rotate = 0;
            f.lump = [rel; 8];
            f.flip = [u8::from(flipped); 8];
            return Ok(());
        }
        if f.rotate == 0 {
            return Err(WadError(format!(
                "R_InitSprites: Sprite {spritename} frame {fc} has rotations and a rot=0 lump"
            )));
        }
        f.rotate = 1;
        let r = (rotation - 1) as usize;
        if f.lump[r] != -1 {
            let rc = char::from(b'1' + r as u8);
            return Err(WadError(format!(
                "R_InitSprites: Sprite {spritename} : {fc} : {rc} has two lumps mapped to it"
            )));
        }
        f.lump[r] = rel;
        f.flip[r] = u8::from(flipped);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_in_cache_clips() {
        // One post: topdelta 2, length 3, pad, bytes 7 8 9, pad, end.
        let patch = [2u8, 3, 0, 7, 8, 9, 0, 0xff];
        let mut cache = [0u8; 4];
        draw_column_in_cache(&patch, 0, &mut cache, 0, 0, 4);
        assert_eq!(cache, [0, 0, 7, 8]);
        let mut cache = [0u8; 4];
        draw_column_in_cache(&patch, 0, &mut cache, 0, -3, 4);
        // Clipped at the top, the original still copies from the post's first byte.
        assert_eq!(cache, [7, 8, 0, 0]);
    }

    #[test]
    fn sprite_frame_rules() {
        let r = RData { firstspritelump: 10, ..RData::default() };
        let mut t = [SpriteFrame::UNSET; 29];
        let mut mf = -1;
        r.install_sprite_lump(&mut t, &mut mf, "TROO", 12, 1, 0, false).unwrap();
        assert_eq!(mf, 1);
        assert_eq!(t[1].rotate, 0);
        assert_eq!(t[1].lump, [2; 8]);
        assert!(r.install_sprite_lump(&mut t, &mut mf, "TROO", 13, 1, 0, false).is_err());
        assert!(r.install_sprite_lump(&mut t, &mut mf, "TROO", 13, 1, 3, false).is_err());
        r.install_sprite_lump(&mut t, &mut mf, "TROO", 14, 0, 3, true).unwrap();
        assert_eq!((t[0].rotate, t[0].lump[2], t[0].flip[2]), (1, 4, 1));
        assert!(r.install_sprite_lump(&mut t, &mut mf, "TROO", 15, 0, 3, false).is_err());
        assert!(r.install_sprite_lump(&mut t, &mut mf, "TROO", 15, 0, 9, false).is_err());
        assert!(r.install_sprite_lump(&mut t, &mut mf, "TROO", 15, -1, 1, false).is_err());
    }
}
