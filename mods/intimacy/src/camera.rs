//! Scene camera controller hooking `camManager::PropagateFrame` (`0x00F5_1CB0`).
//!
//! Zero hook conflict with `first-person` (which hooks `camManager::Update` at `0x00C6_C630`
//! and its call site at `0x00C6_CB20`). When no scene is active or camera mode is `Game`,
//! this hook passes straight through untouched.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

use crate::math::{Vec3, joaat32, pack_world_pos};
use crate::rva::{entity_bone_world_pos, is_ped_live, is_valid_ptr};

/// `camFrame` offsets (verified in `bbc-mods/mods/first-person/src/lib.rs`).
const F_RIGHT: usize = 0x00;
const F_FORWARD: usize = 0x10;
const F_UP: usize = 0x20;
const F_POS: usize = 0x30;
const F_FOV: usize = 0x50;
const F_NEAR: usize = 0x54;

const SKEL_HEAD: u32 = 0x34C5_3E77;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CamMode {
    Game = 0,
    Orbit = 1,
    Actor0Pov = 2,
    Actor1Pov = 3,
    CinematicSide = 4,
}

impl CamMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Orbit,
            2 => Self::Actor0Pov,
            3 => Self::Actor1Pov,
            4 => Self::CinematicSide,
            _ => Self::Game,
        }
    }

    pub fn next(self) -> Self {
        Self::from_u8(((self as u8) + 1) % 5)
    }

    pub fn label(self) -> String {
        match self {
            Self::Game => "Game Camera".to_string(),
            Self::Orbit => "Scene Free Orbit".to_string(),
            Self::Actor0Pov => {
                POV_LABELS
                    .lock()
                    .ok()
                    .filter(|l| !l.0.is_empty())
                    .map(|l| l.0.clone())
                    .unwrap_or_else(|| "Jason POV".to_string())
            }
            Self::Actor1Pov => {
                POV_LABELS
                    .lock()
                    .ok()
                    .filter(|l| !l.1.is_empty())
                    .map(|l| l.1.clone())
                    .unwrap_or_else(|| "Mandy POV".to_string())
            }
            Self::CinematicSide => "Cinematic Close-Up".to_string(),
        }
    }
}

static POV_LABELS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// Sets the dynamic POV camera labels shown when cycling camera modes (e.g. `"Jason POV"` / `"Mandy POV"`
/// or `"Raul POV"` / `"Lucia POV"`).
pub fn set_pov_labels(actor0_pov: &str, actor1_pov: &str) {
    if let Ok(mut l) = POV_LABELS.lock() {
        l.0.clear();
        l.0.push_str(actor0_pov);
        l.1.clear();
        l.1.push_str(actor1_pov);
    }
}

pub static ORIG_PROPAGATE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ENABLED: AtomicBool = AtomicBool::new(true);
static MODE: AtomicU8 = AtomicU8::new(CamMode::Orbit as u8);

static ANCHOR_X: AtomicU32 = AtomicU32::new(0);
static ANCHOR_Y: AtomicU32 = AtomicU32::new(0);
static ANCHOR_Z: AtomicU32 = AtomicU32::new(0);
static ANCHOR_YAW: AtomicU32 = AtomicU32::new(0);
static ACTOR0_PED: AtomicUsize = AtomicUsize::new(0);
static ACTOR1_PED: AtomicUsize = AtomicUsize::new(0);

static ORBIT_YAW: AtomicU32 = AtomicU32::new(0x3F49_0FDB); // ~0.785 rad (45 deg)
static ORBIT_PITCH: AtomicU32 = AtomicU32::new(0x3E4C_CCCD); // ~0.20 rad
static ORBIT_DIST: AtomicU32 = AtomicU32::new(0x3F93_3333); // 1.15 m default
static INDOORS: AtomicBool = AtomicBool::new(false);
static CAM_FWD_X: AtomicU32 = AtomicU32::new(0);
static CAM_FWD_Y: AtomicU32 = AtomicU32::new(0x3F80_0000); // (0, 1) default

/// Updates the live camera anchor when the player repositions/rotates the whole scene.
/// Compensates `ORBIT_YAW` by `-delta_yaw` so the Free Orbit camera stays steady in world space
/// while the player watches the couple rotate to line up with beds/furniture.
pub fn update_anchor(anchor: Vec3, anchor_yaw: f32) {
    let old_yaw = f32::from_bits(ANCHOR_YAW.swap(anchor_yaw.to_bits(), Ordering::Relaxed));
    let dyaw = anchor_yaw - old_yaw;
    if dyaw.is_finite() && dyaw.abs() > 1e-6 {
        let cur_orbit = f32::from_bits(ORBIT_YAW.load(Ordering::Relaxed));
        ORBIT_YAW.store((cur_orbit - dyaw).to_bits(), Ordering::Relaxed);
    }
    ANCHOR_X.store(anchor.x.to_bits(), Ordering::Relaxed);
    ANCHOR_Y.store(anchor.y.to_bits(), Ordering::Relaxed);
    ANCHOR_Z.store(anchor.z.to_bits(), Ordering::Relaxed);
}

/// Returns the current camera's horizontal `(right, forward)` unit vectors in world XY space
/// so scene positioning moves intuitively left/right/forward/back relative to the player's view.
pub fn horizontal_basis() -> (Vec3, Vec3) {
    let fx = f32::from_bits(CAM_FWD_X.load(Ordering::Relaxed));
    let fy = f32::from_bits(CAM_FWD_Y.load(Ordering::Relaxed));
    let len = (fx * fx + fy * fy).sqrt();
    let fwd = if len > 1e-4 && fx.is_finite() && fy.is_finite() {
        Vec3::new(fx / len, fy / len, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    // Right-handed Z-up: right = fwd x (0, 0, 1) = (fwd.y, -fwd.x, 0)
    let right = Vec3::new(fwd.y, -fwd.x, 0.0);
    (right, fwd)
}

fn record_cam_fwd(fwd: Vec3) {
    let len = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
    if len > 1e-4 && fwd.x.is_finite() && fwd.y.is_finite() {
        CAM_FWD_X.store((fwd.x / len).to_bits(), Ordering::Relaxed);
        CAM_FWD_Y.store((fwd.y / len).to_bits(), Ordering::Relaxed);
    }
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn mode() -> CamMode {
    CamMode::from_u8(MODE.load(Ordering::Relaxed))
}

pub fn cycle_mode() -> CamMode {
    let next = mode().next();
    MODE.store(next as u8, Ordering::Relaxed);
    next
}

pub fn adjust_orbit(dyaw: f32, dpitch: f32, ddist: f32) {
    let yaw = f32::from_bits(ORBIT_YAW.load(Ordering::Relaxed)) + dyaw;
    let pitch = (f32::from_bits(ORBIT_PITCH.load(Ordering::Relaxed)) + dpitch).clamp(-0.65, 1.35);
    let max_d = if INDOORS.load(Ordering::Relaxed) { 1.60 } else { 4.5 };
    let dist = (f32::from_bits(ORBIT_DIST.load(Ordering::Relaxed)) + ddist).clamp(0.45, max_d);
    ORBIT_YAW.store(yaw.to_bits(), Ordering::Relaxed);
    ORBIT_PITCH.store(pitch.to_bits(), Ordering::Relaxed);
    ORBIT_DIST.store(dist.to_bits(), Ordering::Relaxed);
}

pub fn set_scene(active: bool, anchor: Vec3, anchor_yaw: f32, actor0: usize, actor1: usize) {
    let indoors = active
        && (crate::mandy_sink::is_in_mandy_house(anchor) || crate::bootycall::is_in_any_safehouse(anchor));
    ANCHOR_X.store(anchor.x.to_bits(), Ordering::Relaxed);
    ANCHOR_Y.store(anchor.y.to_bits(), Ordering::Relaxed);
    ANCHOR_Z.store(anchor.z.to_bits(), Ordering::Relaxed);
    ANCHOR_YAW.store(anchor_yaw.to_bits(), Ordering::Relaxed);
    ACTOR0_PED.store(actor0, Ordering::Relaxed);
    ACTOR1_PED.store(actor1, Ordering::Relaxed);
    INDOORS.store(indoors, Ordering::Relaxed);
    if active {
        let default_dist: f32 = if indoors { 1.15 } else { 1.80 };
        ORBIT_DIST.store(default_dist.to_bits(), Ordering::Relaxed);
    }
    ACTIVE.store(active, Ordering::Release);
}

unsafe fn write_cam_frame(frame: usize, pos: Vec3, target: Vec3, fov: f32, near: f32) {
    let fwd = target.sub(pos).normalize();
    record_cam_fwd(fwd);
    let world_up = Vec3::new(0.0, 0.0, 1.0);
    let mut right = fwd.cross(world_up);
    if right.len_sq() < 1e-4 {
        right = Vec3::new(1.0, 0.0, 0.0);
    } else {
        right = right.normalize();
    }
    let up = right.cross(fwd).normalize();
    let packed = pack_world_pos(pos);

    unsafe {
        std::ptr::write_unaligned((frame + F_RIGHT) as *mut [f32; 4], [right.x, right.y, right.z, 0.0]);
        std::ptr::write_unaligned((frame + F_FORWARD) as *mut [f32; 4], [fwd.x, fwd.y, fwd.z, 0.0]);
        std::ptr::write_unaligned((frame + F_UP) as *mut [f32; 4], [up.x, up.y, up.z, 0.0]);
        std::ptr::write_unaligned((frame + F_POS) as *mut [u32; 4], packed);
        std::ptr::write_unaligned((frame + F_FOV) as *mut f32, fov);
        std::ptr::write_unaligned((frame + F_NEAR) as *mut f32, near);
    }
}

/// Detour of `camManager::PropagateFrame(camFrame*)`.
pub extern "C" fn hook_propagate_frame(frame: usize) {
    if ACTIVE.load(Ordering::Acquire) && is_valid_ptr(frame) {
        let m = mode();
        if !ENABLED.load(Ordering::Relaxed) || m == CamMode::Game {
            if let Some(f) = unsafe { crate::rva::rd::<[f32; 3]>(frame + F_FORWARD) } {
                record_cam_fwd(Vec3::new(f[0], f[1], f[2]));
            }
        }
    }
    if ACTIVE.load(Ordering::Acquire) && ENABLED.load(Ordering::Relaxed) && is_valid_ptr(frame) {
        let m = mode();
        if m != CamMode::Game {
            let anchor = Vec3::new(
                f32::from_bits(ANCHOR_X.load(Ordering::Relaxed)),
                f32::from_bits(ANCHOR_Y.load(Ordering::Relaxed)),
                f32::from_bits(ANCHOR_Z.load(Ordering::Relaxed)),
            );
            let ayaw = f32::from_bits(ANCHOR_YAW.load(Ordering::Relaxed));
            let a0 = ACTOR0_PED.load(Ordering::Relaxed);
            let a1 = ACTOR1_PED.load(Ordering::Relaxed);
            // Jitter-free `.panim` pelvis midpoint from `skeleton.rs` (computed directly from
            // `st.anchor` in actor Z-up space — never chases Mandy's mission walk/CPed matrix).
            let look_center = crate::skeleton::scene_look_center()
                .unwrap_or_else(|| Vec3::new(anchor.x, anchor.y, anchor.z - 0.15));
            let indoors = INDOORS.load(Ordering::Relaxed);

            match m {
                CamMode::Orbit => {
                    // Clean baseline 360° free orbit camera (Mouse / Scroll / Controller Right Stick /
                    // LT-RT / IJKL / OP) — completely independent of Pipework's `MANDY [LT]` camera.
                    let yaw = ayaw + f32::from_bits(ORBIT_YAW.load(Ordering::Relaxed));
                    let pitch = f32::from_bits(ORBIT_PITCH.load(Ordering::Relaxed));
                    let dist = f32::from_bits(ORBIT_DIST.load(Ordering::Relaxed));
                    let cp = pitch.cos();
                    let offset = Vec3::new(yaw.sin() * cp * dist, yaw.cos() * cp * dist, pitch.sin() * dist);
                    let mut pos = look_center.add(offset);
                    if indoors {
                        // Only clamp to Mandy's kitchen walls when the scene anchor is actually in her kitchen
                        // (never yank the camera if F8 is triggered in Mandy's bedroom or driveway).
                        let in_kitchen = anchor.x >= -2213.2
                            && anchor.x <= -2207.5
                            && anchor.y >= -5454.5
                            && anchor.y <= -5450.5;
                        if in_kitchen {
                            pos.x = pos.x.clamp(-2213.0, -2207.5);
                            pos.y = pos.y.clamp(-5454.25, -5450.5);
                        } else if crate::bootycall::is_in_any_safehouse(anchor) {
                            // Keep orbit tightly framed inside safehouse room walls around the anchor.
                            let dx = pos.x - anchor.x;
                            let dy = pos.y - anchor.y;
                            let r2 = dx * dx + dy * dy;
                            let max_r = 1.55f32;
                            if r2 > max_r * max_r {
                                let s = max_r / r2.sqrt();
                                pos.x = anchor.x + dx * s;
                                pos.y = anchor.y + dy * s;
                            }
                        }
                        pos.z = pos.z.clamp(anchor.z - 0.50, anchor.z + 1.25);
                    }
                    unsafe { write_cam_frame(frame, pos, look_center, 52.0, 0.08) };
                }
                CamMode::Actor0Pov => {
                    if is_ped_live(a0) && is_ped_live(a1) {
                        let eye = entity_bone_world_pos(a0, SKEL_HEAD).unwrap_or(look_center);
                        let tgt = entity_bone_world_pos(a1, joaat32("SKEL_Spine3")).unwrap_or(look_center);
                        let fwd = tgt.sub(eye).normalize();
                        let pos = eye.add(fwd.scale(0.11));
                        unsafe { write_cam_frame(frame, pos, tgt, 65.0, 0.06) };
                    }
                }
                CamMode::Actor1Pov => {
                    if is_ped_live(a0) && is_ped_live(a1) {
                        let eye = entity_bone_world_pos(a1, SKEL_HEAD).unwrap_or(look_center);
                        let tgt = entity_bone_world_pos(a0, joaat32("SKEL_Head")).unwrap_or(look_center);
                        let fwd = tgt.sub(eye).normalize();
                        let pos = eye.add(fwd.scale(0.11));
                        unsafe { write_cam_frame(frame, pos, tgt, 65.0, 0.06) };
                    }
                }
                CamMode::CinematicSide => {
                    let scale = if indoors { 0.72 } else { 1.0 };
                    let side = Vec3::new(1.35 * scale, 0.35 * scale, 0.30 * scale).rotate_z(ayaw);
                    let mut pos = look_center.add(side);
                    pos.z = pos.z.clamp(anchor.z - 0.55, anchor.z + 1.25);
                    unsafe { write_cam_frame(frame, pos, look_center, 42.0, 0.08) };
                }
                CamMode::Game => {}
            }
        }
    }

    let orig_addr = ORIG_PROPAGATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "C" fn(usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(frame);
    }
}
