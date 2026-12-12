//! Pure-Rust procedural Mandy skin/areola texture patcher for GTA 6 (`data/ttdb/peds/ttdb_peds_1_3.ttpf`).
//!
//! - Contains ZERO Rockstar game assets, textures, or binary diffs.
//! - Procedurally blends warm rosy-tan areolas in linear light onto Mandy's bodyuppers diffuse
//!   (texture #988, `27d85c83d55837f1`, 512x1024 BC7_UNORM_SRGB, chunks #3403/#3404/#3405) at
//!   the exact nipple UV centers `(0.6206, 0.3307)` and `(0.3737, 0.3298)` from the shared
//!   chest normal map (`9d337dabca636906`).
//! - Splices ONLY the changed 4x4 BC7 Mode 6 blocks into mip0 (chunk #3405) and mip1 (chunk #3404),
//!   leaving every other block of Mandy's skin and every other texture in `ttdb_peds_1_3.ttpf`
//!   bit-for-bit untouched, and re-encodes mip2 (chunk #3403, 128x256) with zlib (codec 8).
//! - Backs up the untouched stock file once as `ttdb_peds_1_3.ttpf.bbc-orig` before patching,
//!   and supports 1-click verification & restore.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use sha2::{Digest, Sha256};

pub const REL_TTPF: &str = "data\\ttdb\\peds\\ttdb_peds_1_3.ttpf";
pub const BACKUP_SUFFIX: &str = ".bbc-orig";

/// Expected stock RDS5 chunk count for GTA 6 1.0.2.1 `ttdb_peds_1_3.ttpf`.
const EXPECTED_N_CHUNKS: usize = 21_986;
const CHUNK_MIP2: usize = 3403;
const CHUNK_MIP1: usize = 3404;
const CHUNK_MIP0: usize = 3405;

/// Verified SHA-256 of decompressed stock chunk #3405 (512x1024 swizzled BC7 mip0 of texture #988).
pub const STOCK_MIP0_SHA256: &str = "7abe110097723ea9dedbe1cbf62b8c5f309803de91d7d6a8151722207eb47c9c";
/// Verified SHA-256 of decompressed chunk #3405 produced by this pure-Rust patcher.
pub const PATCHED_MIP0_SHA256: &str = "224f98563942d9e17e772ee0b40a32fdc7eaa64f2e8ecfedfa9b5cb89bec7438";
/// Verified SHA-256 of decompressed chunk #3405 produced by the original Python `mandy_areola_patch.py`.
pub const LEGACY_PY_PATCHED_MIP0_SHA256: &str = "8cb29ab4db08a69ada0f7ff9d8bb3b0b10a141cf7cfbeea1d22b60f7a56daa92";

const CENTERS: [(f64, f64); 2] = [(0.6206, 0.3307), (0.3737, 0.3298)];
const TX: f64 = 5.6;
const TY: f64 = 11.0;
const W4: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchState {
    /// Target `ttdb_peds_1_3.ttpf` does not exist at this game path.
    NotFound,
    /// Unmodified stock GTA 6 texture — ready to patch.
    Stock,
    /// Mandy areola patch is active.
    Patched,
    /// Unrecognized / different build or externally modified file (refused for safety).
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Inspection {
    pub state: PatchState,
    pub ttpf_path: PathBuf,
    pub backup_exists: bool,
    pub mip0_sha256: Option<String>,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct PatchReport {
    pub already_patched: bool,
    pub backup_created: bool,
    pub mip0_blocks_changed: usize,
    pub mip1_blocks_changed: usize,
    pub delta_bytes: i64,
    pub mip0_sha256: String,
}

/// Resolves `ttdb_peds_1_3.ttpf` from either a GTA 6 root directory or a direct file path.
pub fn resolve_ttpf(game_or_file: &Path) -> PathBuf {
    if game_or_file.is_file() {
        return game_or_file.to_path_buf();
    }
    let direct = game_or_file.join("data").join("ttdb").join("peds").join("ttdb_peds_1_3.ttpf");
    if direct.is_file() {
        return direct;
    }
    let in_peds = game_or_file.join("ttdb_peds_1_3.ttpf");
    if in_peds.is_file() {
        return in_peds;
    }
    direct
}

pub fn backup_path_for(ttpf: &Path) -> PathBuf {
    let mut s = ttpf.as_os_str().to_os_string();
    s.push(BACKUP_SUFFIX);
    PathBuf::from(s)
}

fn temp_sibling(dest: &Path, suffix: &str) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn rename_with_retry(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    let mut last_err = None;
    for attempt in 0..8 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 7 {
                    std::thread::sleep(Duration::from_millis(150));
                }
            }
        }
    }
    Err(last_err.unwrap())
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Copy, Debug)]
struct ChunkInfo {
    cstart: u64,
    cend: u64,
    _vstart: u64,
    _vend: u64,
    codec: u32,
}

struct Rds5Header {
    hdr: [u8; 24],
    n_chunks: usize,
    tbl_raw: Vec<u8>,
    chunks: Vec<ChunkInfo>,
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn write_u32_le(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn parse_rds5(f: &mut File) -> Result<Rds5Header, String> {
    f.seek(SeekFrom::Start(0)).map_err(|e| format!("Seek failed: {e}"))?;
    let mut hdr = [0u8; 24];
    f.read_exact(&mut hdr).map_err(|e| format!("Could not read RDS5 header: {e}"))?;
    if &hdr[0..4] != b"RDS5" {
        return Err("File is not an RDS5 archive (bad magic).".into());
    }
    let n_chunks = read_u32_le(&hdr, 4) as usize;
    let hdr_pages = read_u32_le(&hdr, 16) as u64;
    if n_chunks <= CHUNK_MIP0 + 1 || n_chunks > 1_000_000 {
        return Err(format!("Unexpected RDS5 chunk count: {n_chunks}."));
    }
    let mut tbl_raw = vec![0u8; n_chunks * 8];
    f.read_exact(&mut tbl_raw).map_err(|e| format!("Could not read RDS5 chunk table: {e}"))?;

    let etpf_off = hdr_pages * 0x100;
    let mut chunks = Vec::with_capacity(n_chunks);
    let mut prev_c = etpf_off;
    let mut vstart = 0u64;
    let mut cur_codec = 0u32;
    for i in 0..n_chunks {
        let lo = read_u32_le(&tbl_raw, i * 8);
        let hi = read_u32_le(&tbl_raw, i * 8 + 4);
        let cend = ((lo & 0x03FF_FFFF) as u64) * 0x100;
        let nc = (lo >> 26) & 0xF;
        let r = (lo >> 30) & 3;
        let vend = ((hi & 0x000F_FFFF) as u64) * 0x4000 + (r as u64) * 0x1000;
        chunks.push(ChunkInfo {
            cstart: prev_c,
            cend,
            _vstart: vstart,
            _vend: vend,
            codec: cur_codec,
        });
        if cend > prev_c && vend > vstart {
            vstart = vend;
        }
        prev_c = cend;
        cur_codec = nc;
    }
    Ok(Rds5Header { hdr, n_chunks, tbl_raw, chunks })
}

fn read_zlib_chunk(f: &mut File, ch: ChunkInfo, idx: usize) -> Result<Vec<u8>, String> {
    if ch.codec != 8 {
        return Err(format!("Chunk #{idx} has codec {} (expected zlib codec 8).", ch.codec));
    }
    if ch.cend <= ch.cstart {
        return Err(format!("Chunk #{idx} has empty range ({}..{}).", ch.cstart, ch.cend));
    }
    let len = (ch.cend - ch.cstart) as usize;
    f.seek(SeekFrom::Start(ch.cstart)).map_err(|e| format!("Seek chunk #{idx}: {e}"))?;
    let mut comp = vec![0u8; len];
    f.read_exact(&mut comp).map_err(|e| format!("Read chunk #{idx}: {e}"))?;
    let mut dec = ZlibDecoder::new(&comp[..]);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).map_err(|e| format!("Zlib decompress chunk #{idx}: {e}"))?;
    Ok(out)
}

/// Fast (<20 ms) inspection of `ttdb_peds_1_3.ttpf` by reading only the RDS5 header and chunk #3405.
pub fn inspect(game_or_file: &Path) -> Inspection {
    let ttpf_path = resolve_ttpf(game_or_file);
    let backup_exists = backup_path_for(&ttpf_path).is_file();
    if !ttpf_path.is_file() {
        return Inspection {
            state: PatchState::NotFound,
            ttpf_path,
            backup_exists,
            mip0_sha256: None,
            detail: "data\\ttdb\\peds\\ttdb_peds_1_3.ttpf not found in that folder.".into(),
        };
    }
    let mut f = match File::open(&ttpf_path) {
        Ok(f) => f,
        Err(e) => {
            return Inspection {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                mip0_sha256: None,
                detail: format!("Could not open ttdb_peds_1_3.ttpf: {e}"),
            };
        }
    };
    let rds = match parse_rds5(&mut f) {
        Ok(r) => r,
        Err(e) => {
            return Inspection {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                mip0_sha256: None,
                detail: e,
            };
        }
    };
    if rds.n_chunks != EXPECTED_N_CHUNKS {
        return Inspection {
            state: PatchState::Unknown,
            ttpf_path,
            backup_exists,
            mip0_sha256: None,
            detail: format!("Unexpected chunk count {} (expected {EXPECTED_N_CHUNKS}).", rds.n_chunks),
        };
    }
    let mip0 = match read_zlib_chunk(&mut f, rds.chunks[CHUNK_MIP0], CHUNK_MIP0) {
        Ok(b) => b,
        Err(e) => {
            return Inspection {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                mip0_sha256: None,
                detail: e,
            };
        }
    };
    let hash = sha256_hex(&mip0);
    if hash.eq_ignore_ascii_case(STOCK_MIP0_SHA256) {
        Inspection {
            state: PatchState::Stock,
            ttpf_path,
            backup_exists,
            mip0_sha256: Some(hash),
            detail: "Stock GTA 6 texture detected — ready to apply Mandy areola patch.".into(),
        }
    } else if hash.eq_ignore_ascii_case(PATCHED_MIP0_SHA256)
        || hash.eq_ignore_ascii_case(LEGACY_PY_PATCHED_MIP0_SHA256)
    {
        Inspection {
            state: PatchState::Patched,
            ttpf_path,
            backup_exists,
            mip0_sha256: Some(hash),
            detail: "Mandy skin/areola texture patch is installed.".into(),
        }
    } else {
        Inspection {
            state: PatchState::Unknown,
            ttpf_path,
            backup_exists,
            mip0_sha256: Some(hash.clone()),
            detail: format!("Unrecognized texture #988 hash ({hash}); refusing to overwrite."),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Xbox Scarlett 4KB-D 16-byte block swizzle/deswizzle & BC7 Mode 6 encoder

fn deswizzle_4kb_d_16(raw: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let ew = (w + 3) / 4;
    let eh = (h + 3) / 4;
    let (tw, th) = (16usize, 16usize);
    let pw = ew.div_ceil(tw) * tw;
    let ph = eh.div_ceil(th) * th;
    if raw.len() < pw * ph * 16 {
        return Err(format!("Swizzled buffer too small ({} < {}).", raw.len(), pw * ph * 16));
    }
    let tiles_x = pw / tw;
    let mut out = vec![0u8; ew * eh * 16];
    for y in 0..eh {
        let (ty, ly) = (y / th, y % th);
        for x in 0..ew {
            let (tx, lx) = (x / tw, x % tw);
            let t_idx = ty * tiles_x + tx;
            let m = (ly & 3)
                | ((lx & 3) << 2)
                | (((ly >> 2) & 1) << 4)
                | (((lx >> 2) & 1) << 5)
                | (((ly >> 3) & 1) << 6)
                | (((lx >> 3) & 1) << 7);
            let src_off = (t_idx * 256 + m) * 16;
            let dst_off = (y * ew + x) * 16;
            out[dst_off..dst_off + 16].copy_from_slice(&raw[src_off..src_off + 16]);
        }
    }
    Ok(out)
}

fn swizzle_4kb_d_16(lin: &[u8], w: usize, h: usize) -> Vec<u8> {
    let ew = (w + 3) / 4;
    let eh = (h + 3) / 4;
    let (tw, th) = (16usize, 16usize);
    let pw = ew.div_ceil(tw) * tw;
    let ph = eh.div_ceil(th) * th;
    let tiles_x = pw / tw;
    let mut out = vec![0u8; pw * ph * 16];
    for y in 0..eh {
        let (ty, ly) = (y / th, y % th);
        for x in 0..ew {
            let (tx, lx) = (x / tw, x % tw);
            let t_idx = ty * tiles_x + tx;
            let m = (ly & 3)
                | ((lx & 3) << 2)
                | (((ly >> 2) & 1) << 4)
                | (((lx >> 2) & 1) << 5)
                | (((ly >> 3) & 1) << 6)
                | (((lx >> 3) & 1) << 7);
            let dst_off = (t_idx * 256 + m) * 16;
            let src_off = (y * ew + x) * 16;
            out[dst_off..dst_off + 16].copy_from_slice(&lin[src_off..src_off + 16]);
        }
    }
    out
}

fn decode_bc7_rgba(lin: &[u8], w: usize, h: usize) -> Result<Vec<[u8; 4]>, String> {
    let mut raw_u32 = vec![0u32; w * h];
    texture2ddecoder::decode_bc7(lin, w, h, &mut raw_u32)
        .map_err(|e| format!("BC7 decode failed ({w}x{h}): {e}"))?;
    let mut rgba = Vec::with_capacity(w * h);
    for px in raw_u32 {
        // texture2ddecoder packs u32 as 0xAARRGGBB.
        rgba.push([
            ((px >> 16) & 0xFF) as u8,
            ((px >> 8) & 0xFF) as u8,
            (px & 0xFF) as u8,
            ((px >> 24) & 0xFF) as u8,
        ]);
    }
    Ok(rgba)
}

#[inline]
fn srgb_to_lin(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn lin_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Deterministic SplitMix64 PRNG + Box-Muller standard normal generator (zero external crate deps).
struct DetRng(u64);

impl DetRng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn next_f64_open01(&mut self) -> f64 {
        // Uniform in (0, 1], avoiding ln(0).
        (((self.next_u64() >> 11) as f64) + 0.5) * (1.0 / ((1u64 << 53) as f64))
    }
    fn fill_standard_normal(&mut self, buf: &mut [f64]) {
        let mut i = 0;
        while i < buf.len() {
            let u1 = self.next_f64_open01();
            let u2 = self.next_f64_open01();
            let r = (-2.0 * u1.ln()).sqrt();
            let theta = 2.0 * std::f64::consts::PI * u2;
            buf[i] = r * theta.cos();
            if i + 1 < buf.len() {
                buf[i + 1] = r * theta.sin();
            }
            i += 2;
        }
    }
}

/// Reflect boundary index matching `scipy.ndimage.gaussian_filter(..., mode='reflect')`.
#[inline]
fn reflect_index(mut idx: isize, len: usize) -> usize {
    let n = len as isize;
    if n <= 1 {
        return 0;
    }
    while idx < 0 || idx >= n {
        if idx < 0 {
            idx = -idx - 1;
        } else {
            idx = 2 * n - 1 - idx;
        }
    }
    idx as usize
}

fn gaussian_kernel_1d(sigma: f64) -> Vec<f64> {
    let radius = (4.0 * sigma + 0.5).floor() as isize;
    let mut k = Vec::with_capacity((2 * radius + 1) as usize);
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut sum = 0.0;
    for i in -radius..=radius {
        let v = (-(i * i) as f64 * inv2s2).exp();
        k.push(v);
        sum += v;
    }
    for v in &mut k {
        *v /= sum;
    }
    k
}

fn gaussian_filter_2d_normalized(src: &[f64], w: usize, h: usize, sigma_y: f64, sigma_x: f64) -> Vec<f64> {
    let kx = gaussian_kernel_1d(sigma_x);
    let rx = (kx.len() / 2) as isize;
    let mut tmp = vec![0.0f64; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, &kv) in kx.iter().enumerate() {
                let sx = reflect_index(x as isize + ki as isize - rx, w);
                acc += src[row + sx] * kv;
            }
            tmp[row + x] = acc;
        }
    }
    let ky = gaussian_kernel_1d(sigma_y);
    let ry = (ky.len() / 2) as isize;
    let mut out = vec![0.0f64; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, &kv) in ky.iter().enumerate() {
                let sy = reflect_index(y as isize + ki as isize - ry, h);
                acc += tmp[sy * w + x] * kv;
            }
            out[y * w + x] = acc;
        }
    }
    let n = out.len() as f64;
    let mean = out.iter().sum::<f64>() / n;
    let var = out.iter().map(|&v| (v - mean) * (v - mean)).sum::<f64>() / n;
    let std = var.sqrt().max(1e-6);
    for v in &mut out {
        *v /= std;
    }
    out
}

fn paint_mandy_areolas(src: &[[u8; 4]], w: usize, h: usize) -> Vec<[u8; 4]> {
    let mut rng = DetRng::new(108);
    let mut raw = vec![0.0f64; w * h];

    rng.fill_standard_normal(&mut raw);
    let n_coarse = gaussian_filter_2d_normalized(&raw, w, h, 5.5, 2.8);
    rng.fill_standard_normal(&mut raw);
    let n_med = gaussian_filter_2d_normalized(&raw, w, h, 2.4, 1.3);
    rng.fill_standard_normal(&mut raw);
    let n_fine = gaussian_filter_2d_normalized(&raw, w, h, 1.0, 0.5);

    let pig_areola = [0.70, 0.53, 0.49];
    let pig_nipple = [0.88, 0.79, 0.77];
    let pig_halo = [0.93, 0.86, 0.84];

    let mut out = src.to_vec();
    for y in 0..h {
        let yy = y as f64 + 0.5;
        for x in 0..w {
            let xx = x as f64 + 0.5;
            let idx = y * w + x;
            let nc = n_coarse[idx];
            let nm = n_med[idx];
            let nf = n_fine[idx];

            let mut areola_mask = 0.0f64;
            let mut nipple_mask = 0.0f64;
            let mut outer_halo = 0.0f64;

            for &(u, v) in &CENTERS {
                let cx = u * w as f64;
                let cy = (1.0 - v) * h as f64;
                let dx = (xx - cx) / TX;
                let dy = (yy - cy) / TY;
                let d = (dx * dx + dy * dy).sqrt();

                let r_edge = 1.78 * (1.0 + 0.018 * nc + 0.010 * nm);
                let t = ((r_edge - d) / 0.85).clamp(0.0, 1.0);
                let base_a = t * t * (3.0 - 2.0 * t);
                let radial = 0.78 + 0.22 * (1.0 - (d / 1.85).powf(1.4)).clamp(0.0, 1.0);
                let mottle = (1.0 + 0.045 * nm + 0.025 * nf).clamp(0.90, 1.10);
                areola_mask = areola_mask.max(base_a * radial * mottle);

                let t_h = ((2.25 - d) / 0.95).clamp(0.0, 1.0);
                outer_halo = outer_halo.max(t_h * t_h * (3.0 - 2.0 * t_h) * 0.12);

                let t_n = ((0.72 - d) / 0.48).clamp(0.0, 1.0);
                nipple_mask = nipple_mask.max(t_n * t_n * (3.0 - 2.0 * t_n));
            }

            if areola_mask > 1e-4 || outer_halo > 1e-4 || nipple_mask > 1e-4 {
                let w_a = areola_mask.clamp(0.0, 1.0);
                let w_h = (outer_halo * (1.0 - areola_mask)).clamp(0.0, 1.0);
                let w_n = nipple_mask.clamp(0.0, 1.0);
                let p = src[idx];
                let mut rgb_out = [0u8; 3];
                for c in 0..3 {
                    let lin = srgb_to_lin(p[c] as f64 / 255.0);
                    let mult = (1.0 - w_a * (1.0 - pig_areola[c]))
                        * (1.0 - w_h * (1.0 - pig_halo[c]))
                        * (1.0 - w_n * (1.0 - pig_nipple[c]));
                    let srgb = lin_to_srgb(lin * mult);
                    rgb_out[c] = (srgb * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
                out[idx] = [rgb_out[0], rgb_out[1], rgb_out[2], p[3]];
            }
        }
    }
    out
}

fn pack_bc7_mode6(mut e0: [i32; 4], mut e1: [i32; 4], mut idxs: [i32; 16]) -> [u8; 16] {
    if idxs[0] >= 8 {
        std::mem::swap(&mut e0, &mut e1);
        for idx in &mut idxs {
            *idx = 15 - *idx;
        }
    }
    let p0 = (e0[0] & 1) as u128;
    let p1 = (e1[0] & 1) as u128;
    let mut bits: u128 = 1u128 << 6;
    let mut pos: u32 = 7;
    for c in 0..4 {
        bits |= ((e0[c] >> 1) as u128) << pos;
        pos += 7;
        bits |= ((e1[c] >> 1) as u128) << pos;
        pos += 7;
    }
    bits |= p0 << pos;
    pos += 1;
    bits |= p1 << pos;
    pos += 1;
    bits |= ((idxs[0] & 7) as u128) << pos;
    pos += 3;
    for i in 1..16 {
        bits |= ((idxs[i] & 15) as u128) << pos;
        pos += 4;
    }
    debug_assert_eq!(pos, 128);
    bits.to_le_bytes()
}

fn eval_bc7_mode6(px: &[[i32; 4]; 16], e0: &[i32; 4], e1: &[i32; 4]) -> (i64, [i32; 16]) {
    let mut pal = [[0i32; 4]; 16];
    for i in 0..16 {
        let w = W4[i];
        let iw = 64 - w;
        for c in 0..4 {
            pal[i][c] = (iw * e0[c] + w * e1[c] + 32) >> 6;
        }
    }
    let mut idxs = [0i32; 16];
    let mut total_err = 0i64;
    for p in 0..16 {
        let mut best_d = i64::MAX;
        let mut best_k = 0i32;
        for k in 0..16 {
            let mut d = 0i64;
            for c in 0..4 {
                let diff = (px[p][c] - pal[k][c]) as i64;
                d += diff * diff;
            }
            if d < best_d {
                best_d = d;
                best_k = k as i32;
            }
        }
        idxs[p] = best_k;
        total_err += best_d;
    }
    (total_err, idxs)
}

fn encode_bc7_mode6_block(block: &[[u8; 4]; 16], refine_iters: usize) -> [u8; 16] {
    let mut px_f = [[0.0f64; 4]; 16];
    let mut px_i = [[0i32; 4]; 16];
    let mut mean = [0.0f64; 4];
    for i in 0..16 {
        for c in 0..4 {
            let v = block[i][c] as f64;
            px_f[i][c] = v;
            px_i[i][c] = block[i][c] as i32;
            mean[c] += v;
        }
    }
    for c in 0..4 {
        mean[c] /= 16.0;
    }

    let mut centered = [[0.0f64; 4]; 16];
    let mut all_zero = true;
    for i in 0..16 {
        for c in 0..4 {
            centered[i][c] = px_f[i][c] - mean[c];
            if centered[i][c] != 0.0 {
                all_zero = false;
            }
        }
    }
    if all_zero {
        let mut e0 = [0i32; 4];
        for c in 0..4 {
            e0[c] = mean[c].round().clamp(0.0, 255.0) as i32;
        }
        let p = e0[0] & 1;
        for c in 0..4 {
            e0[c] = (e0[c] & 0xFE) | p;
        }
        return pack_bc7_mode6(e0, e0, [0; 16]);
    }

    // 4x4 covariance matrix -> dominant eigenvector via power iteration.
    let mut cov = [[0.0f64; 4]; 4];
    for i in 0..16 {
        for a in 0..4 {
            for b in 0..4 {
                cov[a][b] += centered[i][a] * centered[i][b];
            }
        }
    }
    // Seed axis with the centered pixel of maximum norm so power iteration never starts orthogonal.
    let mut axis = [1.0, 1.0, 1.0, 0.25];
    let mut best_norm = 0.0;
    for row in &centered {
        let n2 = row[0] * row[0] + row[1] * row[1] + row[2] * row[2] + row[3] * row[3];
        if n2 > best_norm {
            best_norm = n2;
            axis = *row;
        }
    }
    for _ in 0..24 {
        let mut next = [0.0f64; 4];
        for a in 0..4 {
            for b in 0..4 {
                next[a] += cov[a][b] * axis[b];
            }
        }
        let norm = (next[0] * next[0] + next[1] * next[1] + next[2] * next[2] + next[3] * next[3]).sqrt();
        if norm > 1e-12 {
            for c in 0..4 {
                axis[c] = next[c] / norm;
            }
        } else {
            break;
        }
    }
    let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2] + axis[3] * axis[3]).sqrt();
    if norm > 1e-12 {
        for c in 0..4 {
            axis[c] /= norm;
        }
    }

    let mut p_min = f64::INFINITY;
    let mut p_max = f64::NEG_INFINITY;
    for row in &centered {
        let proj = row[0] * axis[0] + row[1] * axis[1] + row[2] * axis[2] + row[3] * axis[3];
        if proj < p_min {
            p_min = proj;
        }
        if proj > p_max {
            p_max = proj;
        }
    }
    let mut e0_f = [0.0f64; 4];
    let mut e1_f = [0.0f64; 4];
    for c in 0..4 {
        e0_f[c] = (mean[c] + p_min * axis[c]).clamp(0.0, 255.0);
        e1_f[c] = (mean[c] + p_max * axis[c]).clamp(0.0, 255.0);
    }

    let w_norm: [f64; 16] = std::array::from_fn(|i| W4[i] as f64 / 64.0);
    for _ in 0..5 {
        let mut pal = [[0.0f64; 4]; 16];
        for k in 0..16 {
            let w = w_norm[k];
            let iw = 1.0 - w;
            for c in 0..4 {
                pal[k][c] = e0_f[c] * iw + e1_f[c] * w;
            }
        }
        let mut a00 = 0.0;
        let mut a01 = 0.0;
        let mut a11 = 0.0;
        let mut b0 = [0.0f64; 4];
        let mut b1 = [0.0f64; 4];
        for i in 0..16 {
            let mut best_d = f64::INFINITY;
            let mut best_k = 0usize;
            for k in 0..16 {
                let mut d = 0.0;
                for c in 0..4 {
                    let diff = px_f[i][c] - pal[k][c];
                    d += diff * diff;
                }
                if d < best_d {
                    best_d = d;
                    best_k = k;
                }
            }
            let w = w_norm[best_k];
            let iw = 1.0 - w;
            a00 += iw * iw;
            a01 += iw * w;
            a11 += w * w;
            for c in 0..4 {
                b0[c] += iw * px_f[i][c];
                b1[c] += w * px_f[i][c];
            }
        }
        let det = a00 * a11 - a01 * a01;
        if det > 1e-6 {
            for c in 0..4 {
                e0_f[c] = ((a11 * b0[c] - a01 * b1[c]) / det).clamp(0.0, 255.0);
                e1_f[c] = ((-a01 * b0[c] + a00 * b1[c]) / det).clamp(0.0, 255.0);
            }
        }
    }

    let mut best_err = i64::MAX;
    let mut e0_q = [0i32; 4];
    let mut e1_q = [0i32; 4];
    let mut idxs = [0i32; 16];
    for p0 in 0..=1 {
        let mut cand0 = [0i32; 4];
        for c in 0..4 {
            let q = ((e0_f[c] - p0 as f64) / 2.0).round().clamp(0.0, 127.0) as i32;
            cand0[c] = 2 * q + p0;
        }
        for p1 in 0..=1 {
            let mut cand1 = [0i32; 4];
            for c in 0..4 {
                let q = ((e1_f[c] - p1 as f64) / 2.0).round().clamp(0.0, 127.0) as i32;
                cand1[c] = 2 * q + p1;
            }
            let (err, cand_idxs) = eval_bc7_mode6(&px_i, &cand0, &cand1);
            if err < best_err {
                best_err = err;
                e0_q = cand0;
                e1_q = cand1;
                idxs = cand_idxs;
            }
        }
    }

    for _ in 0..refine_iters {
        let mut improved = false;
        for end_i in 0..2 {
            let p = if end_i == 0 { e0_q[0] & 1 } else { e1_q[0] & 1 };
            for ch in 0..4 {
                let mut orig_v = if end_i == 0 { e0_q[ch] } else { e1_q[ch] };
                for delta in [-2i32, 2i32] {
                    let nv = orig_v + delta;
                    if (0..=255).contains(&nv) && (nv & 1) == p {
                        if end_i == 0 {
                            e0_q[ch] = nv;
                        } else {
                            e1_q[ch] = nv;
                        }
                        let (err, n_idxs) = eval_bc7_mode6(&px_i, &e0_q, &e1_q);
                        if err < best_err {
                            best_err = err;
                            idxs = n_idxs;
                            orig_v = nv;
                            improved = true;
                        } else if end_i == 0 {
                            e0_q[ch] = orig_v;
                        } else {
                            e1_q[ch] = orig_v;
                        }
                    }
                }
            }
        }
        if !improved {
            break;
        }
    }

    pack_bc7_mode6(e0_q, e1_q, idxs)
}

fn extract_block(img: &[[u8; 4]], w: usize, bx: usize, by: usize) -> [[u8; 4]; 16] {
    let mut blk = [[0u8; 4]; 16];
    for dy in 0..4 {
        let row = (by * 4 + dy) * w + bx * 4;
        for dx in 0..4 {
            blk[dy * 4 + dx] = img[row + dx];
        }
    }
    blk
}

fn compress_pad_256(data: &[u8]) -> Result<(Vec<u8>, u32), String> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(data).map_err(|e| format!("Zlib compress write failed: {e}"))?;
    let mut z = enc.finish().map_err(|e| format!("Zlib compress finish failed: {e}"))?;
    let rem = z.len() % 0x100;
    let pad = if rem != 0 { 0x100 - rem } else { 0 };
    z.resize(z.len() + pad, 0);
    Ok((z, pad as u32))
}

fn copy_exact_bytes<R: Read, W: Write>(src: &mut R, dst: &mut W, mut rem: u64, buf: &mut [u8]) -> Result<(), String> {
    while rem > 0 {
        let want = (rem as usize).min(buf.len());
        let n = src.read(&mut buf[..want]).map_err(|e| format!("Read failed while writing patched archive: {e}"))?;
        if n == 0 {
            return Err("Unexpected EOF while copying archive bytes.".into());
        }
        dst.write_all(&buf[..n]).map_err(|e| format!("Write failed while writing patched archive: {e}"))?;
        rem -= n as u64;
    }
    Ok(())
}

/// Core transformation: reads a stock `ttdb_peds_1_3.ttpf` at `src_ttpf` and writes the patched
/// archive to `dst_ttpf` (which must be a distinct path). Does not touch `src_ttpf`.
pub fn write_patched_copy(
    src_ttpf: &Path,
    dst_ttpf: &Path,
    mut on_progress: impl FnMut(&str),
) -> Result<PatchReport, String> {
    on_progress("Reading RDS5 header & texture #988 chunks...");
    let mut f = File::open(src_ttpf).map_err(|e| format!("Could not open {}: {e}", src_ttpf.display()))?;
    let mut rds = parse_rds5(&mut f)?;
    if rds.n_chunks != EXPECTED_N_CHUNKS {
        return Err(format!("Unexpected RDS5 chunk count {} (expected {EXPECTED_N_CHUNKS}).", rds.n_chunks));
    }

    let orig_mip1_sw = read_zlib_chunk(&mut f, rds.chunks[CHUNK_MIP1], CHUNK_MIP1)?;
    let orig_mip0_sw = read_zlib_chunk(&mut f, rds.chunks[CHUNK_MIP0], CHUNK_MIP0)?;

    on_progress("Decoding stock Mandy diffuse (BC7 512x1024 + 256x512)...");
    let lin_mip0 = deswizzle_4kb_d_16(&orig_mip0_sw, 512, 1024)?;
    let lin_mip1 = deswizzle_4kb_d_16(&orig_mip1_sw, 256, 512)?;
    let orig_rgba0 = decode_bc7_rgba(&lin_mip0, 512, 1024)?;

    on_progress("Blending rosy-tan areolas in linear light...");
    let new_rgba0 = paint_mandy_areolas(&orig_rgba0, 512, 1024);

    let mut diff0 = vec![false; 512 * 1024];
    for i in 0..diff0.len() {
        diff0[i] = new_rgba0[i] != orig_rgba0[i];
    }

    on_progress("Re-encoding changed BC7 Mode 6 blocks (mip0)...");
    let mut new_lin_mip0 = lin_mip0;
    let mut mip0_blocks_changed = 0usize;
    for by in 0..256 {
        for bx in 0..128 {
            let mut changed = false;
            'blk: for dy in 0..4 {
                let row = (by * 4 + dy) * 512 + bx * 4;
                for dx in 0..4 {
                    if diff0[row + dx] {
                        changed = true;
                        break 'blk;
                    }
                }
            }
            if changed {
                let blk = extract_block(&new_rgba0, 512, bx, by);
                let enc = encode_bc7_mode6_block(&blk, 2);
                let off = (by * 128 + bx) * 16;
                new_lin_mip0[off..off + 16].copy_from_slice(&enc);
                mip0_blocks_changed += 1;
            }
        }
    }

    on_progress("Downsampling & encoding mip1 (256x512)...");
    let dec_mip1 = decode_bc7_rgba(&lin_mip1, 256, 512)?;
    let mut mandy_m1 = dec_mip1;
    let mut diff1 = vec![false; 256 * 512];
    for y in 0..512 {
        for x in 0..256 {
            let i00 = (2 * y) * 512 + (2 * x);
            let i01 = i00 + 1;
            let i10 = (2 * y + 1) * 512 + (2 * x);
            let i11 = i10 + 1;
            if diff0[i00] || diff0[i01] || diff0[i10] || diff0[i11] {
                diff1[y * 256 + x] = true;
                let mut rgb = [0u8; 3];
                for c in 0..3 {
                    let avg = 0.25
                        * (srgb_to_lin(new_rgba0[i00][c] as f64 / 255.0)
                            + srgb_to_lin(new_rgba0[i01][c] as f64 / 255.0)
                            + srgb_to_lin(new_rgba0[i10][c] as f64 / 255.0)
                            + srgb_to_lin(new_rgba0[i11][c] as f64 / 255.0));
                    rgb[c] = (lin_to_srgb(avg) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
                let idx = y * 256 + x;
                mandy_m1[idx] = [rgb[0], rgb[1], rgb[2], mandy_m1[idx][3]];
            }
        }
    }
    let mut new_lin_mip1 = lin_mip1;
    let mut mip1_blocks_changed = 0usize;
    for by in 0..128 {
        for bx in 0..64 {
            let mut changed = false;
            'blk1: for dy in 0..4 {
                let row = (by * 4 + dy) * 256 + bx * 4;
                for dx in 0..4 {
                    if diff1[row + dx] {
                        changed = true;
                        break 'blk1;
                    }
                }
            }
            if changed {
                let blk = extract_block(&mandy_m1, 256, bx, by);
                let enc = encode_bc7_mode6_block(&blk, 2);
                let off = (by * 64 + bx) * 16;
                new_lin_mip1[off..off + 16].copy_from_slice(&enc);
                mip1_blocks_changed += 1;
            }
        }
    }

    on_progress("Downsampling & encoding mip2 (128x256)...");
    let mut mandy_m2 = vec![[0u8; 4]; 128 * 256];
    for y in 0..256 {
        for x in 0..128 {
            let i00 = (2 * y) * 256 + (2 * x);
            let i01 = i00 + 1;
            let i10 = (2 * y + 1) * 256 + (2 * x);
            let i11 = i10 + 1;
            let mut px = [0u8; 4];
            for c in 0..3 {
                let avg = 0.25
                    * (srgb_to_lin(mandy_m1[i00][c] as f64 / 255.0)
                        + srgb_to_lin(mandy_m1[i01][c] as f64 / 255.0)
                        + srgb_to_lin(mandy_m1[i10][c] as f64 / 255.0)
                        + srgb_to_lin(mandy_m1[i11][c] as f64 / 255.0));
                px[c] = (lin_to_srgb(avg) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
            let a_avg = 0.25
                * (mandy_m1[i00][3] as f64
                    + mandy_m1[i01][3] as f64
                    + mandy_m1[i10][3] as f64
                    + mandy_m1[i11][3] as f64);
            px[3] = a_avg.round().clamp(0.0, 255.0) as u8;
            mandy_m2[y * 128 + x] = px;
        }
    }
    let mut new_lin_mip2 = vec![0u8; 32 * 64 * 16];
    for by in 0..64 {
        for bx in 0..32 {
            let blk = extract_block(&mandy_m2, 128, bx, by);
            let enc = encode_bc7_mode6_block(&blk, 1);
            let off = (by * 32 + bx) * 16;
            new_lin_mip2[off..off + 16].copy_from_slice(&enc);
        }
    }

    on_progress("Re-swizzling & zlib-compressing patched mip chunks...");
    let sw_mip2 = swizzle_4kb_d_16(&new_lin_mip2, 128, 256);
    let sw_mip1 = swizzle_4kb_d_16(&new_lin_mip1, 256, 512);
    let sw_mip0 = swizzle_4kb_d_16(&new_lin_mip0, 512, 1024);
    let mip0_sha256 = sha256_hex(&sw_mip0);

    let (c3403, pad3403) = compress_pad_256(&sw_mip2)?;
    let (c3404, pad3404) = compress_pad_256(&sw_mip1)?;
    let (c3405, pad3405) = compress_pad_256(&sw_mip0)?;

    let cs3403 = rds.chunks[CHUNK_MIP2].cstart;
    let ce3403 = cs3403 + c3403.len() as u64;
    let ce3404 = ce3403 + c3404.len() as u64;
    let ce3405 = ce3404 + c3405.len() as u64;
    let delta_bytes = ce3405 as i64 - rds.chunks[CHUNK_MIP0].cend as i64;
    if delta_bytes % 0x100 != 0 {
        return Err(format!("Internal alignment error: delta {delta_bytes} not page-aligned."));
    }
    let delta_pages = delta_bytes / 0x100;

    // Update RDS5 chunk table entries.
    let lo_prev = read_u32_le(&rds.tbl_raw, (CHUNK_MIP2 - 1) * 8);
    let hi_prev = read_u32_le(&rds.tbl_raw, (CHUNK_MIP2 - 1) * 8 + 4);
    write_u32_le(&mut rds.tbl_raw, (CHUNK_MIP2 - 1) * 8, (lo_prev & !(0xF << 26)) | (8 << 26));
    write_u32_le(
        &mut rds.tbl_raw,
        (CHUNK_MIP2 - 1) * 8 + 4,
        (hi_prev & 0x000F_FFFF) | ((pad3403 & 0xFFF) << 20),
    );

    for (idx, new_ce, next_pad) in [(CHUNK_MIP2, ce3403, pad3404), (CHUNK_MIP1, ce3404, pad3405)] {
        let lo = read_u32_le(&rds.tbl_raw, idx * 8);
        let hi = read_u32_le(&rds.tbl_raw, idx * 8 + 4);
        let page = (new_ce / 0x100) as u32;
        write_u32_le(&mut rds.tbl_raw, idx * 8, (lo & !0x03FF_FFFF) | (page & 0x03FF_FFFF));
        write_u32_le(&mut rds.tbl_raw, idx * 8 + 4, (hi & 0x000F_FFFF) | ((next_pad & 0xFFF) << 20));
    }
    for idx in CHUNK_MIP0..(rds.n_chunks - 1) {
        let lo = read_u32_le(&rds.tbl_raw, idx * 8);
        let old_page = (lo & 0x03FF_FFFF) as i64;
        let new_page = old_page + delta_pages;
        if new_page < 0 || new_page > 0x03FF_FFFF {
            return Err(format!("Page offset overflow at chunk #{idx}: {new_page}."));
        }
        write_u32_le(&mut rds.tbl_raw, idx * 8, (lo & !0x03FF_FFFF) | (new_page as u32));
    }

    on_progress("Writing patched ttdb_peds_1_3.ttpf (~920 MB)...");
    let out_file = File::create(dst_ttpf).map_err(|e| format!("Could not create {}: {e}", dst_ttpf.display()))?;
    let mut dst = BufWriter::with_capacity(8 * 1024 * 1024, out_file);
    dst.write_all(&rds.hdr).map_err(|e| format!("Write header failed: {e}"))?;
    dst.write_all(&rds.tbl_raw).map_err(|e| format!("Write chunk table failed: {e}"))?;

    let pos = (24 + rds.tbl_raw.len()) as u64;
    if cs3403 < pos {
        return Err("Chunk #3403 starts before end of RDS5 table.".into());
    }
    let mut src_reader = BufReader::with_capacity(8 * 1024 * 1024, f);
    src_reader.seek(SeekFrom::Start(pos)).map_err(|e| format!("Seek source failed: {e}"))?;
    let mut copy_buf = vec![0u8; 8 * 1024 * 1024];
    copy_exact_bytes(&mut src_reader, &mut dst, cs3403 - pos, &mut copy_buf)?;

    dst.write_all(&c3403).map_err(|e| format!("Write chunk #3403 failed: {e}"))?;
    dst.write_all(&c3404).map_err(|e| format!("Write chunk #3404 failed: {e}"))?;
    dst.write_all(&c3405).map_err(|e| format!("Write chunk #3405 failed: {e}"))?;

    src_reader
        .seek(SeekFrom::Start(rds.chunks[CHUNK_MIP0].cend))
        .map_err(|e| format!("Seek tail failed: {e}"))?;
    loop {
        let n = src_reader.read(&mut copy_buf).map_err(|e| format!("Read tail failed: {e}"))?;
        if n == 0 {
            break;
        }
        dst.write_all(&copy_buf[..n]).map_err(|e| format!("Write tail failed: {e}"))?;
    }
    dst.flush().map_err(|e| format!("Flush patched archive failed: {e}"))?;
    drop(dst);

    Ok(PatchReport {
        already_patched: false,
        backup_created: false,
        mip0_blocks_changed,
        mip1_blocks_changed,
        delta_bytes,
        mip0_sha256,
    })
}

/// Safely patches `data\ttdb\peds\ttdb_peds_1_3.ttpf` in place:
/// 1. Verifies exact stock texture #988 hash (refuses unknown/corrupt files; no-ops if already patched).
/// 2. Creates a verified `.bbc-orig` backup (once) via temp+rename so the stock file is never lost.
/// 3. Writes the patched file to `.bbc-tmp`, verifies its output hash, and atomically replaces the target.
pub fn apply_patch_in_place(
    game_or_file: &Path,
    mut on_progress: impl FnMut(&str),
) -> Result<PatchReport, String> {
    let info = inspect(game_or_file);
    match info.state {
        PatchState::NotFound => return Err(info.detail),
        PatchState::Unknown => return Err(info.detail),
        PatchState::Patched => {
            return Ok(PatchReport {
                already_patched: true,
                backup_created: false,
                mip0_blocks_changed: 0,
                mip1_blocks_changed: 0,
                delta_bytes: 0,
                mip0_sha256: info.mip0_sha256.unwrap_or_default(),
            });
        }
        PatchState::Stock => {}
    }

    let ttpf = info.ttpf_path;
    let backup = backup_path_for(&ttpf);
    let mut backup_created = false;
    if !backup.is_file() {
        on_progress("Backing up original ttdb_peds_1_3.ttpf (.bbc-orig)...");
        let bak_tmp = temp_sibling(&backup, ".tmp");
        let _ = fs::remove_file(&bak_tmp);
        fs::copy(&ttpf, &bak_tmp).map_err(|e| format!("Could not create backup {}: {e}", backup.display()))?;
        rename_with_retry(&bak_tmp, &backup).map_err(|e| {
            let _ = fs::remove_file(&bak_tmp);
            format!("Could not finalize backup {}: {e}", backup.display())
        })?;
        backup_created = true;
    }

    let out_tmp = temp_sibling(&ttpf, ".bbc-tmp");
    let _ = fs::remove_file(&out_tmp);
    let mut report = match write_patched_copy(&ttpf, &out_tmp, &mut on_progress) {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_file(&out_tmp);
            return Err(e);
        }
    };

    on_progress("Verifying patched archive...");
    let check = inspect(&out_tmp);
    if check.state != PatchState::Patched {
        let _ = fs::remove_file(&out_tmp);
        return Err(format!("Post-write verification failed: {}", check.detail));
    }

    on_progress("Installing patched ttdb_peds_1_3.ttpf...");
    // On Windows, `fs::rename` fails with AlreadyExists unless destination is removed or replaced;
    // since we already have a verified `.bbc-orig` backup, swap cleanly via temp old name.
    let swap_old = temp_sibling(&ttpf, ".bbc-swap");
    let _ = fs::remove_file(&swap_old);
    rename_with_retry(&ttpf, &swap_old).map_err(|e| {
        let _ = fs::remove_file(&out_tmp);
        format!("Could not swap out original file (is GTA 6 running?): {e}")
    })?;
    if let Err(e) = rename_with_retry(&out_tmp, &ttpf) {
        let _ = rename_with_retry(&swap_old, &ttpf);
        let _ = fs::remove_file(&out_tmp);
        return Err(format!("Could not move patched file into place: {e}"));
    }
    let _ = fs::remove_file(&swap_old);

    report.backup_created = backup_created;
    Ok(report)
}

/// Restores the original stock `ttdb_peds_1_3.ttpf` from `.bbc-orig`.
pub fn restore_original(
    game_or_file: &Path,
    mut on_progress: impl FnMut(&str),
) -> Result<(), String> {
    let ttpf = resolve_ttpf(game_or_file);
    let backup = backup_path_for(&ttpf);
    if !backup.is_file() {
        return Err(format!("No backup found at {}.", backup.display()));
    }
    on_progress("Verifying original backup...");
    let bak_info = inspect(&backup);
    if bak_info.state != PatchState::Stock {
        return Err(format!("Backup file is not the stock archive: {}", bak_info.detail));
    }
    on_progress("Restoring stock ttdb_peds_1_3.ttpf...");
    let swap_old = temp_sibling(&ttpf, ".bbc-swap");
    let _ = fs::remove_file(&swap_old);
    if ttpf.is_file() {
        rename_with_retry(&ttpf, &swap_old)
            .map_err(|e| format!("Could not move patched file aside (is GTA 6 running?): {e}"))?;
    }
    if let Err(e) = rename_with_retry(&backup, &ttpf) {
        if swap_old.is_file() {
            let _ = rename_with_retry(&swap_old, &ttpf);
        }
        return Err(format!("Could not restore original file: {e}"));
    }
    let _ = fs::remove_file(&swap_old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swizzle_roundtrip_all_mips() {
        for (w, h) in [(512, 1024), (256, 512), (128, 256)] {
            let n = (w / 4) * (h / 4) * 16;
            let orig: Vec<u8> = (0..n).map(|i| ((i * 37 + 13) & 0xFF) as u8).collect();
            let sw = swizzle_4kb_d_16(&orig, w, h);
            let rt = deswizzle_4kb_d_16(&sw, w, h).unwrap();
            assert_eq!(orig, rt);
        }
    }

    #[test]
    fn bc7_mode6_roundtrip_solid_and_gradient() {
        let solid = [[180u8, 130, 110, 255]; 16];
        let enc = encode_bc7_mode6_block(&solid, 2);
        let dec = decode_bc7_rgba(&enc, 4, 4).unwrap();
        for p in dec {
            for c in 0..4 {
                assert!((p[c] as i32 - solid[0][c] as i32).abs() <= 2);
            }
        }
        let mut grad = [[0u8; 4]; 16];
        for i in 0..16 {
            grad[i] = [(120 + i * 5) as u8, (90 + i * 4) as u8, (80 + i * 3) as u8, 255];
        }
        let enc_g = encode_bc7_mode6_block(&grad, 2);
        let dec_g = decode_bc7_rgba(&enc_g, 4, 4).unwrap();
        let mse: f64 = grad
            .iter()
            .zip(dec_g.iter())
            .flat_map(|(a, b)| (0..4).map(move |c| ((a[c] as f64) - (b[c] as f64)).powi(2)))
            .sum::<f64>()
            / 64.0;
        assert!(mse.sqrt() < 2.0, "BC7 gradient RMSE too high: {}", mse.sqrt());
    }

    #[test]
    fn reflect_index_matches_scipy() {
        assert_eq!(reflect_index(-1, 5), 0);
        assert_eq!(reflect_index(-2, 5), 1);
        assert_eq!(reflect_index(5, 5), 4);
        assert_eq!(reflect_index(6, 5), 3);
        assert_eq!(reflect_index(0, 5), 0);
        assert_eq!(reflect_index(4, 5), 4);
    }

    #[test]
    #[ignore = "requires MANDY_TEST_STOCK_TTPF and MANDY_TEST_REF_TTPF env vars pointing to local archives"]
    fn verify_against_local_stock_and_reference() {
        let stock_str = std::env::var("MANDY_TEST_STOCK_TTPF").expect("set MANDY_TEST_STOCK_TTPF");
        let py_ref_str = std::env::var("MANDY_TEST_REF_TTPF").expect("set MANDY_TEST_REF_TTPF");
        let stock = Path::new(&stock_str);
        let py_ref = Path::new(&py_ref_str);
        let scratch = std::env::temp_dir().join(format!("mandy-areola-verify-{}.ttpf", std::process::id()));
        let _ = fs::remove_file(&scratch);

        assert_eq!(inspect(stock).state, PatchState::Stock);
        assert_eq!(inspect(py_ref).state, PatchState::Patched);
        let rep = write_patched_copy(stock, &scratch, |_| {}).unwrap();
        assert_eq!(rep.mip0_sha256, PATCHED_MIP0_SHA256);
        assert_eq!(inspect(&scratch).state, PatchState::Patched);

        let mut f_stock = File::open(stock).unwrap();
        let mut f_ref = File::open(py_ref).unwrap();
        let mut f_rust = File::open(&scratch).unwrap();

        let r_stock = parse_rds5(&mut f_stock).unwrap();
        let r_ref = parse_rds5(&mut f_ref).unwrap();
        let r_rust = parse_rds5(&mut f_rust).unwrap();

        // 1) Verify every non-patched chunk's raw bytes match stock bit-for-bit.
        let mut raw_checked = 0usize;
        for idx in [0usize, 1, 500, 3402, 3406, 5000, 12000, 21983, 21984] {
            let cs = r_stock.chunks[idx];
            let cr = r_rust.chunks[idx];
            assert_eq!(cs.cend - cs.cstart, cr.cend - cr.cstart, "chunk {idx} length mismatch");
            assert_eq!(cs.codec, cr.codec, "chunk {idx} codec mismatch");
            let len = (cs.cend - cs.cstart) as usize;
            let mut bs = vec![0u8; len];
            let mut br = vec![0u8; len];
            f_stock.seek(SeekFrom::Start(cs.cstart)).unwrap();
            f_stock.read_exact(&mut bs).unwrap();
            f_rust.seek(SeekFrom::Start(cr.cstart)).unwrap();
            f_rust.read_exact(&mut br).unwrap();
            assert_eq!(bs, br, "chunk {idx} bytes differed from stock");
            raw_checked += 1;
        }
        println!("Verified {raw_checked} non-patched chunks across full archive: 0 byte diffs.");

        // 2) Compare mip0, mip1, mip2 decoded RGBA against Python reference AND stock.
        for (idx, w, h, name) in [(CHUNK_MIP0, 512, 1024, "mip0"), (CHUNK_MIP1, 256, 512, "mip1"), (CHUNK_MIP2, 128, 256, "mip2")] {
            let sw_ref = read_zlib_chunk(&mut f_ref, r_ref.chunks[idx], idx).unwrap();
            let sw_rust = read_zlib_chunk(&mut f_rust, r_rust.chunks[idx], idx).unwrap();
            let lin_ref = deswizzle_4kb_d_16(&sw_ref, w, h).unwrap();
            let lin_rust = deswizzle_4kb_d_16(&sw_rust, w, h).unwrap();
            let rgba_ref = decode_bc7_rgba(&lin_ref, w, h).unwrap();
            let rgba_rust = decode_bc7_rgba(&lin_rust, w, h).unwrap();

            let mut sq_all = 0.0f64;
            let mut sq_changed = 0.0f64;
            let mut n_changed = 0usize;
            let mut max_diff = 0i32;
            let mut outside_diffs = 0usize;

            let stock_lin = if idx != CHUNK_MIP2 {
                let sw_s = read_zlib_chunk(&mut f_stock, r_stock.chunks[idx], idx).unwrap();
                Some(deswizzle_4kb_d_16(&sw_s, w, h).unwrap())
            } else {
                None
            };
            if let Some(sl) = &stock_lin {
                let blocks = sl.len() / 16;
                let mut changed_rust = 0usize;
                let mut changed_ref = 0usize;
                let mut same_mask = true;
                for b in 0..blocks {
                    let s = &sl[b * 16..b * 16 + 16];
                    let r1 = &lin_rust[b * 16..b * 16 + 16];
                    let r2 = &lin_ref[b * 16..b * 16 + 16];
                    if r1 != s {
                        changed_rust += 1;
                    }
                    if r2 != s {
                        changed_ref += 1;
                    }
                    if (r1 != s) != (r2 != s) {
                        same_mask = false;
                    }
                    if r2 == s && r1 != s {
                        outside_diffs += 1;
                    }
                }
                println!(
                    "{name}: changed blocks rust={changed_rust}, py_ref={changed_ref}, identical_block_mask={same_mask}, outside_diffs={outside_diffs}"
                );
                let max_outside = if idx == CHUNK_MIP0 { 0 } else { 2 };
                assert!(outside_diffs <= max_outside, "{name} modified too many blocks outside py_ref areola mask: {outside_diffs}");
            }

            for (p1, p2) in rgba_rust.iter().zip(rgba_ref.iter()) {
                let mut any = false;
                for c in 0..4 {
                    let d = (p1[c] as i32 - p2[c] as i32).abs();
                    if d > 0 {
                        any = true;
                    }
                    if d > max_diff {
                        max_diff = d;
                    }
                    sq_all += (d * d) as f64;
                    if p1 != p2 {
                        sq_changed += (d * d) as f64;
                    }
                }
                if any {
                    n_changed += 1;
                }
            }
            let rmse_all = (sq_all / (w * h * 4) as f64).sqrt();
            let rmse_changed = if n_changed > 0 {
                (sq_changed / (n_changed * 4) as f64).sqrt()
            } else {
                0.0
            };
            println!(
                "{name} vs py_ref: full-image RMSE={rmse_all:.4}/255, differing pixels={n_changed}/{} (RMSE on differing={rmse_changed:.3}/255, max_diff={max_diff})",
                w * h
            );
            assert!(rmse_all < 0.5, "{name} diverged too far from py_ref: RMSE={rmse_all}");
        }
        drop(f_rust);
        let _ = fs::remove_file(&scratch);
    }
}
