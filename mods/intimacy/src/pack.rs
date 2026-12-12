//! Drop-in `.panim` binary animation pack loader, zero-dependency `pack.json` parser,
//! frame sampler (with cross-fade blending), and built-in 4-stage fallback pack.

use std::fs;
use std::path::{Path, PathBuf};

use crate::math::{Quat, Vec3, joaat32};

const PANIM_MAGIC: &[u8; 4] = b"PANM";
const PANIM_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripLevel {
    None,
    BottomsOnly,
    Bikini,
    Top,
    Full,
}

#[derive(Clone, Debug)]
pub struct BoneTrack {
    pub bone_hash: u32,
    pub rot: Option<Vec<Quat>>,
    pub trans: Option<Vec<Vec3>>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ActorClip {
    pub root_offset: Vec3,
    pub root_yaw: f32,
    pub rig_kind: u16,
    pub tracks: Vec<BoneTrack>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct PanimClip {
    pub fps: f32,
    pub frame_count: u32,
    pub looping: bool,
    pub duration: f32,
    pub actors: Vec<ActorClip>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Stage {
    pub id: String,
    pub label: String,
    pub default_speed: f32,
    pub strip: StripLevel,
    pub penis_bend_deg: f32,
    pub oral_mouth_open: f32,
    pub clip: PanimClip,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AnimPack {
    pub id: String,
    pub name: String,
    pub anchor_type: String,
    pub stages: Vec<Stage>,
}

impl BoneTrack {
    #[inline]
    pub fn sample(&self, f0: usize, f1: usize, alpha: f32) -> (Option<Quat>, Option<Vec3>) {
        let q = self.rot.as_ref().map(|v| {
            let a = v[f0.min(v.len() - 1)];
            let b = v[f1.min(v.len() - 1)];
            a.slerp(b, alpha)
        });
        let t = self.trans.as_ref().map(|v| {
            let a = v[f0.min(v.len() - 1)];
            let b = v[f1.min(v.len() - 1)];
            a.lerp(b, alpha)
        });
        (q, t)
    }
}

impl PanimClip {
    /// Converts playback time (seconds) into `(frame0, frame1, alpha)`.
    #[allow(dead_code)]
    #[inline]
    pub fn frame_cursor(&self, time_secs: f32) -> (usize, usize, f32) {
        let fc = self.frame_count.max(1) as usize;
        if fc == 1 || self.fps <= 0.0 {
            return (0, 0, 0.0);
        }
        let max_f = (fc - 1) as f32;
        let f = if self.looping {
            let total = fc as f32;
            (time_secs * self.fps).rem_euclid(total)
        } else {
            (time_secs * self.fps).clamp(0.0, max_f)
        };
        let f0 = (f.floor() as usize) % fc;
        let f1 = if self.looping { (f0 + 1) % fc } else { (f0 + 1).min(fc - 1) };
        let alpha = f - f.floor();
        (f0, f1, alpha)
    }
}

fn rd_u16(b: &[u8], o: &mut usize) -> Result<u16, String> {
    if *o + 2 > b.len() {
        return Err("unexpected EOF reading u16".into());
    }
    let v = u16::from_le_bytes([b[*o], b[*o + 1]]);
    *o += 2;
    Ok(v)
}

fn rd_u32(b: &[u8], o: &mut usize) -> Result<u32, String> {
    if *o + 4 > b.len() {
        return Err("unexpected EOF reading u32".into());
    }
    let v = u32::from_le_bytes([b[*o], b[*o + 1], b[*o + 2], b[*o + 3]]);
    *o += 4;
    Ok(v)
}

fn rd_f32(b: &[u8], o: &mut usize) -> Result<f32, String> {
    Ok(f32::from_bits(rd_u32(b, o)?))
}

/// Parses a binary `.panim` file emitted by `tools/intimacy/compile_pack.py`.
pub fn parse_panim(data: &[u8]) -> Result<PanimClip, String> {
    if data.len() < 32 || &data[0..4] != PANIM_MAGIC {
        return Err("invalid PANM header".into());
    }
    let mut o = 4usize;
    let version = rd_u16(data, &mut o)?;
    if version != PANIM_VERSION {
        return Err(format!("unsupported panim version {version}"));
    }
    let flags = rd_u16(data, &mut o)?;
    let fps = rd_f32(data, &mut o)?;
    let frame_count = rd_u32(data, &mut o)?;
    let actor_count = rd_u16(data, &mut o)? as usize;
    let _res = rd_u16(data, &mut o)?;
    let _total_tracks = rd_u32(data, &mut o)?;
    let duration = rd_f32(data, &mut o)?;
    let _res2 = rd_u32(data, &mut o)?;

    if frame_count == 0 || frame_count > 100_000 || actor_count == 0 || actor_count > 4 {
        return Err(format!("invalid panim counts: frames={frame_count}, actors={actor_count}"));
    }

    let mut actors = Vec::with_capacity(actor_count);
    for _ in 0..actor_count {
        let ox = rd_f32(data, &mut o)?;
        let oy = rd_f32(data, &mut o)?;
        let oz = rd_f32(data, &mut o)?;
        let yaw = rd_f32(data, &mut o)?;
        let track_count = rd_u16(data, &mut o)? as usize;
        let rig_kind = rd_u16(data, &mut o)?;
        let _r0 = rd_u32(data, &mut o)?;
        let _r1 = rd_u32(data, &mut o)?;
        let _r2 = rd_u32(data, &mut o)?;

        let mut tracks = Vec::with_capacity(track_count);
        for _ in 0..track_count {
            let bone_hash = rd_u32(data, &mut o)?;
            if o + 4 > data.len() {
                return Err("unexpected EOF in track header".into());
            }
            let channels = data[o];
            o += 4;
            let rot = if channels & 1 != 0 {
                let mut v = Vec::with_capacity(frame_count as usize);
                for _ in 0..frame_count {
                    let x = rd_f32(data, &mut o)?;
                    let y = rd_f32(data, &mut o)?;
                    let z = rd_f32(data, &mut o)?;
                    let w = rd_f32(data, &mut o)?;
                    v.push(Quat::new(x, y, z, w).normalize());
                }
                Some(v)
            } else {
                None
            };
            let trans = if channels & 2 != 0 {
                let mut v = Vec::with_capacity(frame_count as usize);
                for _ in 0..frame_count {
                    let x = rd_f32(data, &mut o)?;
                    let y = rd_f32(data, &mut o)?;
                    let z = rd_f32(data, &mut o)?;
                    v.push(Vec3::new(x, y, z));
                }
                Some(v)
            } else {
                None
            };
            tracks.push(BoneTrack { bone_hash, rot, trans });
        }
        actors.push(ActorClip {
            root_offset: Vec3::new(ox, oy, oz),
            root_yaw: yaw,
            rig_kind,
            tracks,
        });
    }

    Ok(PanimClip {
        fps,
        frame_count,
        looping: (flags & 1) != 0,
        duration,
        actors,
    })
}

/// Resolves the packs directory: `BBC_INTIMACY_PACKS` env var, or `<exe_dir>/../mods/intimacy/packs`.
pub fn packs_dir() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("BBC_INTIMACY_PACKS") {
        let p = PathBuf::from(v.trim());
        if p.is_dir() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let parent = exe.parent()?.parent()?;
    let p = parent.join("mods").join("intimacy").join("packs");
    if p.is_dir() {
        return Some(p);
    }
    None
}

/// Minimal zero-dependency extractor for string fields inside a flat JSON object slice.
fn json_str_field(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let rest = &obj[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in after[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn json_f32_field(obj: &str, key: &str) -> Option<f32> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let rest = &obj[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let end = after.find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | 'e' | 'E')).unwrap_or(after.len());
    after[..end].parse::<f32>().ok()
}

fn json_vec3_field(obj: &str, key: &str) -> Option<Vec3> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let rest = &obj[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('[') {
        return None;
    }
    let close = after.find(']')?;
    let mut vals = [0.0f32; 3];
    let mut count = 0usize;
    for part in after[1..close].split(',') {
        if count >= 3 {
            return None;
        }
        vals[count] = part.trim().parse::<f32>().ok()?;
        count += 1;
    }
    if count == 3 { Some(Vec3::new(vals[0], vals[1], vals[2])) } else { None }
}

/// Splits top-level `{ ... }` objects inside the `"stages": [ ... ]` array.
fn split_stage_objects(manifest: &str) -> Vec<&str> {
    let Some(sp) = manifest.find("\"stages\"") else { return Vec::new() };
    let rest = &manifest[sp..];
    let Some(lb) = rest.find('[') else { return Vec::new() };
    let arr = &rest[lb + 1..];
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    let mut in_str = false;
    let mut esc = false;
    for (idx, b) in arr.bytes().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start.take() {
                        out.push(&arr[s..=idx]);
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
    }
    out
}

/// Loads one pack folder (`pack.json` + referenced `.panim` files).
pub fn load_pack_dir(dir: &Path) -> Result<AnimPack, String> {
    let manifest_path = dir.join("pack.json");
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
    let id = json_str_field(&text, "id")
        .unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
    let name = json_str_field(&text, "name").unwrap_or_else(|| id.clone());
    let anchor_type = json_str_field(&text, "anchor_type").unwrap_or_else(|| "bed".to_owned());

    let mut stages = Vec::new();
    for obj in split_stage_objects(&text) {
        let Some(file) = json_str_field(obj, "file") else { continue };
        let panim_path = dir.join(&file);
        let bytes = fs::read(&panim_path)
            .map_err(|e| format!("reading {}: {e}", panim_path.display()))?;
        let mut clip = parse_panim(&bytes)?;
        if let Some(off0) = json_vec3_field(obj, "actor0_offset") {
            if let Some(a0) = clip.actors.get_mut(0) {
                a0.root_offset = a0.root_offset.add(off0);
            }
        }
        if let Some(off1) = json_vec3_field(obj, "actor1_offset") {
            if let Some(a1) = clip.actors.get_mut(1) {
                a1.root_offset = a1.root_offset.add(off1);
            }
        }
        if let Some(yaw0_deg) = json_f32_field(obj, "actor0_yaw_deg") {
            if let Some(a0) = clip.actors.get_mut(0) {
                a0.root_yaw += yaw0_deg.to_radians();
            }
        }
        if let Some(yaw1_deg) = json_f32_field(obj, "actor1_yaw_deg") {
            if let Some(a1) = clip.actors.get_mut(1) {
                a1.root_yaw += yaw1_deg.to_radians();
            }
        }
        let sid = json_str_field(obj, "id").unwrap_or_else(|| file.clone());
        let label = json_str_field(obj, "label").unwrap_or_else(|| sid.clone());
        let default_speed = json_f32_field(obj, "default_speed").unwrap_or(1.0).clamp(0.25, 3.0);
        let penis_bend_deg = json_f32_field(obj, "penis_bend_deg").unwrap_or(0.0).clamp(-45.0, 45.0);
        let default_oral = {
            let sid_l = sid.to_ascii_lowercase();
            let lbl_l = label.to_ascii_lowercase();
            if sid_l.contains("oral") || lbl_l.contains("oral") || sid_l.contains("blowjob") || lbl_l.contains("blowjob") {
                1.0
            } else {
                0.0
            }
        };
        let oral_mouth_open = json_f32_field(obj, "oral_mouth_open").unwrap_or(default_oral).clamp(0.0, 1.5);
        let strip = match json_str_field(obj, "strip").as_deref() {
            Some("none") => StripLevel::None,
            Some("bottoms") => StripLevel::BottomsOnly,
            Some("bikini") => StripLevel::Bikini,
            Some("top") => StripLevel::Top,
            _ => StripLevel::Full,
        };
        stages.push(Stage { id: sid, label, default_speed, strip, penis_bend_deg, oral_mouth_open, clip });
    }
    if stages.is_empty() {
        return Err(format!("{}: no valid stages loaded", manifest_path.display()));
    }
    Ok(AnimPack { id, name, anchor_type, stages })
}

/// Loads all external packs from `packs_dir()`, falling back to the built-in 4-stage test pack
/// if no external packs exist on disk yet.
pub fn load_all_packs() -> Vec<AnimPack> {
    let mut packs = Vec::new();
    if let Some(dir) = packs_dir() {
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir() && p.join("pack.json").is_file())
                .collect();
            dirs.sort();
            for p in dirs {
                match load_pack_dir(&p) {
                    Ok(pack) => {
                        tracing::info!(
                            "intimacy: loaded pack '{}' ({} stages) from {}",
                            pack.id,
                            pack.stages.len(),
                            p.display()
                        );
                        packs.push(pack);
                    }
                    Err(e) => tracing::warn!("intimacy: skipped pack {}: {e}", p.display()),
                }
            }
        }
    }
    if packs.is_empty() {
        packs.push(builtin_sample_pack());
    } else {
        // Put `mandy_bedroom_core` first so Billyy's 11-position bedroom pack is default Pack 0.
        packs.sort_by_key(|p| if p.id == "mandy_bedroom_core" { 0u8 } else { 1u8 });
    }
    packs
}

/// Built-in 4-stage procedural verification pack so the Runtime Skeleton Pose Driver,
/// stage switcher, speed control, undressing, camera, and Mandy sink trigger work out of the box
/// and can be replaced immediately by dropping Blender `.panim` packs into `mods/intimacy/packs/`.
pub fn builtin_sample_pack() -> AnimPack {
    let fps = 30.0f32;
    let frames = 60usize;
    let pi = std::f32::consts::PI;

    let make_stage = |id: &str,
                      label: &str,
                      amp: f32,
                      p0: f32,
                      p1: f32,
                      arm: f32,
                      o0: Vec3,
                      y0: f32,
                      o1: Vec3,
                      y1: f32,
                      strip: StripLevel|
     -> Stage {
        let mut a0_pelv_r = Vec::with_capacity(frames);
        let mut a0_pelv_t = Vec::with_capacity(frames);
        let mut a0_spine = Vec::with_capacity(frames);
        let mut a0_head = Vec::with_capacity(frames);
        let mut a0_la = Vec::with_capacity(frames);
        let mut a0_ra = Vec::with_capacity(frames);

        let mut a1_pelv_r = Vec::with_capacity(frames);
        let mut a1_pelv_t = Vec::with_capacity(frames);
        let mut a1_spine = Vec::with_capacity(frames);
        let mut a1_head = Vec::with_capacity(frames);
        let mut a1_la = Vec::with_capacity(frames);
        let mut a1_ra = Vec::with_capacity(frames);

        let ax = Vec3::new(1.0, 0.0, 0.0);
        for f in 0..frames {
            let ph = 2.0 * pi * (f as f32) / (frames as f32);
            let (s, c) = ph.sin_cos();
            a0_pelv_r.push(Quat::from_axis_angle(ax, p0 + 0.08 * s));
            a0_pelv_t.push(Vec3::new(0.0, amp * s, 0.03 * c));
            a0_spine.push(Quat::from_axis_angle(ax, 0.12 + 0.06 * s));
            a0_head.push(Quat::from_axis_angle(ax, -0.15 + 0.05 * c));
            a0_la.push(Quat::from_axis_angle(ax, arm + 0.05 * s));
            a0_ra.push(Quat::from_axis_angle(ax, arm - 0.05 * s));

            a1_pelv_r.push(Quat::from_axis_angle(ax, p1 - 0.10 * s));
            a1_pelv_t.push(Vec3::new(0.0, -amp * s, 0.04 * c));
            a1_spine.push(Quat::from_axis_angle(ax, -0.10 - 0.06 * s));
            a1_head.push(Quat::from_axis_angle(ax, 0.18 + 0.07 * s));
            a1_la.push(Quat::from_axis_angle(ax, arm * 0.8 + 0.06 * c));
            a1_ra.push(Quat::from_axis_angle(ax, arm * 0.8 - 0.06 * c));
        }

        let h_pelv = joaat32("SKEL_Pelvis");
        let h_sp2 = joaat32("SKEL_Spine2");
        let h_head = joaat32("SKEL_Head");
        let h_la = joaat32("SKEL_L_UpperArm");
        let h_ra = joaat32("SKEL_R_UpperArm");

        Stage {
            id: id.to_owned(),
            label: label.to_owned(),
            default_speed: 1.0,
            strip,
            penis_bend_deg: 0.0,
            oral_mouth_open: 0.0,
            clip: PanimClip {
                fps,
                frame_count: frames as u32,
                looping: true,
                duration: (frames as f32) / fps,
                actors: vec![
                    ActorClip {
                        root_offset: o0,
                        root_yaw: y0,
                        rig_kind: 0,
                        tracks: vec![
                            BoneTrack { bone_hash: h_pelv, rot: Some(a0_pelv_r), trans: Some(a0_pelv_t) },
                            BoneTrack { bone_hash: h_sp2, rot: Some(a0_spine), trans: None },
                            BoneTrack { bone_hash: h_head, rot: Some(a0_head), trans: None },
                            BoneTrack { bone_hash: h_la, rot: Some(a0_la), trans: None },
                            BoneTrack { bone_hash: h_ra, rot: Some(a0_ra), trans: None },
                        ],
                    },
                    ActorClip {
                        root_offset: o1,
                        root_yaw: y1,
                        rig_kind: 1,
                        tracks: vec![
                            BoneTrack { bone_hash: h_pelv, rot: Some(a1_pelv_r), trans: Some(a1_pelv_t) },
                            BoneTrack { bone_hash: h_sp2, rot: Some(a1_spine), trans: None },
                            BoneTrack { bone_hash: h_head, rot: Some(a1_head), trans: None },
                            BoneTrack { bone_hash: h_la, rot: Some(a1_la), trans: None },
                            BoneTrack { bone_hash: h_ra, rot: Some(a1_ra), trans: None },
                        ],
                    },
                ],
            },
        }
    };

    AnimPack {
        id: "mandy_bedroom_core".to_owned(),
        name: "Mandy Bedroom Core (Built-in Test Pack)".to_owned(),
        anchor_type: "bed".to_owned(),
        stages: vec![
            make_stage(
                "stage0_foreplay",
                "Foreplay Embrace",
                0.02,
                0.05,
                -0.05,
                0.45,
                Vec3::new(0.0, -0.28, 0.0),
                0.0,
                Vec3::new(0.0, 0.28, 0.0),
                pi,
                StripLevel::Top,
            ),
            make_stage(
                "stage1_position_a",
                "Position A (Missionary Slot)",
                0.06,
                0.25,
                -0.20,
                0.55,
                Vec3::new(0.0, -0.18, 0.0),
                0.0,
                Vec3::new(0.0, 0.18, 0.0),
                pi,
                StripLevel::Full,
            ),
            make_stage(
                "stage2_position_b",
                "Position B (Rear Slot)",
                0.07,
                0.18,
                0.30,
                0.40,
                Vec3::new(0.0, -0.32, 0.0),
                0.0,
                Vec3::new(0.0, 0.08, 0.0),
                0.0,
                StripLevel::Full,
            ),
            make_stage(
                "stage3_position_c",
                "Position C (Top Slot)",
                0.06,
                -0.22,
                0.20,
                0.35,
                Vec3::new(0.0, 0.0, 0.0),
                0.0,
                Vec3::new(0.0, 0.05, 0.15),
                pi,
                StripLevel::Full,
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panim_round_trip_binary_parser() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"PANM");
        buf.extend_from_slice(&1u16.to_le_bytes()); // version
        buf.extend_from_slice(&1u16.to_le_bytes()); // looping
        buf.extend_from_slice(&30.0f32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes()); // 2 frames
        buf.extend_from_slice(&1u16.to_le_bytes()); // 1 actor
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes()); // 1 track
        buf.extend_from_slice(&(1.0f32 / 30.0).to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        // ActorHeader (32 bytes)
        for f in [0.1f32, -0.2, 0.3, 1.5] {
            buf.extend_from_slice(&f.to_le_bytes());
        }
        buf.extend_from_slice(&1u16.to_le_bytes()); // 1 track
        buf.extend_from_slice(&1u16.to_le_bytes()); // female
        buf.extend_from_slice(&[0u8; 12]);
        // TrackHeader (8 bytes): SKEL_Head, rot+trans
        buf.extend_from_slice(&0x34C5_3E77u32.to_le_bytes());
        buf.extend_from_slice(&[3u8, 0, 0, 0]);
        // 2 quats + 2 vec3
        for q in [[0.0f32, 0.0, 0.0, 1.0], [0.0, 0.0, 0.70710677, 0.70710677]] {
            for v in q {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
        for t in [[0.0f32, 0.0, 0.0], [0.0, 0.5, 0.0]] {
            for v in t {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }

        let clip = parse_panim(&buf).expect("parse_panim");
        assert_eq!(clip.frame_count, 2);
        assert_eq!(clip.actors.len(), 1);
        assert_eq!(clip.actors[0].tracks[0].bone_hash, 0x34C5_3E77);
        let (q, t) = clip.actors[0].tracks[0].sample(0, 1, 0.5);
        assert!(q.is_some());
        assert!((t.unwrap().y - 0.25).abs() < 1e-5);
    }

    #[test]
    fn json_manifest_stage_splitter_works() {
        let sample = r#"{
            "id": "demo",
            "name": "Demo Pack",
            "stages": [
                { "id": "s0", "label": "Stage 0", "file": "s0.panim", "default_speed": 1.25, "strip": "top", "actor1_offset": [0.05, -0.10, 0.04], "penis_bend_deg": 10.0 },
                { "id": "s1", "label": "Stage 1", "file": "s1.panim", "strip": "full" }
            ]
        }"#;
        let objs = split_stage_objects(sample);
        assert_eq!(objs.len(), 2);
        assert_eq!(json_str_field(objs[0], "file").as_deref(), Some("s0.panim"));
        assert_eq!(json_f32_field(objs[0], "default_speed"), Some(1.25));
        assert_eq!(json_f32_field(objs[0], "penis_bend_deg"), Some(10.0));
        assert_eq!(json_vec3_field(objs[0], "actor1_offset"), Some(Vec3::new(0.05, -0.10, 0.04)));
        assert_eq!(json_vec3_field(objs[1], "actor1_offset"), None);
        assert_eq!(json_str_field(objs[1], "strip").as_deref(), Some("full"));
    }
}
