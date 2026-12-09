//! `texture` mode: `op_texture` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::info::SPRNAMES;
use doomrs::rdata::RData;
use doomrs::trace::Fnv64;
use doomrs::wad::Wad;

use crate::script::{strtol0, Scan, Script};
use crate::wadmode::Stop;

/// `n` bytes from the start of `d`, zeros past its end (zone padding).
fn padded(d: &[u8], n: usize) -> Vec<u8> {
    let mut v = d[..d.len().min(n)].to_vec();
    v.resize(n, 0);
    v
}

/// Writes the mode's lines to `out`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), Stop> {
    // data_init: Z_Init, W_AddFile, W_GenerateHashTable.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Die("cannot open iwad"));
    }
    wad.generate_hash_table();
    let names: Vec<&[u8]> = SPRNAMES.iter().map(|n| &n[..]).collect();
    let mut rd = RData::init(&mut wad, &names)?;

    for line in &sc.ops {
        // sscanf(line, "%31s %63s", op, a); `a` starts zeroed.
        let mut s = Scan::new(line);
        let Some(op) = s.tok(31) else { continue };
        let a = s.tok(63).unwrap_or_default();
        match &op[..] {
            b"counts" => {
                let _ = writeln!(
                    out,
                    "textures {} flats {} first {} spritelumps {} sprites {}",
                    rd.textures.len(),
                    rd.numflats,
                    rd.firstflat,
                    rd.numspritelumps,
                    rd.sprites.len()
                );
            }
            b"texture" => {
                let t = rd.check_texture_num_for_name(&a);
                if t < 0 {
                    out.extend_from_slice(&a);
                    out.extend_from_slice(b" -1\n");
                    continue;
                }
                let t = t as usize;
                let width = i32::from(rd.textures[t].width).max(0) as usize;
                let mut h = Fnv64::new();
                for c in 0..width {
                    let lump = i32::from(rd.texturecolumnlump[t][c]);
                    let ofs = i32::from(rd.texturecolumnofs[t][c]);
                    h.update(&lump.to_le_bytes());
                    h.update(&ofs.to_le_bytes());
                }
                let size = rd.texturecompositesize[t];
                if size > 0 {
                    // R_GetColumn builds the composite when it reads a
                    // column that has no single patch (lump -1).
                    let mut c = 0;
                    while c < width && rd.texturecomposite[t].is_none() {
                        if rd.texturecolumnlump[t][c] == -1 {
                            rd.get_column(&mut wad, t, c as i32)?;
                        }
                        c += 1;
                    }
                    match &rd.texturecomposite[t] {
                        Some(block) => h.update(&padded(block, size as usize)),
                        None => return Err(Stop::Die("composite was not built")),
                    }
                }
                let tx = &rd.textures[t];
                out.extend_from_slice(&a);
                let _ = writeln!(
                    out,
                    " {} {} {} {} {} {} {:016x}",
                    t, tx.width, tx.height, tx.patchcount, rd.texturewidthmask[t], size, h.0
                );
            }
            b"flat" => {
                let f = if wad.check_num_for_name(&a) < 0 { -1 } else { rd.flat_num_for_name(&wad, &a)? };
                out.extend_from_slice(&a);
                if f < 0 {
                    out.extend_from_slice(b" -1\n");
                } else {
                    let d = wad.cache_lump_num(rd.firstflat + f)?;
                    let _ = writeln!(out, " {} {:016x}", f, Fnv64::hash(&padded(d, 4096)));
                }
            }
            b"colormaps" => {
                let _ = writeln!(out, "colormaps {:016x}", Fnv64::hash(&padded(&rd.colormaps, 34 * 256)));
            }
            b"spritelump" => {
                let k = strtol0(&a) as i32;
                if k < 0 || k >= rd.numspritelumps {
                    return Err(Stop::Die("spritelump out of range"));
                }
                let k = k as usize;
                let _ = writeln!(
                    out,
                    "spritelump {} {} {} {}",
                    k, rd.spritewidth[k], rd.spriteoffset[k], rd.spritetopoffset[k]
                );
            }
            b"sprite" => {
                let k = strtol0(&a) as i32;
                if k < 0 || k as usize >= rd.sprites.len() {
                    return Err(Stop::Die("sprite out of range"));
                }
                let sp = &rd.sprites[k as usize];
                let _ = write!(out, "sprite {} {}", k, sp.frames.len());
                for f in &sp.frames {
                    let _ = write!(out, " [{}", f.rotate);
                    for r in 0..8 {
                        let _ = write!(out, " {}/{}", f.lump[r], f.flip[r]);
                    }
                    out.push(b']');
                }
                out.push(b'\n');
            }
            _ => return Err(Stop::Die("unknown texture op")),
        }
    }
    Ok(())
}
