//! Pure-Rust 1-click UI texture patcher for VISF's **Pester** & **Fappages** smartphone apps.
//!
//! Patches **only** 22 unused, dedicated-chunk texture slots inside the user's own local
//! `data\ttdb\ui\ttdb_ui.ttpf`:
//! - 20 unused `512×1024` BC1_64K collectible card-back slots (`GRID_SML_P_CARD_*_BACK`) ->
//!   20 original AI-generated Vice City Pester dating profile portraits.
//! - 2 unused `128×128` BC7_4K app icon slots (`APP_ICON_CRYPTO` `0x59F8_0CD8_5776_D231` and
//!   `APP_ICON_GROUP_MESSENGER` `0x13F9_A5AA_F101_67D0`) -> custom circular iFruit-style
//!   **Pester** (Tinder flame) and **Fappages** (`"FP"` + heart) home screen icons.
//!
//! Zero copyrighted Rockstar game files are redistributed: the embedded `assets/pester_ui_pack.bin`
//! contains exclusively our 20 original portraits and 2 procedurally drawn icons. Original
//! `ttdb_ui.ttpf` is backed up to `ttdb_ui.ttpf.bbc-orig` before patching and can be restored
//! in 1 click at any time.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const PACK_BYTES: &[u8] = include_bytes!("../assets/pester_ui_pack.bin");
const PACK_MAGIC: &[u8; 4] = b"PUIP";
const PACK_VERSION: u32 = 1;

/// Exact SHA-256 of the 22 target chunks in stock GTA 6 `data\ttdb\ui\ttdb_ui.ttpf`.
pub const STOCK_22_SHA256: &str =
    "fc6cad0b2c939a3c32d7685a04f6921fe8c540f2ad78c7843e98f012b05ba4e4";
/// Exact SHA-256 of the 22 target chunks once patched with our 20 Pester portraits + 2 custom icons.
pub const PATCHED_22_SHA256: &str =
    "8b467ac8636a91dfeb43aaa7c5d42fb13afa54dd3b54b49b481719ab8319270a";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchState {
    NotFound,
    Stock,
    Patched,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct InspectInfo {
    pub state: PatchState,
    pub ttpf_path: PathBuf,
    pub backup_exists: bool,
    pub chunks_sha256: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct PatchReport {
    pub already_patched: bool,
    pub slots_patched: usize,
    pub delta_bytes: i64,
    pub backup_created: bool,
    pub chunks_sha256: String,
}

struct PackEntry<'a> {
    tex_hash: u64,
    expected_d1: u32,
    expected_vlen: u32,
    pad_len: u32,
    data: &'a [u8],
}

fn load_pack() -> Result<Vec<PackEntry<'static>>, String> {
    let b = PACK_BYTES;
    if b.len() < 12 || &b[0..4] != PACK_MAGIC {
        return Err("Embedded pester_ui_pack.bin has invalid magic.".into());
    }
    let ver = u32::from_le_bytes(b[4..8].try_into().unwrap());
    if ver != PACK_VERSION {
        return Err(format!("Unsupported pack version {ver}."));
    }
    let count = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let mut off = 12usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if off + 24 > b.len() {
            return Err("Truncated pack entry header.".into());
        }
        let tex_hash = u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
        let expected_d1 = u32::from_le_bytes(b[off + 8..off + 12].try_into().unwrap());
        let expected_vlen = u32::from_le_bytes(b[off + 12..off + 16].try_into().unwrap());
        let pad_len = u32::from_le_bytes(b[off + 16..off + 20].try_into().unwrap());
        let data_len = u32::from_le_bytes(b[off + 20..off + 24].try_into().unwrap()) as usize;
        off += 24;
        if off + data_len > b.len() || (data_len & 0xFF) != 0 {
            return Err("Truncated or unaligned pack entry payload.".into());
        }
        out.push(PackEntry {
            tex_hash,
            expected_d1,
            expected_vlen,
            pad_len,
            data: &b[off..off + data_len],
        });
        off += data_len;
    }
    if out.len() != 22 {
        return Err(format!("Expected 22 pack entries, got {}.", out.len()));
    }
    Ok(out)
}

/// Resolves either a GTA 6 game directory or a direct `ttdb_ui.ttpf` path to the file path.
pub fn resolve_ttpf(game_dir_or_file: &Path) -> PathBuf {
    if game_dir_or_file.is_file() {
        return game_dir_or_file.to_path_buf();
    }
    let rel = game_dir_or_file
        .join("data")
        .join("ttdb")
        .join("ui")
        .join("ttdb_ui.ttpf");
    if rel.is_file() {
        return rel;
    }
    let flat = game_dir_or_file.join("ttdb_ui.ttpf");
    if flat.is_file() {
        return flat;
    }
    rel
}

/// Backup path for a given `ttdb_ui.ttpf` (`ttdb_ui.ttpf.bbc-orig`).
pub fn backup_path_for(ttpf: &Path) -> PathBuf {
    let mut os = ttpf.as_os_str().to_os_string();
    os.push(".bbc-orig");
    PathBuf::from(os)
}

struct ParsedTtpf {
    hdr: [u8; 24],
    n_chunks: usize,
    ca: Vec<u32>,
    cb: Vec<u32>,
    p_start: Vec<u64>,
    p_end: Vec<u64>,
    /// Mapped chunk index for each of the 22 pack entries (in pack order).
    target_chunks: Vec<usize>,
}

fn parse_ttpf(f: &mut File, entries: &[PackEntry<'_>]) -> Result<ParsedTtpf, String> {
    f.seek(SeekFrom::Start(0)).map_err(|e| format!("seek header: {e}"))?;
    let mut hdr = [0u8; 24];
    f.read_exact(&mut hdr).map_err(|e| format!("read RDS5 header: {e}"))?;
    if &hdr[0..4] != b"RDS5" {
        return Err("Not a valid RDS5 ttdb archive.".into());
    }
    let n_chunks = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
    let etpf_off = (u32::from_le_bytes(hdr[16..20].try_into().unwrap()) as u64) << 8;
    if n_chunks < 4 || n_chunks > 200_000 {
        return Err(format!("Unexpected RDS5 chunk count: {n_chunks}."));
    }

    let mut tbl_bytes = vec![0u8; n_chunks * 8];
    f.read_exact(&mut tbl_bytes).map_err(|e| format!("read chunk table: {e}"))?;
    let mut ca = Vec::with_capacity(n_chunks);
    let mut cb = Vec::with_capacity(n_chunks);
    let mut p_start = Vec::with_capacity(n_chunks);
    let mut p_end = Vec::with_capacity(n_chunks);
    let mut v_start = Vec::with_capacity(n_chunks);
    let mut v_end = Vec::with_capacity(n_chunks);

    let mut prev_c = etpf_off;
    let mut cur_v = 0u64;
    for i in 0..n_chunks {
        let a = u32::from_le_bytes(tbl_bytes[i * 8..i * 8 + 4].try_into().unwrap());
        let b = u32::from_le_bytes(tbl_bytes[i * 8 + 4..i * 8 + 8].try_into().unwrap());
        let cend = ((a & 0x03FF_FFFF) as u64) << 8;
        let r = ((a >> 30) & 3) as u64;
        let vend = ((b & 0x000F_FFFF) as u64) * 0x4000 + r * 0x1000;
        ca.push(a);
        cb.push(b);
        p_start.push(prev_c);
        p_end.push(cend);
        v_start.push(cur_v);
        v_end.push(vend);
        if cend > prev_c && vend > cur_v {
            cur_v = vend;
        }
        prev_c = cend;
    }

    f.seek(SeekFrom::Start(etpf_off))
        .map_err(|e| format!("seek ETPF header: {e}"))?;
    let mut ehdr = [0u8; 16];
    f.read_exact(&mut ehdr).map_err(|e| format!("read ETPF header: {e}"))?;
    if &ehdr[0..4] != b"ETPF" {
        return Err("Missing ETPF table inside ttdb_ui.ttpf.".into());
    }
    let cnt = u32::from_le_bytes(ehdr[8..12].try_into().unwrap()) as usize;
    if cnt == 0 || cnt > 200_000 {
        return Err(format!("Unexpected ETPF texture count: {cnt}."));
    }

    let mut desc_bytes = vec![0u8; cnt * 16];
    f.read_exact(&mut desc_bytes)
        .map_err(|e| format!("read ETPF descriptors: {e}"))?;
    let mut hash_bytes = vec![0u8; cnt * 8];
    f.read_exact(&mut hash_bytes)
        .map_err(|e| format!("read ETPF hashes: {e}"))?;

    let mut h2i = HashMap::with_capacity(cnt);
    for i in 0..cnt {
        let h = u64::from_le_bytes(hash_bytes[i * 8..i * 8 + 8].try_into().unwrap());
        h2i.insert(h, i);
    }

    let mut vstart_to_chunk = HashMap::with_capacity(n_chunks);
    for c in 1..n_chunks.saturating_sub(1) {
        if p_end[c] > p_start[c] {
            vstart_to_chunk.entry(v_start[c]).or_insert(c);
        }
    }

    let mut target_chunks = Vec::with_capacity(entries.len());
    for e in entries {
        let Some(&ti) = h2i.get(&e.tex_hash) else {
            return Err(format!(
                "Target texture hash 0x{:016X} not found in ttdb_ui.ttpf.",
                e.tex_hash
            ));
        };
        let d1 = u32::from_le_bytes(desc_bytes[ti * 16 + 4..ti * 16 + 8].try_into().unwrap());
        let d2 = u32::from_le_bytes(desc_bytes[ti * 16 + 8..ti * 16 + 12].try_into().unwrap());
        if d1 != e.expected_d1 {
            return Err(format!(
                "Slot 0x{:016X} format mismatch (got d1=0x{d1:08X}, expected 0x{:08X}).",
                e.tex_hash, e.expected_d1
            ));
        }
        let vs = ((d2 & 0x001F_FFFF) as u64) << 12;
        let Some(&tc) = vstart_to_chunk.get(&vs) else {
            return Err(format!(
                "Chunk for slot 0x{:016X} (vstart=0x{vs:X}) not found.",
                e.tex_hash
            ));
        };
        let vlen = v_end[tc].saturating_sub(v_start[tc]);
        if vlen != e.expected_vlen as u64 {
            return Err(format!(
                "Chunk {tc} for slot 0x{:016X} vlen mismatch (got 0x{vlen:X}, expected 0x{:X}).",
                e.tex_hash, e.expected_vlen
            ));
        }
        target_chunks.push(tc);
    }

    Ok(ParsedTtpf {
        hdr,
        n_chunks,
        ca,
        cb,
        p_start,
        p_end,
        target_chunks,
    })
}

fn hash_target_chunks(
    f: &mut File,
    parsed: &ParsedTtpf,
    entries: &[PackEntry<'_>],
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    let mut buf = Vec::new();
    for (e, &tc) in entries.iter().zip(parsed.target_chunks.iter()) {
        let plen = (parsed.p_end[tc] - parsed.p_start[tc]) as usize;
        let pad = (parsed.cb[tc - 1] >> 20) & 0xFFF;
        buf.resize(plen, 0);
        f.seek(SeekFrom::Start(parsed.p_start[tc]))
            .map_err(|err| format!("seek chunk {tc}: {err}"))?;
        f.read_exact(&mut buf)
            .map_err(|err| format!("read chunk {tc}: {err}"))?;
        hasher.update(e.tex_hash.to_le_bytes());
        hasher.update(pad.to_le_bytes());
        hasher.update((plen as u32).to_le_bytes());
        hasher.update(&buf);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Fast (<20ms) inspection of `data\ttdb\ui\ttdb_ui.ttpf`.
pub fn inspect(game_dir_or_file: &Path) -> InspectInfo {
    let ttpf_path = resolve_ttpf(game_dir_or_file);
    let backup_exists = backup_path_for(&ttpf_path).is_file();
    if !ttpf_path.is_file() {
        return InspectInfo {
            state: PatchState::NotFound,
            ttpf_path,
            backup_exists,
            chunks_sha256: None,
            detail: "data\\ttdb\\ui\\ttdb_ui.ttpf not found in that folder.".into(),
        };
    }

    let entries = match load_pack() {
        Ok(e) => e,
        Err(detail) => {
            return InspectInfo {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                chunks_sha256: None,
                detail,
            };
        }
    };

    let mut f = match File::open(&ttpf_path) {
        Ok(f) => f,
        Err(e) => {
            return InspectInfo {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                chunks_sha256: None,
                detail: format!("Cannot open ttdb_ui.ttpf: {e}"),
            };
        }
    };

    let parsed = match parse_ttpf(&mut f, &entries) {
        Ok(p) => p,
        Err(detail) => {
            return InspectInfo {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                chunks_sha256: None,
                detail,
            };
        }
    };

    let sha = match hash_target_chunks(&mut f, &parsed, &entries) {
        Ok(h) => h,
        Err(detail) => {
            return InspectInfo {
                state: PatchState::Unknown,
                ttpf_path,
                backup_exists,
                chunks_sha256: None,
                detail,
            };
        }
    };

    if sha == PATCHED_22_SHA256 {
        InspectInfo {
            state: PatchState::Patched,
            ttpf_path,
            backup_exists,
            chunks_sha256: Some(sha),
            detail: "Patched — 20 Pester portraits + custom Pester & Fappages app icons installed."
                .into(),
        }
    } else if sha == STOCK_22_SHA256 {
        InspectInfo {
            state: PatchState::Stock,
            ttpf_path,
            backup_exists,
            chunks_sha256: Some(sha),
            detail: "Stock GTA 6 UI archive ready for 1-click Pester & Fappages UI art patch."
                .into(),
        }
    } else {
        // All 22 target slot headers & sizes matched, but their chunk bytes are from an older
        // or partial patch — allow re-applying cleanly (keeping any existing .bbc-orig backup!).
        InspectInfo {
            state: PatchState::Stock,
            ttpf_path,
            backup_exists,
            chunks_sha256: Some(sha),
            detail: "Outdated or partial UI patch detected — click Apply to install all 22 Pester & Fappages textures."
                .into(),
        }
    }
}

fn copy_span(src: &mut File, dst: &mut File, start: u64, mut count: u64) -> Result<(), String> {
    src.seek(SeekFrom::Start(start))
        .map_err(|e| format!("seek src {start}: {e}"))?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    while count > 0 {
        let want = (count as usize).min(buf.len());
        let got = src
            .read(&mut buf[..want])
            .map_err(|e| format!("read src: {e}"))?;
        if got == 0 {
            return Err("Unexpected EOF while copying ttdb_ui.ttpf.".into());
        }
        dst.write_all(&buf[..got])
            .map_err(|e| format!("write dst: {e}"))?;
        count -= got as u64;
    }
    Ok(())
}

/// Writes a patched copy of `src_ttpf` to `dst_ttpf` without modifying `src_ttpf`.
pub fn write_patched_copy<F: FnMut(&str)>(
    src_dir_or_file: &Path,
    dst_ttpf: &Path,
    mut progress: F,
) -> Result<PatchReport, String> {
    let src_ttpf = resolve_ttpf(src_dir_or_file);
    let entries = load_pack()?;
    progress("Inspecting ttdb_ui.ttpf headers & 22 target slots...");
    let mut src = File::open(&src_ttpf)
        .map_err(|e| format!("Cannot open {}: {e}", src_ttpf.display()))?;
    let src_len = src.metadata().map(|m| m.len()).unwrap_or(0) as i64;
    let parsed = parse_ttpf(&mut src, &entries)?;

    let mut chunk_map: HashMap<usize, &PackEntry<'_>> = HashMap::with_capacity(entries.len());
    for (e, &tc) in entries.iter().zip(parsed.target_chunks.iter()) {
        chunk_map.insert(tc, e);
    }

    let mut new_ca = parsed.ca.clone();
    let mut new_cb = parsed.cb.clone();
    let mut cur_off = parsed.p_end[0];
    for c in 1..parsed.n_chunks - 1 {
        let len = if let Some(rep) = chunk_map.get(&c) {
            new_ca[c - 1] = (new_ca[c - 1] & !(0xFu32 << 26)) | (8u32 << 26);
            new_cb[c - 1] = (new_cb[c - 1] & 0x000F_FFFF) | ((rep.pad_len & 0xFFF) << 20);
            rep.data.len() as u64
        } else {
            parsed.p_end[c] - parsed.p_start[c]
        };
        cur_off += len;
        if (cur_off & 0xFF) != 0 {
            return Err(format!("Misaligned chunk offset 0x{cur_off:X} at chunk {c}."));
        }
        new_ca[c] = (new_ca[c] & !0x03FF_FFFF) | ((cur_off >> 8) as u32);
    }

    progress("Writing patched ttdb_ui.ttpf (20 Pester portraits + 2 custom app icons)...");
    if let Some(parent) = dst_ttpf.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create output dir: {e}"))?;
    }
    let mut dst = File::create(dst_ttpf)
        .map_err(|e| format!("Cannot create {}: {e}", dst_ttpf.display()))?;
    dst.write_all(&parsed.hdr)
        .map_err(|e| format!("write header: {e}"))?;
    let mut tbl_out = Vec::with_capacity(parsed.n_chunks * 8);
    for i in 0..parsed.n_chunks {
        tbl_out.extend_from_slice(&new_ca[i].to_le_bytes());
        tbl_out.extend_from_slice(&new_cb[i].to_le_bytes());
    }
    dst.write_all(&tbl_out)
        .map_err(|e| format!("write chunk table: {e}"))?;

    let tbl_end = 24u64 + (parsed.n_chunks as u64) * 8;
    copy_span(&mut src, &mut dst, tbl_end, parsed.p_end[0] - tbl_end)?;

    let mut c = 1usize;
    while c < parsed.n_chunks - 1 {
        if let Some(rep) = chunk_map.get(&c) {
            dst.write_all(rep.data)
                .map_err(|e| format!("write chunk {c}: {e}"))?;
            c += 1;
        } else {
            let run_start = parsed.p_start[c];
            while c < parsed.n_chunks - 1 && !chunk_map.contains_key(&c) {
                c += 1;
            }
            let run_end = parsed.p_end[c - 1];
            if run_end > run_start {
                copy_span(&mut src, &mut dst, run_start, run_end - run_start)?;
            }
        }
    }
    dst.flush().map_err(|e| format!("flush dst: {e}"))?;
    let dst_len = dst.metadata().map(|m| m.len()).unwrap_or(0) as i64;
    drop(dst);

    progress("Verifying patched archive...");
    let verified = inspect(dst_ttpf);
    if verified.state != PatchState::Patched {
        let _ = fs::remove_file(dst_ttpf);
        return Err(format!(
            "Post-patch verification failed: {} (sha={:?})",
            verified.detail, verified.chunks_sha256
        ));
    }

    Ok(PatchReport {
        already_patched: false,
        slots_patched: entries.len(),
        delta_bytes: dst_len - src_len,
        backup_created: false,
        chunks_sha256: verified.chunks_sha256.unwrap_or_default(),
    })
}

/// Backs up `ttdb_ui.ttpf` to `ttdb_ui.ttpf.bbc-orig` (if not already backed up) and patches in place.
pub fn apply_patch_in_place<F: FnMut(&str)>(
    game_dir_or_file: &Path,
    mut progress: F,
) -> Result<PatchReport, String> {
    let info = inspect(game_dir_or_file);
    match info.state {
        PatchState::NotFound => return Err(info.detail),
        PatchState::Unknown => return Err(info.detail),
        PatchState::Patched => {
            return Ok(PatchReport {
                already_patched: true,
                slots_patched: 0,
                delta_bytes: 0,
                backup_created: false,
                chunks_sha256: info.chunks_sha256.unwrap_or_default(),
            });
        }
        PatchState::Stock => {}
    }

    let ttpf = info.ttpf_path;
    let backup = backup_path_for(&ttpf);
    let mut tmp_os = ttpf.as_os_str().to_os_string();
    tmp_os.push(".pester-tmp");
    let tmp = PathBuf::from(tmp_os);

    let _ = fs::remove_file(&tmp);
    let mut rep = write_patched_copy(&ttpf, &tmp, &mut progress)?;

    let mut backup_created = false;
    if !backup.is_file() {
        progress("Saving untouched stock backup (ttdb_ui.ttpf.bbc-orig)...");
        fs::rename(&ttpf, &backup).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!(
                "Could not move ttdb_ui.ttpf to backup (is GTA 6 still running?): {e}"
            )
        })?;
        backup_created = true;
    } else {
        fs::remove_file(&ttpf).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!(
                "Could not replace existing ttdb_ui.ttpf (is GTA 6 still running?): {e}"
            )
        })?;
    }

    if let Err(e) = fs::rename(&tmp, &ttpf) {
        if backup_created {
            let _ = fs::rename(&backup, &ttpf);
        }
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not finalize patched ttdb_ui.ttpf: {e}"));
    }

    rep.backup_created = backup_created;
    progress("Pester & Fappages UI art patch complete.");
    Ok(rep)
}

/// Restores `ttdb_ui.ttpf` from `ttdb_ui.ttpf.bbc-orig`.
pub fn restore_original<F: FnMut(&str)>(
    game_dir_or_file: &Path,
    mut progress: F,
) -> Result<(), String> {
    let ttpf = resolve_ttpf(game_dir_or_file);
    let backup = backup_path_for(&ttpf);
    if !backup.is_file() {
        return Err(format!(
            "Backup file {} does not exist.",
            backup.display()
        ));
    }
    progress("Restoring original stock ttdb_ui.ttpf from backup...");
    if ttpf.is_file() {
        fs::remove_file(&ttpf).map_err(|e| {
            format!(
                "Could not remove patched ttdb_ui.ttpf (is GTA 6 still running?): {e}"
            )
        })?;
    }
    fs::rename(&backup, &ttpf)
        .map_err(|e| format!("Could not rename backup into place: {e}"))?;
    progress("Stock ttdb_ui.ttpf restored.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_pack_has_22_aligned_entries_matching_patched_digest() {
        let entries = load_pack().expect("pack loads");
        assert_eq!(entries.len(), 22);
        let mut portraits = 0;
        let mut icons = 0;
        let mut hasher = Sha256::new();
        for e in &entries {
            assert_eq!(e.data.len() & 0xFF, 0);
            if e.expected_d1 == 0x0020_0239 {
                assert_eq!(e.expected_vlen, 0x40000);
                portraits += 1;
            } else if e.expected_d1 == 0x0120_0310 {
                assert_eq!(e.expected_vlen, 0x4000);
                icons += 1;
            } else {
                panic!("unexpected d1=0x{:08X}", e.expected_d1);
            }
            hasher.update(e.tex_hash.to_le_bytes());
            hasher.update(e.pad_len.to_le_bytes());
            hasher.update((e.data.len() as u32).to_le_bytes());
            hasher.update(e.data);
        }
        assert_eq!(portraits, 20);
        assert_eq!(icons, 2);
        assert_eq!(hex_lower(&hasher.finalize()), PATCHED_22_SHA256);
    }

    #[test]
    fn resolve_and_backup_paths_are_well_formed() {
        let dir = Path::new("C:\\Games\\GTA6");
        assert_eq!(
            resolve_ttpf(dir),
            PathBuf::from("C:\\Games\\GTA6\\data\\ttdb\\ui\\ttdb_ui.ttpf")
        );
        let bak = backup_path_for(&resolve_ttpf(dir));
        assert!(bak.to_string_lossy().ends_with("ttdb_ui.ttpf.bbc-orig"));
    }
}
