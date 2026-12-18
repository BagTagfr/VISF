//! Runtime Skeleton Pose Driver hooking `crSkeleton::Update` (`0x04DA_4DB0`).
//!
//! Verified `crSkeleton` layout (`game_scarlett_master.exe` 1.0.2.1):
//! - `[skel + 0x00]` = `pose_buf: *mut u8`
//! - `[skel + 0x08]` = `parent_mtx: *mut Mat34V` (entity world matrix)
//! - `[skel + 0x18]` = `part0: *const crSkeletonData` (`+0x28` = `0x50`-byte bone records, `+0x6C` = `u16` count)
//! - `[skel + 0x1D0]` = `part0_bone_count: i32`
//! - `[skel + 0x1D4]` = `total_bone_count: i32`
//! - `[skel + 0x1D8]` = `active_slots: i32` (`N`)
//! - `pose_buf + 0x00 .. N*0x30` = LOCAL bind-pose delta records `{ quat_delta[4], trans_delta[4], scale_delta[4] }`
//! - `pose_buf + 0x60*N + 0x30 + bone_idx*2` = `i16 remap_table[total_bone_count]`
//!
//! For each active actor (`Jason` = actor 0, `Mandy` = actor 1), we write exact local deltas for
//! every animated `SKEL_*` track in the active `.panim` stage (with smooth 0.35 s cross-fade on
//! stage changes), leave `FB_*` facial and `SEC_*` breast-physics bones untouched, lock the actor's
//! world matrix to the shared scene anchor, and then call the original `crSkeleton::Update(skel)`
//! so RAGE's own SIMD pass composes all 596/560 bones straight into GPU skinning.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::math::{Quat, Vec3, joaat32, pack_world_pos};
use crate::pack::{ActorClip, OralRole};
use crate::rva::{
    ENT_FWD_OFF, ENT_POS_OFF, ENT_RIGHT_OFF, ENT_UP_OFF, RVA_COMPUTE_BONE_OBJ, RVA_SMH_COMPUTE_BBOX,
    RVA_SMH_PACK_BBOX, base, bone_index_from_tag, entity_skeleton, is_ped_live, is_valid_ptr, rd,
};

pub static ORIG_SKEL_UPDATE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_POSE_UPDATE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SMH_UPDATE_BBOX: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SMH_BUILD_SIM_DISPATCH: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SECMO_SYNC_NODE_FLAGS: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SECMO_INIT_NODE_FLAGS: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_EXPR_PROCESS_ALL: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ERECT_ENABLED: AtomicBool = AtomicBool::new(true);
static BREAST_PHYSICS_ENABLED: AtomicBool = AtomicBool::new(true);
static BUTT_PHYSICS_ENABLED: AtomicBool = AtomicBool::new(true);
static ACTOR_PED: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static ACTOR_SKEL: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static ACTOR_HEAD_IDX: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];
static ACTOR_PELVIS_IDX: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];
const MAX_GROOMS_PER_ACTOR: usize = 32;
static ACTIVE_GROOMS: [[AtomicUsize; MAX_GROOMS_PER_ACTOR]; 2] = [
    [const { AtomicUsize::new(0) }; MAX_GROOMS_PER_ACTOR],
    [const { AtomicUsize::new(0) }; MAX_GROOMS_PER_ACTOR],
];
static RESET_GROOMS: [AtomicUsize; MAX_GROOMS_PER_ACTOR * 2] =
    [const { AtomicUsize::new(0) }; MAX_GROOMS_PER_ACTOR * 2];
static ORAL_MOUTH_OPEN_BITS: AtomicU32 = AtomicU32::new(0);
static ORAL_MOUTH_TARGET_W: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
/// Orientation monde du canal bouche (quaternion xyzw), publiée avec `ORAL_MOUTH_TARGET_W`.
static ORAL_MOUTH_TARGET_Q: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0x3F80_0000), // 1.0 = quaternion identité
];
static ORAL_MOUTH_TARGET_VALID: AtomicBool = AtomicBool::new(false);
static ORAL_LOCK_LOG_BUDGET: AtomicU64 = AtomicU64::new(0);
static ORAL_VAGINA_TARGET_W: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
static ORAL_VAGINA_TARGET_VALID: AtomicBool = AtomicBool::new(false);
static MALE_ORAL_TRACK_LOG_BUDGET: AtomicU64 = AtomicU64::new(0);
static POSE_HITS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static UPDATE_HITS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static UNREMAPPED_PARENTS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_HITS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_MISMATCHES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_LOG_BUDGET: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_SIM_SUPPRESSED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_SIM_WAS_ON: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_COL_CLEARED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_SIM_LOG_BUDGET: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SMH_SIM_RESETS: AtomicU64 = AtomicU64::new(0);
static SECMO_SUPPRESSED: AtomicU64 = AtomicU64::new(0);
static EXPR_HITS: AtomicU64 = AtomicU64::new(0);
static EXPR_DOF_MATCHES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static BLEND_ACTIVE: AtomicBool = AtomicBool::new(false);

fn track_active_groom(actor_idx: usize, groom: usize) {
    if groom == 0 || actor_idx >= 2 {
        return;
    }
    let table = &ACTIVE_GROOMS[actor_idx];
    for slot in table {
        if slot.load(Ordering::Acquire) == groom {
            return;
        }
    }
    for slot in table {
        let cur = slot.load(Ordering::Acquire);
        if cur == groom {
            return;
        }
        if cur == 0
            && slot
                .compare_exchange(0, groom, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return;
        }
    }
}

#[inline]
fn find_active_groom_actor(groom: usize) -> Option<usize> {
    if groom == 0 {
        return None;
    }
    for actor_idx in 0..2 {
        if ACTIVE_GROOMS[actor_idx]
            .iter()
            .any(|s| s.load(Ordering::Acquire) == groom)
        {
            return Some(actor_idx);
        }
    }
    None
}

fn active_groom_count(actor_idx: usize) -> usize {
    if actor_idx >= 2 {
        return 0;
    }
    ACTIVE_GROOMS[actor_idx]
        .iter()
        .filter(|s| s.load(Ordering::Acquire) != 0)
        .count()
}

fn arm_post_exit_groom_resets() {
    for table in &ACTIVE_GROOMS {
        for src in table {
            let g = src.swap(0, Ordering::AcqRel);
            if g == 0 {
                continue;
            }
            if RESET_GROOMS.iter().any(|s| s.load(Ordering::Acquire) == g) {
                continue;
            }
            for dst in &RESET_GROOMS {
                if dst
                    .compare_exchange(0, g, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    break;
                }
            }
        }
    }
}

fn take_reset_groom(groom: usize) -> bool {
    if groom == 0 {
        return false;
    }
    for slot in &RESET_GROOMS {
        if slot.load(Ordering::Acquire) == groom
            && slot
                .compare_exchange(groom, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return true;
        }
    }
    false
}

fn clear_groom_tables() {
    for table in &ACTIVE_GROOMS {
        for s in table {
            s.store(0, Ordering::Release);
        }
    }
    for s in &RESET_GROOMS {
        s.store(0, Ordering::Release);
    }
}

/// Verified hand/wrist/finger/foot/toe/limb helper bones (`packs.rpf @ 0x45417010` fr1 & mr1)
/// follow verified digit links. Only unlinked, untracked helpers reset to bind.
const DIGIT_HELPERS: &[&str] = &[
    "BM_L_ToeCrease", "BM_R_ToeCrease", "MH_L_Toe", "MH_R_Toe",
    "MH_L_Finger00", "MH_L_Finger01", "MH_L_Finger01Top", "MH_L_Finger01Bulge",
    "MH_L_Finger10Bulge", "MH_L_Finger10Stretch", "MH_L_Finger10Top", "MH_L_Finger11",
    "MH_L_Finger20Bulge", "MH_L_Finger20Top", "MH_L_Finger21",
    "MH_L_Finger30Bulge", "MH_L_Finger30Top", "MH_L_Finger31",
    "MH_L_Finger40Bulge", "MH_L_Finger40Top", "MH_L_Finger41", "MH_L_HandSide",
    "MH_R_Finger00", "MH_R_Finger01", "MH_R_Finger01Top", "MH_R_Finger01Bulge",
    "MH_R_Finger10Bulge", "MH_R_Finger10Stretch", "MH_R_Finger10Top", "MH_R_Finger11",
    "MH_R_Finger20Bulge", "MH_R_Finger20Top", "MH_R_Finger21",
    "MH_R_Finger30Bulge", "MH_R_Finger30Top", "MH_R_Finger31",
    "MH_R_Finger40Bulge", "MH_R_Finger40Top", "MH_R_Finger41", "MH_R_HandSide",
];

const HELPER_RESET_BONES: &[&str] = &[
    // Feet, heels & toes (clears high-heel/footwear/locomotion expressions on stripped public NPCs)
    "EO_L_Foot", "EO_R_Foot", "EO_L_Toe", "EO_R_Toe",
    "BM_L_Foot", "BM_R_Foot", "BM_L_Metatarsals", "BM_R_Metatarsals",
    "BM_L_Sole", "BM_R_Sole",
    "MH_L_HeelFoot", "MH_R_HeelFoot",
    // Wrist volume helpers (clears phone/bag/idle hand expressions)
    "MH_L_WristVolumeTop", "MH_L_WristVolumeSide", "MH_L_WristVolumeLow",
    "MH_L_WristVolumeIn", "MH_L_WristVolumeOut",
    "MH_R_WristVolumeTop", "MH_R_WristVolumeSide", "MH_R_WristVolumeLow",
    "MH_R_WristVolumeIn", "MH_R_WristVolumeOut",
    // Limb roll, forearm, calf, elbow & knee helpers
    "BM_L_Forearm", "BM_R_Forearm", "BM_L_Calf", "BM_R_Calf",
    "MH_L_ElbowLower", "MH_R_ElbowLower", "MH_L_ElbowUpper", "MH_R_ElbowUpper",
    "MH_L_ElbowCrease", "MH_R_ElbowCrease",
    "MH_L_Knee", "MH_R_Knee", "MH_L_KneeCrease", "MH_R_KneeCrease",
    "MH_L_KneeRear", "MH_R_KneeRear",
    "RB_L_Shoulder01", "RB_L_Shoulder02", "RB_L_Shoulder03",
    "RB_R_Shoulder01", "RB_R_Shoulder02", "RB_R_Shoulder03",
    "RB_L_Thigh01", "RB_L_Thigh02", "RB_L_Thigh03", "RB_L_Hip", "RB_L_ThighRoll",
    "RB_R_Thigh01", "RB_R_Thigh02", "RB_R_Thigh03", "RB_R_Hip", "RB_R_ThighRoll",
];

const SKEL_HEAD_TAG: u32 = 0x34C5_3E77;
/// Verified `joaat32("SKEL_Pelvis")` (`math.rs`).
const SKEL_PELVIS_TAG: u32 = 0x8133_DE19;
/// Verified `bodygenitalsgen_fr1_008` vaginal entrance in `SKEL_Pelvis` local space (`core_restofworld.rpf @ 0xb01010`).
const FR1_VAGINA_IN_PELVIS: Vec3 = Vec3::new(0.1333, 0.0150, 0.0);
const FB_JAW_TAG: u32 = 0x067C_5ECA;
const BM_CHIN_TAG: u32 = 0xFBE4_A1C8;
const BM_L_CHEEK_TAG: u32 = 0x318E_D271;
const BM_R_CHEEK_TAG: u32 = 0x9C2D_2CC4;
const FB_TONGUE01_TAG: u32 = 0x3C4C_3546;
const FB_TONGUE02_TAG: u32 = 0x2A93_91D5;
const FB_TONGUE03_TAG: u32 = 0xE8D0_0E4F;
const PART_CLASS_BODY_HAIR: u32 = 0xA228_CC57;

/// Verified female master skeleton (`packs.rpf @ 0x45417010`) breast physics bone tags.
/// Measured right-handed local axes (`+X` = UP along chest, `+Y` = OUTWARD through nipple, `+Z` = LATERAL).
const BM_L_BREAST_TAG: u32 = 0xDD55_D570;
const SEC_L_FULL_BREAST_TAG: u32 = 0xB9F6_05FE;
const SEC_L_MID_BREAST_TAG: u32 = 0x357C_CAC0;
const BM_R_BREAST_TAG: u32 = 0xEBAC_0423;
const SEC_R_FULL_BREAST_TAG: u32 = 0x9588_B38E;
const SEC_R_MID_BREAST_TAG: u32 = 0xC20A_F69B;

/// Verified female master skeleton (`packs.rpf @ 0x45417010`) buttock/glute physics bone tags.
/// Measured right-handed local axes (`+X` = DOWN, `+Y` = FORWARD so `-Y` = outward through cheek, `+Z` = RIGHT).
const BM_PELVIS_TAG: u32 = 0x4919_FB05;
const BM_PELVIS_REAR_TAG: u32 = 0x3AC8_C682;
const BM_L_BUTT_TAG: u32 = 0xB2A7_CDA2;
const MH_L_BUTT_TAG: u32 = 0x3082_960E;
const BM_R_BUTT_TAG: u32 = 0x3BCC_5A51;
const MH_R_BUTT_TAG: u32 = 0xA6CB_B422;

/// Measured `bodygenitalsgen_mr1_000_regular_ws00_full.#dr` (`core_restofworld.rpf @ 0xb23010`)
/// 6-bone penis chain: `(joaat32_hash, base_z_lift_deg, s_delta_xyz, takes_user_bend)`.
/// In `MH_C_PenisBase`'s parent (`SKEL_Pelvis`) space, `+X` = down, `+Y` = forward, `+Z` = right,
/// so positive rotation around `+Z` lifts the shaft forward and upward cleanly in the sagittal plane.
/// Because `MH_C_PenisBase -> 01 -> 02 -> 03 -> Head -> Tip` is a parent-child chain whose scales
/// multiply cumulatively in `rebuild_object_matrices_exact`, apply uniform erect length/girth scale
/// ONLY on `MH_C_PenisBase` (`[1.45, 1.15, 1.15]` -> ~15.7 cm natural erect shaft, uniform girth)
/// and keep children at `[1.0, 1.0, 1.0]` so the shaft/head never balloon cumulatively!
const PENIS_CHAIN: &[(u32, f32, [f32; 3], bool)] = &[
    (0x0D37_6C19, 52.0, [1.45, 1.15, 1.15], true),  // MH_C_PenisBase (+9 deg standing horizontal-fwd + uniform scale)
    (0xF543_6868, 20.0, [1.00, 1.00, 1.00], false), // MH_C_Penis01 (cancels -17.4 deg bind droop)
    (0x0A25_922C, 14.0, [1.00, 1.00, 1.00], false), // MH_C_Penis02 (cancels -12.7 deg bind droop)
    (0x18D0_AF82, 14.0, [1.00, 1.00, 1.00], false), // MH_C_Penis03 (cancels -19.1 deg bind droop)
    (0x1465_A28F, 4.0, [1.00, 1.00, 1.00], false),  // MH_C_PenisHead
    (0x54EE_A5B9, 0.0, [1.00, 1.00, 1.00], false),  // MH_C_PenisTip
];

#[derive(Clone, Copy)]
struct BreastBoneDef {
    bone_idx: i32,
    q_def: Quat,
    t_def: Vec3,
    s_def: Vec3,
}

#[derive(Clone, Copy)]
struct BreastSideRig {
    bm_idx: i32,
    full: BreastBoneDef,
    mid: BreastBoneDef,
}

#[derive(Clone, Copy)]
struct BreastSpringSide {
    initialized: bool,
    last_sim_frame: u64,
    prev_pos: Vec3,
    prev_vel: Vec3,
    acc_filt: Vec3,
    full_x: Vec3,
    full_v: Vec3,
    mid_x: Vec3,
    mid_v: Vec3,
}

impl BreastSpringSide {
    const fn new() -> Self {
        Self {
            initialized: false,
            last_sim_frame: 0,
            prev_pos: Vec3::ZERO,
            prev_vel: Vec3::ZERO,
            acc_filt: Vec3::ZERO,
            full_x: Vec3::ZERO,
            full_v: Vec3::ZERO,
            mid_x: Vec3::ZERO,
            mid_v: Vec3::ZERO,
        }
    }

    /// Advances the coupled 2-layer underdamped 3D spring-damper (`full` + `mid` follow-through ripple)
    /// driven by breast-local inertial acceleration (`-acc`) and posture gravity delta (`dg_local`).
    fn step(&mut self, drive_local: Vec3, dt: f32, omega_full: f32, zeta_full: f32, omega_mid: f32, zeta_mid: f32) {
        let sub_dt = (dt * 0.5).clamp(0.001, 0.025);
        let k_f = omega_full * omega_full;
        let c_f = 2.0 * zeta_full * omega_full;
        let k_m = omega_mid * omega_mid;
        let c_m = 2.0 * zeta_mid * omega_mid;

        for _ in 0..2 {
            // Primary mass (`SEC_*_Full_Breast`)
            let af = drive_local
                .sub(self.full_x.scale(k_f))
                .sub(self.full_v.scale(c_f));
            self.full_v = self.full_v.add(af.scale(sub_dt));
            self.full_x = self.full_x.add(self.full_v.scale(sub_dt));
            self.full_x = Vec3::new(
                self.full_x.x.clamp(-0.024, 0.024),
                self.full_x.y.clamp(-0.015, 0.019),
                self.full_x.z.clamp(-0.022, 0.022),
            );

            // Secondary coupled ripple (`SEC_*_Mid_Breast` lags behind `full_x`)
            let mid_drive = drive_local.scale(0.55).add(self.full_x.sub(self.mid_x).scale(k_m * 0.75));
            let am = mid_drive
                .sub(self.mid_x.scale(k_m * 0.55))
                .sub(self.mid_v.scale(c_m));
            self.mid_v = self.mid_v.add(am.scale(sub_dt));
            self.mid_x = self.mid_x.add(self.mid_v.scale(sub_dt));
            self.mid_x = Vec3::new(
                self.mid_x.x.clamp(-0.014, 0.014),
                self.mid_x.y.clamp(-0.009, 0.011),
                self.mid_x.z.clamp(-0.013, 0.013),
            );
        }
        if !self.full_x.x.is_finite() || !self.full_x.y.is_finite() || !self.full_x.z.is_finite() {
            self.full_x = Vec3::ZERO;
            self.full_v = Vec3::ZERO;
        }
        if !self.mid_x.x.is_finite() || !self.mid_x.y.is_finite() || !self.mid_x.z.is_finite() {
            self.mid_x = Vec3::ZERO;
            self.mid_v = Vec3::ZERO;
        }
    }
}

struct BreastPhysicsState {
    sides: [BreastSpringSide; 2],
}

impl BreastPhysicsState {
    const fn new() -> Self {
        Self { sides: [BreastSpringSide::new(), BreastSpringSide::new()] }
    }

    fn reset(&mut self) {
        self.sides = [BreastSpringSide::new(), BreastSpringSide::new()];
    }
}

#[derive(Clone, Copy)]
struct ButtSideRig {
    bm_idx: i32,
    mh: BreastBoneDef,
}

#[derive(Clone, Copy)]
struct ButtRig {
    sides: [Option<ButtSideRig>; 2],
    pelvis_idx: i32,
    rear: Option<BreastBoneDef>,
}

impl ButtRig {
    const fn empty() -> Self {
        Self { sides: [None, None], pelvis_idx: -1, rear: None }
    }

    fn count(&self) -> usize {
        usize::from(self.sides[0].is_some()) + usize::from(self.sides[1].is_some())
    }
}

#[derive(Clone, Copy)]
struct ButtSpringSide {
    initialized: bool,
    last_sim_frame: u64,
    prev_pos: Vec3,
    prev_vel: Vec3,
    acc_filt: Vec3,
    x: Vec3,
    v: Vec3,
}

impl ButtSpringSide {
    const fn new() -> Self {
        Self {
            initialized: false,
            last_sim_frame: 0,
            prev_pos: Vec3::ZERO,
            prev_vel: Vec3::ZERO,
            acc_filt: Vec3::ZERO,
            x: Vec3::ZERO,
            v: Vec3::ZERO,
        }
    }

    /// Advances the underdamped 3D spring-damper for one glute cheek (`MH_L/R_Butt`) with 2 substeps.
    fn step(&mut self, drive_local: Vec3, dt: f32, omega: f32, zeta: f32) {
        let sub_dt = (dt * 0.5).clamp(0.001, 0.025);
        let k = omega * omega;
        let c = 2.0 * zeta * omega;
        for _ in 0..2 {
            let a = drive_local.sub(self.x.scale(k)).sub(self.v.scale(c));
            self.v = self.v.add(a.scale(sub_dt));
            self.x = self.x.add(self.v.scale(sub_dt));
            self.x = Vec3::new(
                self.x.x.clamp(-0.024, 0.024),
                self.x.y.clamp(-0.020, 0.020),
                self.x.z.clamp(-0.020, 0.020),
            );
        }
        if !self.x.x.is_finite() || !self.x.y.is_finite() || !self.x.z.is_finite() {
            self.x = Vec3::ZERO;
            self.v = Vec3::ZERO;
        }
    }
}

struct ButtPhysicsState {
    sides: [ButtSpringSide; 2],
}

impl ButtPhysicsState {
    const fn new() -> Self {
        Self { sides: [ButtSpringSide::new(), ButtSpringSide::new()] }
    }

    fn reset(&mut self) {
        self.sides = [ButtSpringSide::new(), ButtSpringSide::new()];
    }
}

#[derive(Clone, Copy)]
struct ResolvedPenisBone {
    bone_idx: i32,
    lift_deg: f32,
    scale: [f32; 3],
    takes_bend: bool,
}

#[derive(Clone, Copy)]
struct ResolvedBone {
    reference: Option<(Quat, Vec3)>,
    bone_hash: u32,
    track_idx: usize,
    bone_idx: i32,
    q_def: Quat,
    t_def: Vec3,
    s_def: Vec3,
}

#[derive(Clone, Copy)]
struct WristRollRig {
    hand_idx: i32,
    hand_q_def: Quat,
    wrist03: Option<BreastBoneDef>, // 25% forearm twist
    wrist02: Option<BreastBoneDef>, // 50% forearm twist
    wrist01: Option<BreastBoneDef>, // 75% forearm twist
    mh_wrist: Option<BreastBoneDef>, // 50% wrist swing+twist
}

#[derive(Clone, Copy)]
struct FootHelperRig {
    foot_idx: i32,
    foot_q_def: Quat,
    toe0_idx: i32,
    toe0_q_def: Quat,
    bm_toe: Option<BreastBoneDef>,
    ankle_counter: Option<BreastBoneDef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part1FacialRole {
    Jaw,
    LowerLip,
    UpperLip,
    LipCornerL,
    LipCornerR,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
struct Part1FacialBone {
    bone_idx: i32,
    parent_idx: i32,
    role: Part1FacialRole,
    q_def: Quat,
    t_def: Vec3,
    s_def: Vec3,
}

#[allow(dead_code)]
struct OralMouthRig {
    head_idx: i32,
    fb_jaw: Option<BreastBoneDef>,
    bm_chin: Option<BreastBoneDef>,
    bm_l_cheek: Option<BreastBoneDef>,
    bm_r_cheek: Option<BreastBoneDef>,
    tongues: Vec<BreastBoneDef>,
    part1_bones: Vec<Part1FacialBone>,
    part1_sample_names: Vec<String>,
}

#[allow(dead_code)]
impl OralMouthRig {
    fn empty() -> Self {
        Self {
            head_idx: -1,
            fb_jaw: None,
            bm_chin: None,
            bm_l_cheek: None,
            bm_r_cheek: None,
            tongues: Vec::new(),
            part1_bones: Vec::new(),
            part1_sample_names: Vec::new(),
        }
    }
}

const SCAPULA_PROTRACTION_FRACTION: f32 = 0.82;
const SHOULDER_HELPER_PROTRACTION_FRACTION: f32 = 0.68;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScapulaMode {
    InheritClavicle,
    DriveSpine6,
    BindOther,
    Missing,
}

impl ScapulaMode {
    fn label(self) -> &'static str {
        match self {
            Self::InheritClavicle => "inherit",
            Self::DriveSpine6 => "spine6",
            Self::BindOther => "bind",
            Self::Missing => "missing",
        }
    }
}

struct ScapulaRig {
    def: BreastBoneDef,
    bridge: Option<BreastBoneDef>,
    parent_name: String,
    mode: ScapulaMode,
    q_parent_rel_spine6: Quat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShoulderHelperMode {
    BindInherited,
    DriveSpine6,
    BindSpineDescendant,
    BindOther,
}

impl ShoulderHelperMode {
    fn label(self) -> &'static str {
        match self {
            Self::BindInherited => "inherit",
            Self::DriveSpine6 => "spine6",
            Self::BindSpineDescendant => "descendant",
            Self::BindOther => "bind",
        }
    }
}

#[derive(Clone, Copy)]
struct ShoulderHelperRig {
    def: BreastBoneDef,
    mode: ShoulderHelperMode,
    q_parent_rel_spine6: Quat,
}

struct ShoulderChainRig {
    helpers: Vec<ShoulderHelperRig>,
    summary: String,
}

#[derive(serde::Deserialize)]
struct ReferenceBone {
    hash: u32,
    local_rot: [f32; 4],
    local_pos: [f32; 3],
}

impl ReferenceBone {
    fn q(&self) -> Quat {
        let [x, y, z, w] = self.local_rot;
        Quat::new(x, y, z, w).normalize()
    }
    fn t(&self) -> Vec3 {
        let [x, y, z] = self.local_pos;
        Vec3::new(x, y, z)
    }
}

type BindMap = std::collections::HashMap<u32, ReferenceBone>;

fn reference_bind(kind: u16) -> Option<&'static BindMap> {
    use std::sync::OnceLock;
    static BINDS: [OnceLock<BindMap>; 2] = [const { OnceLock::new() }; 2];
    let json = [
        include_str!("../../../tools/intimacy/rigs/gta6_mr1_bind.json"),
        include_str!("../../../tools/intimacy/rigs/gta6_fr1_bind.json"),
    ]
    .get(kind as usize)
    .copied()?;
    Some(BINDS.get(kind as usize)?.get_or_init(|| {
        serde_json::from_str::<std::collections::HashMap<String, ReferenceBone>>(json)
            .unwrap_or_default()
            .into_values()
            .map(|b| (b.hash, b))
            .collect()
    }))
}

type Cursor = (usize, usize, f32);

// For a closed clip with a repeated endpoint, use a single knot at the
// seam. Only shorten the grid when both actors agree, keeping wall time.
fn loop_grid(clips: &[ActorClip], count: u32, fps: f32, looping: bool) -> (u32, f32) {
    let repeated = looping
        && count >= 4
        && !clips.is_empty()
        && clips.iter().take(2).all(|actor| {
            !actor.tracks.is_empty()
                && actor.tracks.iter().all(|tr| {
                    let rot = tr.rot.as_ref().is_none_or(|v| {
                        v.len() == count as usize
                            && v.first().zip(v.last()).is_some_and(|(a, b)| {
                                let d = a.conj().mul(*b);
                                d.x * d.x + d.y * d.y + d.z * d.z < 7.61e-11
                            })
                    });
                    rot && tr.trans.as_ref().is_none_or(|v| {
                        v.len() == count as usize
                            && v.first()
                                .zip(v.last())
                                .is_some_and(|(a, b)| a.dist(*b) < 1e-5)
                    })
                })
        });
    if repeated {
        (count - 1, fps * ((count - 1) as f32 / count as f32))
    } else {
        (count.max(1), fps)
    }
}

fn four_keys<T: Copy>(keys: &[T], a: usize, b: usize, period: Option<usize>) -> Option<[T; 4]> {
    let n = period.unwrap_or(keys.len()).min(keys.len());
    let last = n.checked_sub(1)?;
    let i = a.min(last);
    let j = b.min(last);
    let prev = i
        .checked_sub(1)
        .unwrap_or(if period.is_some() { last } else { 0 });
    let next = if j < last {
        j + 1
    } else if period.is_some() {
        0
    } else {
        last
    };
    Some([
        *keys.get(prev)?,
        *keys.get(i)?,
        *keys.get(j)?,
        *keys.get(next)?,
    ])
}

// Uniform Catmull-Rom in Hermite form. Limit the shared knot tangent
// rather than clipping the output (which would break C1 at reversals).
fn cubic_scalar([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let slope = |l: f32, r: f32| {
        if l.signum() != r.signum() {
            return 0.;
        }
        ((l + r) * 0.5)
            .abs()
            .min(2. * l.abs().min(r.abs()))
            .copysign(l)
    };
    let m = slope(b - a, c - b);
    let n = slope(c - b, d - c);
    b + t * (m + t * (3. * (c - b) - 2. * m - n + t * (m + n - 2. * (c - b))))
}

fn cubic_position(v: [Vec3; 4], t: f32) -> Option<Vec3> {
    let p = Vec3::new(
        cubic_scalar(v.map(|x| x.x), t),
        cubic_scalar(v.map(|x| x.y), t),
        cubic_scalar(v.map(|x| x.z), t),
    );
    finite_vec(p).then_some(p)
}

fn aligned(a: Quat, b: Quat) -> Quat {
    if a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w < 0. {
        Quat::new(-b.x, -b.y, -b.z, -b.w)
    } else {
        b
    }
}

// A normalized cubic quaternion spline. Match hemispheres before taking
// differences. Normalization projects the shared tangent onto S3.
fn cubic_rotation([prev, start, end, next]: [Quat; 4], t: f32) -> Option<Quat> {
    let b = unit_quat(start)?;
    let c = aligned(b, unit_quat(end).unwrap_or(b));
    let v = [
        aligned(b, unit_quat(prev).unwrap_or(b)),
        b,
        c,
        aligned(c, unit_quat(next).unwrap_or(c)),
    ];
    unit_quat(Quat::new(
        cubic_scalar(v.map(|q| q.x), t),
        cubic_scalar(v.map(|q| q.y), t),
        cubic_scalar(v.map(|q| q.z), t),
        cubic_scalar(v.map(|q| q.w), t),
    ))
    .or(Some(b))
}

impl ResolvedBone {
    fn sample_checked(
        &self,
        clip: &ActorClip,
        (a, b, t): Cursor,
        period: Option<usize>,
    ) -> (Option<Quat>, Option<Vec3>) {
        let Some(track) = clip.tracks.get(self.track_idx) else {
            return (None, None);
        };
        let t = if t.is_finite() { t.clamp(0., 1.) } else { 0. };
        // Exact keys require no tangents. The legacy sampler assumes nonempty channels.
        let (q, p) = if (a == b || t == 0.)
            && !track.rot.as_ref().is_some_and(Vec::is_empty)
            && !track.trans.as_ref().is_some_and(Vec::is_empty)
        {
            let (q, p) = track.sample(a, a, 0.);
            (q.and_then(unit_quat), p.filter(|p| finite_vec(*p)))
        } else {
            let q = track
                .rot
                .as_deref()
                .and_then(|v| cubic_rotation(four_keys(v, a, b, period)?, t));
            let p = track
                .trans
                .as_deref()
                .and_then(|v| cubic_position(four_keys(v, a, b, period)?, t));
            (q, p)
        };
        self.rebase((q, p))
    }
}

// Exact critically damped two-pole response to a linearly swept target.
// The two states are cascaded one-pole filters, with omega = 2 / group delay.
// All coefficients are nonnegative. No Euler steps or unbounded angular velocity.
#[derive(Clone, Copy)]
struct RotationSpring {
    input: Quat,
    first: Quat,
    output: Quat,
}

fn motion_dt(dt: f32) -> f32 {
    if dt.is_finite() {
        dt.clamp(0., 0.056)
    } else {
        0.
    }
}

impl RotationSpring {
    fn new(q: Quat) -> Self {
        let q = unit_quat(q).unwrap_or(Quat::IDENTITY);
        Self {
            input: q,
            first: q,
            output: q,
        }
    }

    fn step(&mut self, q: Quat, dt: f32, delay_ms: f32) -> Quat {
        let dt = motion_dt(dt);
        let Some(target) = unit_quat(q) else {
            return self.output;
        };
        if dt < 1e-6 || !delay_ms.is_finite() {
            return self.output;
        }
        let h = 2000. * dt as f64 / delay_ms.clamp(10., 100.) as f64;
        let e = (-h).exp();
        let k = (1. - e) / h;
        let mix = |terms: [(Quat, f64); 4]| {
            let mut s = Quat::new(0., 0., 0., 0.);
            for (p, w) in terms {
                let v = aligned(target, p);
                let w = w.max(0.) as f32;
                s.x += w * v.x;
                s.y += w * v.y;
                s.z += w * v.z;
                s.w += w * v.w;
            }
            unit_quat(s).unwrap_or(target)
        };
        let next = 1. + e - 2. * k;
        self.output = mix([
            (self.output, e),
            (self.first, h * e),
            (self.input, 1. - (1. + h) * e - next),
            (target, next),
        ]);
        self.first = mix([
            (self.first, e),
            (self.input, k - e),
            (target, 1. - k),
            (target, 0.),
        ]);
        self.input = target;
        self.output
    }
}

const UPPER: [&str; 14] = [
    "SKEL_Spine_Root",
    "SKEL_Spine0",
    "SKEL_Spine1",
    "SKEL_Spine2",
    "SKEL_Spine3",
    "SKEL_Spine4",
    "SKEL_Spine5",
    "SKEL_Spine6",
    "SKEL_Neck0",
    "SKEL_Neck1",
    "SKEL_Neck2",
    "SKEL_Head",
    "SKEL_L_Clavicle",
    "SKEL_R_Clavicle",
];
const DELAYS: [f32; 14] = [
    0., 0., 15., 21., 27., 33., 39., 45., 48., 51., 54., 58., 49., 49.,
];
type UpperPose = [Option<Quat>; UPPER.len()];

#[derive(Clone, Copy, Default)]
struct UpperState {
    frame: Option<u64>,
    phase: f32,
    springs: [Option<RotationSpring>; UPPER.len()],
    pose: UpperPose,
}

#[derive(Default)]
struct UpperRig {
    indices: [Option<usize>; UPPER.len()],
    rest: UpperPose,
    bind: UpperPose,
    flat: [bool; UPPER.len()],
    period: Option<usize>,
    previous_period: Option<usize>,
    outgoing: UpperPose,
    state: std::cell::Cell<UpperState>,
}

fn parent_slot(i: usize) -> Option<usize> {
    if i == 12 || i == 13 {
        Some(7)
    } else {
        i.checked_sub(1)
    }
}

// Split only the moving part relative to the first authored pose. Inserting
// D^-1 D at the joint preserves the exact product even on nonparallel binds.
fn share_bend(pose: &mut UpperPose, rest: &UpperPose, flat: &[bool; UPPER.len()], gain: f32) {
    for i in [1usize, 2, 3, 4, 5, 6, 8, 9] {
        let j = i + 1;
        let (Some(a), Some(b), Some(a0), Some(b0)) = (pose[i], pose[j], rest[i], rest[j]) else {
            continue;
        };
        if flat[i] == flat[j] {
            continue;
        }
        let d = if flat[j] {
            a0.conj().mul(a)
        } else {
            b.mul(b0.conj())
        };
        let weight = (0.24 * gain).min(0.026 / quat_angle_rad(d).max(0.001));
        let shift = Quat::IDENTITY.slerp(d.normalize(), weight);
        let transfer = if flat[j] { shift.conj() } else { shift };
        pose[i] = unit_quat(a.mul(transfer));
        pose[j] = unit_quat(transfer.conj().mul(b));
    }
}

// Both reference rigs point the spine, neck and clavicle segments along local X.
// A correction moves the axis, but must not roll the mesh around it.
fn bend_only(q: Quat) -> Quat {
    let Some(q) = unit_quat(q) else {
        return Quat::IDENTITY;
    };
    let Some(twist) = unit_quat(Quat::new(q.x, 0., 0., q.w)) else {
        return Quat::IDENTITY;
    };
    q.mul(twist.conj()).normalize()
}

fn limited_bend(delta: Quat, radians: f32) -> Quat {
    let swing = bend_only(delta);
    let angle = quat_angle_rad(swing);
    Quat::IDENTITY.slerp(swing, (radians / angle.max(1e-6)).min(1.))
}

// Convert a parent-space delta to a right multiplier on the posed child.
// Its current orientation is bind * pose_relative_to_bind, not bind alone.
fn local_bend(parent_delta: Quat, bind: Quat, posed: Quat) -> Quat {
    let rel = bind.conj().mul(posed).normalize();
    let in_bind = parent_frame_delta(parent_delta, bind);
    bend_only(parent_frame_delta(in_bind, rel))
}

impl UpperRig {
    fn redistribute(&self, local: &mut UpperPose) {
        // One exchange per bone. Do not pipe a correction into the next
        // joint, or borrow from the Spine0 / pelvis junction.

        let mut busy = [false; UPPER.len()];
        for i in [6usize, 5, 4, 3, 2, 9, 8] {
            let mut anchors = [None; UPPER.len()];
            let j = i + 1;
            if busy[i] || busy[j] || self.flat[i] == self.flat[j] {
                continue;
            }
            let (Some(a), Some(b), Some(a0), Some(b0), Some(bind)) =
                (local[i], local[j], self.rest[i], self.rest[j], self.bind[j])
            else {
                continue;
            };
            // The exchange kernel measures motion relative to these anchors.
            // Remove axial motion in the donor frame, then again in the
            // recipient frame. Invert the exchange on the adjacent bone.
            if self.flat[j] {
                let donor = bend_only(a0.conj().mul(a));
                let child = local_bend(donor, bind, b);
                if child.y * child.y + child.z * child.z < 1e-10 {
                    continue;
                }
                let shared = b.mul(child).mul(b.conj()).normalize();
                anchors[i] = Some(a.mul(shared.conj()).normalize());
                anchors[j] = Some(b);
            } else {
                let donor = bend_only(b0.conj().mul(b));
                let shared = bend_only(b0.mul(donor).mul(b0.conj()));
                if shared.y * shared.y + shared.z * shared.z < 1e-10 {
                    continue;
                }
                anchors[i] = Some(a);
                anchors[j] = Some(shared.conj().mul(b).normalize());
            }
            share_bend(local, &anchors, &self.flat, 0.65);
            busy[i] = true;
            busy[j] = true;
        }
    }
}
#[cfg(test)]
mod deform_tests {
    use super::*;
    const X: Vec3 = Vec3::new(1., 0., 0.);
    const Y: Vec3 = Vec3::new(0., 1., 0.);
    const Z: Vec3 = Vec3::new(0., 0., 1.);
    fn close(a: Quat, b: Quat) {
        let e = a.conj().mul(b);
        assert!(
            finite_quat(e) && e.x.abs() + e.y.abs() + e.z.abs() < 2e-5,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn spine_and_neck_exchange_bend_but_never_copy_axial_roll() {
        for kind in [0, 1] {
            let map = reference_bind(kind).unwrap();
            let bind = UPPER.map(|name| Some(map[&joaat32(name)].q()));
            for (donor, receiver) in [(6, 7), (9, 10), (4, 3), (3, 4)] {
                let mut rig = UpperRig {
                    bind,
                    rest: bind,
                    ..UpperRig::default()
                };
                rig.flat[receiver] = true;
                // A fixed authored pose need not equal bind. Tilt its local X
                // away from the adjacent X to expose frame conversion errors.
                rig.rest[receiver] =
                    Some(bind[receiver].unwrap().mul(Quat::from_axis_angle(Z, 0.42)));
                let mut pose = rig.rest;
                pose[donor] = Some(bind[donor].unwrap().mul(Quat::from_axis_angle(X, 0.74)));
                let before = pose;
                rig.redistribute(&mut pose);
                for (a, b) in before.into_iter().zip(pose) {
                    close(a.unwrap(), b.unwrap());
                }
                pose[donor] = Some(
                    bind[donor]
                        .unwrap()
                        .mul(Quat::from_axis_angle(Y, 0.56))
                        .mul(Quat::from_axis_angle(X, 0.35)),
                );
                let product = |p: UpperPose| {
                    p.into_iter()
                        .skip(1)
                        .take(10)
                        .flatten()
                        .fold(Quat::IDENTITY, |a, b| a.mul(b))
                };
                let old = product(pose);
                rig.redistribute(&mut pose);
                close(old, product(pose));
                close(bind[1].unwrap(), pose[1].unwrap());
                let d = rig.rest[receiver]
                    .unwrap()
                    .conj()
                    .mul(pose[receiver].unwrap());
                assert!(
                    d.x.abs() < 1e-5 && (0.01..0.0261).contains(&quat_angle_rad(d)),
                    "rig {kind}, {donor} to {receiver}: {d:?}"
                );
            }
        }
    }

    #[test]
    fn local_spring_limits_hold_on_both_clavicles_and_waist() {
        for kind in [0, 1] {
            let map = reference_bind(kind).unwrap();
            let bind = UPPER.map(|name| Some(map[&joaat32(name)].q()));
            let rig = UpperRig {
                bind,
                rest: bind,
                ..UpperRig::default()
            };
            for frame in 0..60 {
                let root = Quat::from_axis_angle(X, if frame % 2 == 0 { 0.6 } else { -0.6 });
                let pose = rig.filter(bind, 0, root, 1., frame, 0.055);
                for (i, cap) in [
                    (2, 0.0081),
                    (3, 0.0081),
                    (7, 0.0141),
                    (12, 0.0121),
                    (13, 0.0121),
                ] {
                    let mut base = bind[i].unwrap();
                    if i >= 12 {
                        let lift = Quat::from_axis_angle(
                            Y,
                            if i == 12 { -0.0105 } else { 0.0105 } * rig.state.get().phase.sin(),
                        );
                        base = base.mul(local_bend(lift, base, base));
                    }
                    let d = base.conj().mul(pose[i].unwrap());
                    assert!(d.x.abs() < 1e-5 && quat_angle_rad(d) < cap, "{i} {d:?}");
                }
            }
        }
    }

    fn actor_body() -> Body {
        let q = Quat::from_axis_angle(Y, -std::f32::consts::FRAC_PI_2);
        let spine = [0., 0.08, 0.16, 0.24, 0.32, 0.38, 0.55, 0.43]
            .map(|z| Some((q, Vec3::new(0.48, 0., z))));
        let mut b = Body::default();
        b.add_torso(spine, 1.);
        b.add_front(spine, 1.);
        for (i, x) in [0.39, 0.57].into_iter().enumerate() {
            b.add_thigh(i, Vec3::new(x, 0., 0.), Vec3::new(x, 0., -0.4), 1.);
        }
        assert_eq!(b.iter().count(), 14);
        b
    }
    fn arm(z: f32) -> ArmChainState {
        ArmChainState {
            shoulder: Vec3::new(0., 0.22, z),
            elbow: Vec3::new(0.22, 0.36, z),
            wrist: Vec3::new(0.46, 0.152, z),
            hand_orientation: Quat::IDENTITY,
        }
    }

    #[test]
    fn self_chest_and_partner_abdomen_clear_after_reach() {
        for (side, z) in [(0, 0.32), (1, 0.13)] {
            let mut bodies = [Body::default(); 2];
            bodies[side] = actor_body();
            let arm = arm(z);
            let palm = X.scale(0.062);
            let goal =
                contact_goal(arm, palm, &bodies, HandHistory::default(), 0.016, -1.).unwrap();
            assert!(goal.wrist.y > arm.wrist.y + 0.01);
            for c in bodies[side].iter() {
                for (offset, r) in [(0., 0.026), (0.5, 0.032), (1., 0.035)] {
                    assert!(c.push(goal.wrist.add(palm.scale(offset)), r, Y).len_sq() < 1e-8);
                }
            }
        }
    }

    #[test]
    fn roll_and_muscle_follow_final_arm_after_spring_and_contact() {
        let rig = UpperRig::default();
        let base = [Some(Quat::IDENTITY); UPPER.len()];
        rig.filter(base, 0, Quat::IDENTITY, 1., 0, 0.05);
        let mut input = base;
        input[12] = Some(Quat::from_axis_angle(Z, 0.16));
        let clav = rig.filter(input, 0, Quat::IDENTITY, 1., 1, 0.05)[12].unwrap();
        assert_ne!(clav, input[12].unwrap());
        let a = arm(0.32);
        let g = contact_goal(
            a,
            X.scale(0.062),
            &[actor_body(), Body::default()],
            HandHistory::default(),
            0.016,
            -1.,
        )
        .unwrap();
        let du = quat_from_to_clamped(a.elbow.sub(a.shoulder), g.elbow.sub(a.shoulder), 3.);
        let df = quat_from_to_clamped(a.wrist.sub(a.elbow), g.wrist.sub(g.elbow), 3.);
        let twist = Quat::from_axis_angle(X, 0.32);
        let final_arm = clav.conj().mul(du).mul(clav).mul(twist);
        let final_fore = du.conj().mul(df);
        let def = |bone_idx| BreastBoneDef {
            bone_idx,
            q_def: Quat::IDENTITY,
            t_def: Vec3::ZERO,
            s_def: Vec3::ONE,
        };
        let link = |i, bend| RollLink {
            bone: def(i + 2),
            driver: def(i),
            axis: X,
            parent_bind: Quat::IDENTITY,
            parent_weight: -1.,
            weight: 0.5,
            bend,
            parent_bend: false,
        };
        let links = [link(0, false), link(1, true)];
        let apply = |arm, fore| {
            let result = std::cell::Cell::new([Quat::IDENTITY; 2]);
            drive_final_rolls(
                &links,
                |i| [arm, fore].get(i as usize).copied(),
                |b, q| {
                    let mut v = result.get();
                    v[(b.bone_idx - 2) as usize] = q;
                    result.set(v);
                },
            );
            result.get()
        };
        let pre = apply(twist, Quat::IDENTITY);
        let post = apply(final_arm, final_fore);
        assert!(post[0].rotate_vec(X).dist(pre[0].rotate_vec(X)) > 0.001);
        assert!(post[1].rotate_vec(X).dist(pre[1].rotate_vec(X)) > 0.001);
        assert!(post[0].rotate_vec(X).dist(final_arm.rotate_vec(X)) < 1e-5);
        close(post[1].mul(post[1]), final_fore);
        assert_eq!(post, apply(final_arm, final_fore));
    }

    #[test]
    fn final_pass_reads_remapped_clavicle_thigh_and_calf() {
        let def = |bone_idx| BreastBoneDef {
            bone_idx,
            q_def: Quat::IDENTITY,
            t_def: Vec3::ZERO,
            s_def: Vec3::ONE,
        };
        let segment = |i, j, bend| RollLink {
            bone: def(j),
            driver: def(i),
            axis: X,
            parent_bind: Quat::IDENTITY,
            parent_weight: -1.,
            weight: 0.5,
            bend,
            parent_bend: false,
        };
        let bridge = Quat::from_axis_angle(Y, 0.34);
        let actor = ActorPoseSlot {
            upper: UpperRig::default(),
            ped: 0,
            skel: 0,
            clip: ActorClip {
                root_offset: Vec3::ZERO,
                root_yaw: 0.,
                rig_kind: 0,
                tracks: vec![],
            },
            resolved: vec![],
            prev_clip: None,
            prev_resolved: vec![],
            prev_root_offset: Vec3::ZERO,
            prev_root_yaw: 0.,
            penis_bones: vec![],
            breast_rig: [None, None],
            butt_rig: ButtRig::empty(),
            limb_helpers: LimbHelperRig {
                digits: DigitRig::default(),
                contacts: ContactRig::resolve(0),
                rolls: vec![
                    segment(1, 5, false),
                    segment(1, 6, true),
                    segment(2, 7, true),
                ],
                wrists: [None, None],
                feet: [None, None],
                scapulae: [
                    Some(ScapulaRig {
                        def: def(3),
                        bridge: None,
                        parent_name: String::new(),
                        mode: ScapulaMode::DriveSpine6,
                        q_parent_rel_spine6: bridge,
                    }),
                    None,
                ],
                shoulders: [
                    Some(ShoulderChainRig {
                        helpers: vec![ShoulderHelperRig {
                            def: def(4),
                            mode: ShoulderHelperMode::DriveSpine6,
                            q_parent_rel_spine6: bridge,
                        }],
                        summary: String::new(),
                    }),
                    None,
                ],
                reset_helpers: vec![def(4), def(5), def(6), def(7)],
            },
            oral_rig: OralMouthRig::empty(),
            nudge_xyz: Vec3::ZERO,
            nudge_yaw: 0.,
        };
        let mut buf = [[0_f32; 12]; 8];
        let remap = [7i16, 6, 5, 4, 3, 2, 1, 0];
        let authored = Quat::from_axis_angle(Y, 0.42);
        for sign in [1., -1.] {
            let delta = Quat::from_axis_angle(Z, sign * 0.12);
            let thigh = Quat::from_axis_angle(X, sign * 0.64);
            let calf = Quat::from_axis_angle(Z, sign * 0.8);
            for (i, q) in [delta.mul(authored), thigh, calf].into_iter().enumerate() {
                buf[remap[i] as usize][..4].copy_from_slice(&[q.x, q.y, q.z, q.w]);
            }
            let frame = DigitFrame {
                contacts: Default::default(),
                cursor: (0, 0, 0.),
                previous: (0, 0, 0.),
                blend: 1.,
            };
            unsafe {
                apply_limb_helpers(
                    &actor,
                    &[Some((0, authored)), None],
                    buf.as_mut_ptr() as usize,
                    remap.as_ptr() as usize,
                    8,
                    8,
                    frame,
                )
            };
            let read = |i: usize| {
                let v = buf[remap[i] as usize];
                Quat::new(v[0], v[1], v[2], v[3])
            };
            close(
                read(3),
                parent_frame_delta(
                    scaled_quat_delta(delta, SCAPULA_PROTRACTION_FRACTION),
                    bridge,
                ),
            );
            close(
                read(4),
                parent_frame_delta(
                    scaled_quat_delta(delta, SHOULDER_HELPER_PROTRACTION_FRACTION),
                    bridge,
                ),
            );
            close(read(5).mul(read(5)), thigh);
            close(read(6).mul(read(6)), thigh);
            close(read(7).mul(read(7)), calf);
        }
    }
}

impl UpperRig {
    fn resolve(
        clip: &ActorClip,
        bones: &[ResolvedBone],
        period: Option<usize>,
        previous_period: Option<usize>,
        old: Option<UpperState>,
    ) -> Self {
        let mut rig = Self {
            period,
            previous_period,
            ..Self::default()
        };
        if let Some(old) = old {
            rig.outgoing = old.pose;
            rig.state.get_mut().phase = old.phase;
        }
        for (i, name) in UPPER.iter().enumerate() {
            let hash = joaat32(name);
            let Some((index, bone)) = bones.iter().enumerate().find(|(_, b)| b.bone_hash == hash)
            else {
                continue;
            };
            rig.indices[i] = Some(index);
            rig.bind[i] = unit_quat(bone.q_def);
            rig.rest[i] = Some(
                bone.sample_checked(clip, (0, 0, 0.), period)
                    .0
                    .unwrap_or(bone.q_def),
            );
            rig.flat[i] = clip
                .tracks
                .get(bone.track_idx)
                .and_then(|tr| tr.rot.as_deref())
                .is_none_or(|keys| {
                    keys.first().is_none_or(|first| {
                        keys.iter().all(|q| {
                            let d = first.conj().mul(*q);
                            d.x * d.x + d.y * d.y + d.z * d.z < 4.76e-6 // 0.25 degrees
                        })
                    })
                });
        }
        rig
    }

    fn prepare(
        &self,
        actor: &ActorPoseSlot,
        st: &DriverState,
        idx: usize,
        root: Quat,
        cursor: Cursor,
        blend: f32,
    ) -> UpperPose {
        let state = self.state.get();
        if state.frame == Some(st.sim_frame) {
            return state.pose;
        }
        let mut local = [None; UPPER.len()];
        for (i, index) in self.indices.iter().enumerate() {
            let Some(rb) = index.and_then(|k| actor.resolved.get(k)) else {
                continue;
            };
            let (a, b, t) = cursor;
            let (q, _) = if self.outgoing[i].is_some() {
                rb.sample_checked(&actor.clip, cursor, self.period)
            } else {
                sample_resolved_bone(actor, rb, a, b, t, blend, st.prev_cursor)
            };
            local[i] = unit_quat(q.unwrap_or(rb.q_def));
        }
        self.filter(local, idx, root, blend, st.sim_frame, st.last_dt_secs)
    }

    fn filter(
        &self,
        mut local: UpperPose,
        idx: usize,
        root: Quat,
        blend: f32,
        frame: u64,
        dt: f32,
    ) -> UpperPose {
        let mut state = self.state.get();
        if state.frame == Some(frame) {
            return state.pose;
        }
        let dt = motion_dt(dt);
        let reset = state.frame != Some(frame.wrapping_sub(1));
        if state.frame.is_some() {
            state.phase =
                (state.phase + dt * std::f32::consts::TAU * 0.29).rem_euclid(std::f32::consts::TAU);
        }
        state.frame = Some(frame);
        self.redistribute(&mut local);
        let air = (state.phase + if idx == 0 { 0. } else { 2.1 }).sin();
        // Filter accumulated rotations relative to the scene, then recover locals.
        // A rigid child thus absorbs parent motion even with a constant track.
        let mut raw = [None; UPPER.len()];
        let mut filtered = [None; UPPER.len()];
        for (i, delay) in DELAYS.iter().copied().enumerate() {
            let Some(mut q) = local[i] else { continue };
            if (4..=6).contains(&i) {
                q = q.mul(Quat::from_axis_angle(Vec3::new(0., 0., 1.), air * 0.0058));
            } else if i == 12 || i == 13 {
                let sign = if i == 12 { -1. } else { 1. };
                let lift = Quat::from_axis_angle(Vec3::new(0., 1., 0.), sign * air * 0.0105);
                let local_lift = local_bend(lift, self.bind[i].unwrap_or(q), q);
                q = q.mul(local_lift).normalize();
            }
            if blend < 1.
                && let Some(old) = self.outgoing[i]
            {
                q = old.slerp(q, blend);
            }
            local[i] = unit_quat(q);
            let parent = parent_slot(i);
            let input_parent = parent
                .and_then(|k| raw.get(k).copied().flatten())
                .unwrap_or(root);
            let output_parent = parent
                .and_then(|k| filtered.get(k).copied().flatten())
                .unwrap_or(root);
            let input = input_parent.mul(q).normalize();
            raw[i] = Some(input);
            if delay == 0. {
                filtered[i] = Some(input);
                continue;
            }
            let mut spring = state.springs[i].unwrap_or_else(|| RotationSpring::new(input));
            if reset {
                spring = RotationSpring::new(input);
            }
            let lagged = spring.step(input, dt, delay);
            state.springs[i] = Some(spring);
            // Bound the deviation on abrupt transitions and fast rotations.
            let error = input.conj().mul(lagged).normalize();
            let limit = match i {
                2..=3 => 0.012,
                4..=7 => 0.024,
                12..=13 => 0.020,
                _ => 0.045,
            };
            let angle = quat_angle_rad(error);
            let weight = if angle <= 0.75 * limit {
                1.
            } else {
                let t = (angle - 0.75 * limit) / (0.25 * limit);
                limit * (0.75 + 0.25 * t.tanh()) / angle
            };
            let out = input.mul(Quat::IDENTITY.slerp(error, weight));
            let candidate = output_parent.conj().mul(out).normalize();
            // The difference between two independently delayed world rotations
            // can exceed either cap. Bound the actual local correction too.
            let result = if i == 11 {
                candidate
            } else {
                let cap = match i {
                    2..=3 => 0.008,
                    4..=7 => 0.014,
                    12..=13 => 0.012,
                    _ => 0.022,
                };
                q.mul(limited_bend(q.conj().mul(candidate), cap)).normalize()
            };
            local[i] = unit_quat(result).or(local[i]);
            filtered[i] = Some(output_parent.mul(result).normalize());
        }
        state.pose = local;
        self.state.set(state);
        local
    }

    fn rotation(
        &self,
        pose: &UpperPose,
        bone: &ResolvedBone,
        bones: &[ResolvedBone],
    ) -> Option<Quat> {
        self.indices.iter().zip(pose).find_map(|(index, q)| {
            let b = bones.get((*index)?)?;
            (b.track_idx == bone.track_idx).then_some(*q).flatten()
        })
    }
}

#[cfg(test)]
mod smooth_tests {
    use super::*;
    fn rz(x: f32) -> Quat {
        Quat::from_axis_angle(Vec3::new(0., 0., 1.), x)
    }
    fn angle(q: Quat) -> f32 {
        2. * q.z.atan2(q.w)
    }
    #[test]
    fn loop_tangents_are_c1_in_position_and_rotation() {
        let v = [0., 0.22, 0.31, -0.17];
        let r = v.map(rz);
        let mut r = r;
        r[3] = Quat::new(0., 0., -r[3].z, -r[3].w);
        let p = v.map(|x| Vec3::new(x, 0., 0.));
        let sample = |i, j, t| {
            let pos = cubic_position(four_keys(&p, i, j, Some(4)).unwrap(), t).unwrap();
            let q = cubic_rotation(four_keys(&r, i, j, Some(4)).unwrap(), t).unwrap();
            (pos.x, angle(aligned(Quat::IDENTITY, q)))
        };
        let h = 0.001;
        let l = sample(3, 0, 1. - h);
        let m = sample(0, 1, 0.);
        let r = sample(0, 1, h);
        let end = sample(3, 0, 1.);
        assert!((m.0 - end.0).abs() < 1e-6 && (m.1 - end.1).abs() < 1e-6);
        for (a, b, c) in [(l.0, m.0, r.0), (l.1, m.1, r.1)] {
            let left = (b - a) / h;
            let right = (c - b) / h;
            assert!(
                left > 0.18 && (left - right).abs() < 0.002,
                "{left} {right}"
            );
        }
        for i in 0..=100 {
            let x = cubic_scalar([0., 1., 1.02, -1.], i as f32 / 100.);
            assert!((1.0..=1.020001).contains(&x));
        }
    }

    #[test]
    fn closed_grid_preserves_period_and_clamps_open_ends() {
        let clip = ActorClip {
            root_offset: Vec3::ZERO,
            root_yaw: 0.,
            rig_kind: 0,
            tracks: vec![crate::pack::BoneTrack {
                bone_hash: joaat32("SKEL_ROOT"),
                rot: Some(vec![rz(0.), rz(1.), rz(-1.), rz(0.)]),
                trans: None,
            }],
        };
        let (n, fps) = loop_grid(&[clip], 4, 30., true);
        assert_eq!(n, 3);
        assert!((n as f32 / fps - 4. / 30.).abs() < 1e-6);
        assert_eq!(four_keys(&[1, 2, 3, 1], 2, 0, Some(3)), Some([2, 3, 1, 2]));
        assert_eq!(four_keys(&[1, 2, 3], 0, 1, None), Some([1, 1, 2, 3]));
        assert_eq!(four_keys::<u8>(&[], usize::MAX, 0, Some(0)), None);
    }

    #[test]
    fn critically_damped_no_overshoot_at_18_20_60_fps() {
        for dt in [0.05556, 0.05, 1. / 60.] {
            for delay in [15., 30., 45., 58.] {
                let mut s = RotationSpring::new(Quat::IDENTITY);
                let mut last = 0.;
                for _ in 0..90 {
                    let q = s.step(rz(1.), dt, delay);
                    let x = angle(q);
                    assert!(finite_quat(q) && x >= last - 1e-6 && x <= 1.000001);
                    last = x;
                }
                assert!((last - 1.).abs() < 1e-5);
                for i in 0..500 {
                    let q = s.step(rz(if i % 2 == 0 { -1. } else { 1. }), dt, delay);
                    assert!(finite_quat(q) && angle(q).abs() <= 1.000001);
                }
                let q = s.step(Quat::new(f32::NAN, 0., 0., 1.), dt, delay);
                assert!(finite_quat(q));
                assert_eq!(s.step(rz(2.), f32::NAN, delay), q);
            }
        }
    }

    #[test]
    fn ramp_phase_lag_matches_across_frame_rates() {
        for delay in [15., 27., 45., 58.] {
            for hz in [20, 60] {
                let mut s = RotationSpring::new(Quat::IDENTITY);
                let dt = 1. / hz as f32;
                for i in 1..=hz {
                    s.step(rz(i as f32 * dt), dt, delay);
                }
                let lag = 1. - angle(s.output);
                assert!((lag - delay * 0.001).abs() < 0.0002, "{hz} Hz: {lag}");
            }
        }
    }

    #[test]
    fn spine0_to_6_shares_motion_without_changing_chain_orientation() {
        let mut rest = [None; UPPER.len()];
        for (i, key) in UPPER.iter().enumerate().take(8).skip(1) {
            rest[i] = Some(reference_bind(1).unwrap()[&joaat32(key)].q());
        }
        let mut pose = rest;
        let mut flat = [false; UPPER.len()];
        flat[4] = true;
        flat[7] = true;
        pose[3] = Some(
            rest[3]
                .unwrap()
                .mul(Quat::from_axis_angle(Vec3::new(1., 0., 0.), 0.12)),
        );
        pose[6] = Some(rest[6].unwrap().mul(rz(0.20)));
        let total = |p: UpperPose| {
            p.into_iter()
                .flatten()
                .fold(Quat::IDENTITY, |a, b| a.mul(b))
        };
        let before = total(pose);
        share_bend(&mut pose, &rest, &flat, 1.);
        assert_eq!(rest[1], pose[1]);
        for i in [4, 7] {
            let shift = quat_angle_rad(rest[i].unwrap().conj().mul(pose[i].unwrap()));
            assert!((0.02..0.056).contains(&shift));
        }
        let delta = before.conj().mul(total(pose));
        assert!(delta.x.abs() + delta.y.abs() + delta.z.abs() < 1e-5);
    }

    #[test]
    fn repeat_hooks_and_stage_changes_keep_pose_and_reset_momentum() {
        let rig = UpperRig::default();
        let base = [Some(Quat::IDENTITY); UPPER.len()];
        let a = rig.filter(base, 0, rz(0.), 1., 0, 0.055);
        let b = rig.filter(base, 0, rz(0.08), 1., 1, 0.055);
        assert_ne!(a, b);
        assert_eq!(b, rig.filter(base, 0, rz(0.08), 1., 1, 0.055));
        let old = rig.state.get();
        let next = UpperRig {
            outgoing: b,
            ..UpperRig::default()
        };
        let result = next.filter([Some(rz(0.4)); UPPER.len()], 0, rz(0.08), 0., 1, 0.055);
        for (u, v) in result.into_iter().zip(old.pose) {
            assert!((u.unwrap().z - v.unwrap().z).abs() < 1e-5);
        }
        let other = UpperRig::default().filter(base, 1, rz(0.), 1., 0, 0.055);
        assert_ne!(other[5], a[5]);
        assert_eq!(other[1], a[1]);
    }

    #[test]
    fn bundled_clips_cross_seam_with_finite_upper_pose() {
        let packs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
        if !packs.is_dir() {
            return;
        }
        let mut count = 0;
        for dir in std::fs::read_dir(packs).unwrap().flatten() {
            if !dir.path().is_dir() {
                continue;
            }
            for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("panim") {
                    continue;
                }
                let clip = crate::pack::parse_panim(&std::fs::read(path).unwrap()).unwrap();
                let (n, _) = loop_grid(&clip.actors, clip.frame_count, clip.fps, clip.looping);
                let period = clip.looping.then_some(n as usize);
                for (idx, actor) in clip.actors.iter().enumerate() {
                    let Some(bind) = reference_bind(actor.rig_kind) else {
                        continue;
                    };
                    let bones: Vec<_> = actor
                        .tracks
                        .iter()
                        .enumerate()
                        .filter_map(|(i, tr)| {
                            let def = bind.get(&tr.bone_hash)?;
                            Some(ResolvedBone {
                                reference: None,
                                bone_hash: tr.bone_hash,
                                track_idx: i,
                                bone_idx: i as i32,
                                q_def: def.q(),
                                t_def: def.t(),
                                s_def: Vec3::ONE,
                            })
                        })
                        .collect();
                    let rig = UpperRig::resolve(actor, &bones, period, None, None);
                    for frame in 0..6 {
                        let a = (n as usize * 3 + frame - 3) % n as usize;
                        let b = (a + 1) % n as usize;
                        let local = rig.indices.map(|j| {
                            j.and_then(|k| {
                                bones.get(k)?.sample_checked(actor, (a, b, 0.5), period).0
                            })
                        });
                        let out = rig.filter(local, idx, Quat::IDENTITY, 1., frame as u64, 0.055);
                        for (q, src) in out.into_iter().zip(local) {
                            if src.is_some() {
                                let v = q.unwrap();
                                assert!(finite_quat(v) && (v.conj().mul(v).w - 1.).abs() < 1e-5);
                            }
                        }
                    }
                    count += 1;
                }
            }
        }
        assert!(count > 0);
    }
}

impl ResolvedBone {
    // Rebase each clip before blending. ROOT is authored scene motion.
    fn rebase(&self, (q, t): (Option<Quat>, Option<Vec3>)) -> (Option<Quat>, Option<Vec3>) {
        // Both reference rigs contain only skeletal tracks. Keep facial and
        // accessory channels outside these maps independent of this policy.
        let fixed = self.bone_hash != joaat32("SKEL_ROOT")
            && self.bone_hash != joaat32("SKEL_Pelvis")
            && (self.reference.is_some()
                || reference_bind(0).is_some_and(|m| m.contains_key(&self.bone_hash))
                || reference_bind(1).is_some_and(|m| m.contains_key(&self.bone_hash)));
        let Some((basis, origin)) = self.reference else {
            return (q, if fixed { Some(self.t_def) } else { t });
        };
        (
            q.map(|v| basis.mul(v).normalize()),
            if fixed { Some(self.t_def) } else {
                t.map(|v| self.t_def.add(basis.rotate_vec(v.sub(origin))))
            },
        )
    }
}

// The child of a rotating segment inherits all its twist. A sibling inherits
// none. Store absolute follow weights for both ends of each helper edge.
struct RollLink {
    bone: BreastBoneDef,
    driver: BreastBoneDef,
    axis: Vec3,
    parent_bind: Quat,
    parent_weight: f32,
    weight: f32,
    bend: bool,
    parent_bend: bool,
}

impl RollLink {
    fn local(&self, rotation: Quat) -> Option<Quat> {
        let q = unit_quat(rotation)?;
        let bind = self.driver.q_def;
        let delta = unit_quat(bind.conj().mul(q))?;
        let v = Vec3::new(delta.x, delta.y, delta.z);
        let p = self.axis.scale(v.dot(self.axis));
        let twist = unit_quat(Quat::new(p.x, p.y, p.z, delta.w)).unwrap_or(Quat::IDENTITY);
        let follow = |w: f32, bend: bool| {
            if bend {
                scaled_quat_delta(delta, w)
            } else {
                delta.mul(twist.conj()).mul(scaled_quat_delta(twist, w))
            }
        };
        // Negative weight denotes the fixed parent of a sibling.
        let parent = if self.parent_weight < 0.0 {
            Quat::IDENTITY
        } else {
            follow(self.parent_weight, self.parent_bend)
        };
        let frame = self.parent_bind.conj().mul(bind);
        unit_quat(
            frame
                .mul(parent.conj().mul(follow(self.weight, self.bend)))
                .mul(frame.conj())
                .mul(self.bone.q_def),
        )
    }
}

fn resolve_rolls(skel: usize) -> Vec<RollLink> {
    let mut links = Vec::new();
    let count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    // Resolve variant-specific muscle names once per stage. Hierarchy checks
    // below reject unrelated branches even when the name matches.
    let mut muscles = Vec::new();
    if (1..=8192).contains(&count) {
        for i in 0..count {
            let Some(name) = read_part0_bone_name(skel, i) else {
                continue;
            };
            if name.starts_with("MH_") {
                muscles.push((i, name.clone()));
            }
            if tracing::enabled!(target:"intimacy[helpers]", tracing::Level::DEBUG)
                && (name.starts_with("RB_") || name.starts_with("BM_") || name.starts_with("MH_")) {
                let parent = part0_parent(skel, i);
                tracing::debug!(target:"intimacy[helpers]", "{name} idx={i} parent={parent} reset={}", HELPER_RESET_BONES.contains(&name.as_str()));
            }
        }
    }
    for side in ["L", "R"] {
        for (segment, end) in [
            ("Thigh", "Calf"),
            ("UpperArm", "Forearm"),
            ("Forearm", "Hand"),
            ("Calf", "Foot"),
            ("Clavicle", "UpperArm"),
        ] {
            let get = |s: &str| resolve_bone_def_by_name(skel, &format!("SKEL_{side}_{s}"));
            let (Some(driver), Some(tip)) = (get(segment), get(end)) else {
                continue;
            };
            let base = part0_parent(skel, driver.bone_idx);
            if base < 0 || part0_parent(skel, tip.bone_idx) != driver.bone_idx {
                continue;
            }
            let Some(axis) = unit_vec(tip.t_def) else {
                continue;
            };
            let mut candidates = Vec::new();
            for (prefix, stem) in match segment {
                "Thigh" => [("RB", "Thigh"), ("RB", "Hip")],
                "UpperArm" => [("RB", "UpperArm"), ("RB", "Shoulder")],
                "Forearm" => [("MH", "Elbow"), ("RB", "Forearm")],
                "Calf" => [("MH", "Knee"), ("", "")],
                _ => [("", ""), ("", "")],
            } {
                if prefix.is_empty() {
                    continue;
                }
                let key = format!("{prefix}_{side}_{stem}");
                let suffixes: &[&str] = match stem {
                    "Hip" => &[""],
                    "Shoulder" => &["01", "02", "03"],
                    "Elbow" => &["Upper", "Lower", "Crease"],
                    "Knee" => &["", "Rear", "Crease"],
                    _ => &["", "01", "02", "03", "Roll"],
                };
                for &suffix in suffixes {
                    let name = format!("{key}{suffix}");
                    let Some(b) = resolve_bone_def_by_name(skel, &name) else {
                        continue;
                    };
                    if b.bone_idx < 0
                        || b.bone_idx >= count
                        || bone_chain_has(skel, tip.bone_idx, b.bone_idx)
                    {
                        continue;
                    }
                    let weight = match suffix {
                        "01" | "Upper" => 0.25,
                        "03" | "Lower" => 0.75,
                        "" if stem == "Hip" => 0.15,
                        _ => 0.5,
                    };
                    candidates.push((b, weight, name));
                }
            }
            let stem = match segment {
                "Thigh" => "Hip",
                "Forearm" => "Elbow",
                "Calf" => "Knee",
                _ => "Shoulder",
            };
            let prefix = format!("MH_{side}_{stem}");
            for (idx, name) in &muscles {
                if !name.starts_with(&prefix)
                    || candidates.iter().any(|(b,_,_)| b.bone_idx == *idx)
                    || links.iter().any(|l: &RollLink| l.bone.bone_idx == *idx)
                    || bone_chain_has(skel, tip.bone_idx, *idx)
                { continue; }
                let (q_def, t_def, s_def) = read_bone_default(skel, *idx);
                let weight = match stem {
                    "Hip" => 0.20,
                    "Shoulder" => 0.35,
                    _ => 0.50,
                };
                candidates.push((BreastBoneDef {bone_idx:*idx,q_def,t_def,s_def},weight,name.clone()));
            }
            // Accept only chains made entirely of known helpers, rooted on
            // the segment or its parent. Leave independent Spine6 branches alone.
            candidates.sort_by_key(|(b, _, _)| b.bone_idx);
            let mut accepted = Vec::new();
            for (bone, weight, name) in candidates {
                let parent = part0_parent(skel, bone.bone_idx);
                let (parent_weight, parent_bind, parent_bend) = if parent == driver.bone_idx {
                    (1.0, driver.q_def, false)
                } else if parent == base {
                    (-1.0, Quat::IDENTITY, false)
                } else if let Some(&(_, w, q, pb)) =
                    accepted.iter().find(|(i, _, _, _)| *i == parent)
                {
                    (w, q, pb)
                } else {
                    continue;
                };
                let bend = name.ends_with("_Hip") || name.starts_with("MH_");
                accepted.push((bone.bone_idx, weight, parent_bind.mul(bone.q_def), bend));
                tracing::debug!(target:"intimacy[helpers]", "{name} driver={segment} parent={parent} weight={weight}");
                links.push(RollLink {
                    bone,
                    driver,
                    axis,
                    parent_bind,
                    parent_weight,
                    weight,
                    bend,
                    parent_bend,
                });
            }
        }
    }
    links
}

#[derive(Clone, Copy, Default)]
struct Capsule {
    a: Vec3,
    b: Vec3,
    r: f32,
}

impl Capsule {
    fn push(self, p: Vec3, radius: f32, preferred: Vec3) -> Vec3 {
        let ab = self.b.sub(self.a);
        let t = (p.sub(self.a).dot(ab) / ab.len_sq().max(1e-10)).clamp(0.0, 1.0);
        let d = p.sub(self.a.add(ab.scale(t)));
        let depth = self.r + radius - d.len_sq().sqrt();
        if depth <= 0.0 {
            return Vec3::ZERO;
        }
        let n = unit_vec(d).unwrap_or_else(|| {
            let axis = unit_vec(ab).unwrap_or_default();
            unit_vec(preferred.sub(axis.scale(preferred.dot(axis))))
                .or_else(|| unit_vec(axis.cross(Vec3::new(0., 0., 1.))))
                .unwrap_or(Vec3::new(1., 0., 0.))
        });
        n.scale(depth + 0.004 * smoothstep(depth / 0.008))
    }
}

// Full actor: 7 axial + 3 anterior + 4 thigh capsules = 14.
const MAX_BODY_CAPSULES: usize = 16;

#[derive(Clone, Copy, Default)]
struct Body {
    frame: u64,
    capsules: [Capsule; MAX_BODY_CAPSULES],
    thighs: [Option<Capsule>; 2],
    len: usize,
}
impl Body {
    fn add(&mut self, a: Vec3, b: Vec3, r: f32) {
        if self.len < self.capsules.len() {
            self.capsules[self.len] = Capsule { a, b, r };
            self.len += 1;
        }
    }
    fn add_torso(&mut self, spine: [Option<(Quat, Vec3)>; 8], scale: f32) {
        let [pelvis, s1, s2, s3, s4, s5, head, neck] = spine;
        for (start, end, r) in [
            (s1, s2, 0.105), (s2, s3, 0.115), (s3, s4, 0.13), (s4, s5, 0.142),
        ] {
            if let (Some((_, a)), Some((_, b))) = (start, end) {
                self.add(a, b, r * scale);
            }
        }
        if let Some((q, p)) = pelvis {
            let side = q.rotate_vec(Vec3::new(0., 0., 0.065 * scale));
            self.add(p.sub(side), p.add(side), 0.105 * scale);
        }
        if let Some((q, p)) = head {
            if let Some((_, n)) = neck.or(s5) {
                self.neck(n, p, scale);
            }
            self.add(p, p.add(q.rotate_vec(Vec3::new(0.095 * scale, 0., 0.))), 0.093 * scale);
        }
    }

    // +Y in each spine frame points anteriorly, also for supine actors.
    // Keep the existing back radii; cover the pelvis gap and lateral chest
    // without enlarging the clearance behind the trunk or in the armpit.
    fn add_front(&mut self, spine: [Option<(Quat, Vec3)>; 8], scale: f32) {
        let [pelvis, s1, s2, s3, s4, s5, _, _] = spine;
        if let (Some((_, p)), Some((q, a))) = (pelvis,s1) {
            let f = q.rotate_vec(Vec3::new(0.,0.024*scale,0.));
            self.add(p.add(f),a.add(f),0.105*scale);
        }
        if let (Some((q,a)), Some((r,b))) = (s1,s3.or(s2)) {
            let f = Vec3::new(0.,0.041*scale,0.);
            self.add(a.add(q.rotate_vec(f)),b.add(r.rotate_vec(f)),0.102*scale);
        }
        if let Some((q,p)) = s4.or(s5) {
            let center = p.add(q.rotate_vec(Vec3::new(0.,0.062*scale,0.)));
            let side = q.rotate_vec(Vec3::new(0.,0.,0.064*scale));
            self.add(center.sub(side),center.add(side),0.105*scale);
        }
    }

    fn add_thigh(&mut self, side: usize, hip: Vec3, end: Vec3, scale: f32) {
        // Never recover the thigh via len - 1: a full buffer rejects inserts.
        let Some(slot) = self.thighs.get_mut(side) else { return };
        let r = 0.085 * scale;
        *slot = Some(Capsule { a: hip, b: end, r });
        self.add(hip, end, r);
        self.add(hip, hip.lerp(end, 0.42), 0.096 * scale);
    }

    fn neck(&mut self, neck: Vec3, head: Vec3, scale: f32) {
        self.add(neck, head, 0.066 * scale);
    }
    fn iter(&self) -> impl Iterator<Item = Capsule> + '_ {
        self.capsules[..self.len.min(self.capsules.len())].iter().copied()
    }
}

// Tangential support only. Measure in stage axes so moving the scene does
// not pin a hand or foot to its old world position. Never modify Z here.
#[derive(Clone, Copy, Default)]
struct SupportSample {
    frame: Option<u64>,
    point: Vec3,
    accumulated: Vec3,
    offset: Vec3,
    confidence: f32,
}

#[derive(Default)]
struct SupportMemory(std::cell::Cell<(SupportSample, SupportSample)>);

impl SupportMemory {
    fn offset(&self, frame: u64, dt: f32, point: Vec3, gap: f32, enabled: bool) -> Vec3 {
        let (prior, last) = self.0.get();
        let prev = if last.frame == Some(frame) {
            prior
        } else if last.frame == Some(frame.wrapping_sub(1)) {
            last
        } else {
            SupportSample::default()
        };
        let dt = motion_dt(dt);
        if !enabled || !finite_vec(point) || !gap.is_finite() || gap > 0.040 || gap < -0.12 {
            self.0
                .set((SupportSample::default(), SupportSample::default()));
            return Vec3::ZERO;
        }
        if dt == 0. && prev.frame.is_some() {
            self.0.set((
                prev,
                SupportSample {
                    frame: Some(frame),
                    point,
                    ..prev
                },
            ));
            return prev.offset;
        }
        let mut sample = SupportSample {
            frame: Some(frame),
            point,
            ..Default::default()
        };
        if prev.frame.is_some() && dt > 0. && prev.point.dist(point) < 0.060 {
            let d = prev.point.sub(point);
            let xy = Vec3::new(d.x, d.y, 0.);
            let speed = xy.len_sq().sqrt() / dt;
            let near = 1. - smoothstep((gap - 0.004) / 0.022);
            let slow = 1. - smoothstep((speed - 0.045) / 0.12);
            let planted = near * slow * (1. - smoothstep((d.z.abs() / dt - 0.08) / 0.16));
            let tau = if planted > prev.confidence {
                0.052
            } else {
                0.023
            };
            sample.confidence = planted + (prev.confidence - planted) * (-dt / tau).exp();
            // Integrate the leaky anchor over this time interval. Feeding the
            // displayed (attenuated) offset back into the state would apply
            // the height fade and soft limit once per rendered frame.
            // Match the old release rate at 60 Hz for partial contact so
            // lifting a palm does not create a stronger horizontal hold.
            let release = -60. * near.max(1e-6).ln();
            let decay = dt * (1. / (0.020 + 0.29 * planted) + release);
            let gain = -(-decay).exp_m1() / decay.max(f32::MIN_POSITIVE);
            let confidence = 0.5 * (prev.confidence + sample.confidence);
            let candidate = prev.accumulated.scale((-decay).exp())
                .add(xy.scale(confidence * planted * gain));
            let length = candidate.len_sq().sqrt();
            let cap = 0.012;
            let weight = if length > 0.008 {
                (0.008 + 0.004 * ((length - 0.008) / 0.004).tanh()) / length
            } else {
                1.
            };
            // Keep a small headroom for the soft limit, never store hidden
            // pressure while airborne or after an abrupt change of direction.
            sample.accumulated = candidate.scale((0.016 / length.max(0.016)).min(1.));
            if near <= 0. {
                sample.accumulated = Vec3::ZERO;
                sample.confidence = 0.;
            }
            sample.offset = candidate.scale(weight.min(cap / length.max(1e-6)) * near);
        }
        self.0.set((prev, sample));
        sample.offset
    }
}

fn support_offset(
    memory: &SupportMemory,
    frame: u64,
    dt: f32,
    origin: Vec3,
    yaw: f32,
    point: Vec3,
    gap: f32,
    enabled: bool,
) -> Vec3 {
    if !yaw.is_finite() {
        return memory.offset(frame, dt, Vec3::ZERO, gap, false);
    }
    memory
        .offset(frame, dt, point.sub(origin).rotate_z(-yaw), gap, enabled)
        .rotate_z(yaw)
}

fn foot_support(ankle: Vec3, foot: Quat, scale: f32, floor_z: f32) -> (Vec3, f32) {
    // Use the metatarsal area rather than the animated tip of a toe.
    let ball = ankle.add(foot.rotate_vec(Vec3::new(0.115 * scale, 0., 0.)));
    let gap = (ankle.z - 0.048 * scale).min(ball.z - 0.020 * scale) - floor_z;
    (ankle.lerp(ball, 0.65), gap)
}

fn palm_support(wrist: Vec3, palm: Vec3, floor_z: f32) -> (Vec3, f32) {
    let gap = (wrist.z - 0.030).min(wrist.z + palm.z - 0.035) - floor_z;
    (wrist.add(palm.scale(0.75)), gap)
}

// Avoid the 0.08 degree dead band of the general aiming helper. A tiny
// change at the shoulder can otherwise become a visible step at the palm.
fn contact_delta(from: Vec3, to: Vec3) -> Quat {
    let (Some(a), Some(b)) = (unit_vec(from), unit_vec(to)) else {
        return Quat::IDENTITY;
    };
    let axis = a.cross(b);
    let dot = a.dot(b).clamp(-1., 1.);
    if dot < -0.9999 {
        return quat_from_to_clamped(from, to, std::f32::consts::PI);
    }
    unit_quat(Quat::new(axis.x, axis.y, axis.z, 1. + dot)).unwrap_or(Quat::IDENTITY)
}

fn support_reach_weight(s: Vec3, e: Vec3, w: Vec3) -> f32 {
    let (Some(a), Some(b)) = (unit_vec(e.sub(s)), unit_vec(w.sub(e))) else {
        return 0.;
    };
    // Do not turn a sub-millimetre support offset into a forced opening
    // of an already tightly folded limb at the IK solver's 150 degree limit.
    let cos = a.dot(b);
    // Also fade out near full extension where a tiny shift can buckle a knee.
    smoothstep((cos + 0.84) / 0.12) * smoothstep((0.999 - cos) / 0.04)
}

#[cfg(test)]
mod support_tests {
    use super::*;
    fn drift(fps: u64, gap: f32, speed: f32) -> f32 {
        let m = SupportMemory::default();
        let dt = 1. / fps as f32;
        let mut a = Vec3::ZERO;
        for i in 0..=fps * 2 {
            let p = Vec3::new(speed * i as f32 * dt, 0., gap);
            a = m.offset(i, dt, p, gap, true);
        }
        -a.x * 1000.
    }

    #[test]
    fn partial_contact_matches_across_frame_rates() {
        for gap in [0., 0.008, 0.012, 0.016] {
            let reference = drift(60, gap, 0.042);
            if gap == 0.008 {
                assert!((3.0..4.2).contains(&reference));
            }
            for fps in [18, 20, 30, 60, 120] {
                let mm = drift(fps, gap, 0.042);
                println!("DRIFT;{gap};{fps};{mm:.4}");
                assert!((mm - reference).abs() < 0.05);
            }
        }
    }

    #[test]
    fn paused_motion_does_not_create_velocity_on_resume() {
        let m = SupportMemory::default();
        for i in 0..=30 {
            m.offset(i, 0.02, Vec3::new(i as f32 * 0.0006, 0., 0.), 0., true);
        }
        let p = Vec3::new(0.030, 0., 0.);
        let paused = m.offset(31, 0., p, 0., true);
        let resumed = m.offset(32, 0.02, p, 0., true);
        assert!(paused.x < -0.003 && resumed.dist(paused) < 0.0007);
    }

    #[test]
    fn planted_wrist_after_ik() {
        for fps in [18, 20, 30, 60, 120] {
            let mem = SupportMemory::default();
            let dt = 1. / fps as f32;
            let s = Vec3::new(0., 0., 0.49);
            let e = Vec3::new(0.20, 0., 0.30);
            let mut before = 0.;
            let mut after = 0.;
            let mut old = (0f32, 0f32);
            let mut prev = HandHistory::default();
            for i in 0..=fps * 5 {
                let x = 0.003 * (3. * std::f32::consts::PI * i as f32 * dt).sin();
                let w = Vec3::new(x, 0., 0.028);
                let palm = Vec3::new(0.07, 0., 0.);
                let (point, gap) = palm_support(w, palm, 0.);
                prev.support = mem
                    .offset(i, dt, point, gap, true)
                    .scale(support_reach_weight(s, e, w));
                let arm = ArmChainState {
                    shoulder: s,
                    elbow: e,
                    wrist: w,
                    hand_orientation: Quat::IDENTITY,
                };
                let goal = contact_goal(arm, palm, &[Body::default(); 2], prev, dt, 0.).unwrap();
                let (g, _, _) = contact_rotations(s, e, w, goal, [0.79, 0.87], 0.036);
                assert!(g.wrist.z >= 0.03599);
                assert!((g.elbow.dist(g.wrist) - e.dist(w)).abs() < 1e-5);
                prev.pole = g.pole;
                prev.offset = g.wrist.sub(w).sub(prev.support);
                if i > fps {
                    before += (x - old.0).abs();
                    after += (g.wrist.x - old.1).abs();
                }
                old = (x, g.wrist.x);
            }
            println!("APPUI;{fps};{:.3};{:.3}", before * 1000., after * 1000.);
            assert!(after < before * 0.50);
        }
    }
    #[test]
    fn foot_drift_bounded_and_liftoff_resets() {
        let m = SupportMemory::default();
        for i in 0..300 {
            let (p, g) = foot_support(
                Vec3::new(0.0007 * i as f32, 0., 0.048),
                Quat::IDENTITY,
                1.,
                0.,
            );
            let a = m.offset(i, 0.02, p, g, true);
            assert!(a.z == 0. && a.len_sq() <= 0.01201f32.powi(2));
            if i > 100 {
                assert!(a.x < -0.003);
            }
            assert!(m.offset(i, 0.02, p, g, true).dist(a) < 1e-7);
        }
        for (i, g) in [(300, 0.06), (301, 0.), (302, f32::NAN), (304, 0.)] {
            assert_eq!(
                m.offset(i, 0.02, Vec3::new(0.21, 0., 0.), g, true).len_sq(),
                0.
            );
        }
    }
    #[test]
    fn anchor_follows_stage_and_releases_fast_motion() {
        let m = SupportMemory::default();
        let p = Vec3::new(0.4, 0.3, 0.);
        let origin = Vec3::new(1., 2., 3.);
        m.offset(0, 0.02, p, 0., true);
        assert!(
            support_offset(
                &m,
                1,
                0.02,
                origin,
                1.,
                origin.add(p.rotate_z(1.)),
                0.,
                true
            )
            .len_sq()
                < 1e-12
        );
        for i in 2..40 {
            m.offset(
                i,
                0.02,
                p.add(Vec3::new(i as f32 * 0.0006, 0., 0.)),
                0.,
                true,
            );
        }
        assert!(m.offset(40, 0.02, p, 0., true).len_sq() < 0.005f32.powi(2));
        assert_eq!(m.offset(41, 0.02, p, 0., false).len_sq(), 0.);
    }
    #[test]
    fn tiny_aim_change_and_straight_guard() {
        let a = Vec3::new(1., 0., 0.);
        let b = Vec3::new(1., 0.0003, 0.);
        assert!(contact_delta(a, b).rotate_vec(a).dist(b) < 1e-6);
        assert_eq!(support_reach_weight(Vec3::ZERO, a, a.scale(2.)), 0.);
        assert_eq!(support_reach_weight(Vec3::ZERO, a, Vec3::ZERO), 0.);
    }
}

#[derive(Clone, Copy, Default)]
struct HandHistory {
    support: Vec3,
    frame: Option<u64>,
    offset: Vec3,
    pole: Vec3,
}

#[derive(Clone, Copy)]
struct ArmGoal {
    elbow: Vec3,
    wrist: Vec3,
    pole: Vec3,
}

// +X points along the palm / metatarsals on both reference rigs.
fn bound_distal(bind: Quat, local: Quat, ankle: bool, soften: bool) -> Quat {
    let d = bind.conj().mul(local).normalize();
    let twist = unit_quat(Quat::new(d.x, 0., 0., d.w)).unwrap_or(Quat::IDENTITY);
    let swing = d.mul(twist.conj()).normalize();
    let soft = |q: Quat, cap: f32| {
        let angle = quat_angle_rad(q).to_degrees();
        if !soften {
            return if angle > cap { scaled_quat_delta(q, cap / angle) } else { q };
        }
        let start = cap * 0.78;
        if angle <= start {
            q
        } else {
            let width = cap - start;
            let limited = start + width * ((angle - start) / width).tanh();
            scaled_quat_delta(q, limited / angle)
        }
    };
    let (bend, roll) = if ankle { (52., 24.) } else { (80., 68.) };
    bind.mul(soft(swing, bend)).mul(soft(twist, roll)).normalize()
}

// Smooth maximum with a 6 degree minimum and identity above 8 degrees.
fn guarded_bend(deg: f32) -> f32 {
    if deg < 8. { 6. + (deg - 4.).max(0.).powi(2) / 8. } else { deg }
}

fn nearly_straight(s: Vec3, e: Vec3, w: Vec3) -> bool {
    let a = e.sub(s);
    let b = w.sub(e);
    a.dot(b) > 8_f32.to_radians().cos() * (a.len_sq() * b.len_sq()).sqrt()
}

// A C1 spline still has to cross any gap between its end keys in one
// sample. Repair only statistical outliers on the private playback copy.
fn rotation_gap(a: Quat, b: Quat) -> f32 {
    let d = a.conj().mul(b);
    2. * (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().atan2(d.w.abs())
}

fn seam_width<T: Copy>(
    v: &[T],
    fps: f32,
    minimum: f32,
    rate: f32,
    distance: impl Fn(T, T) -> f32,
) -> usize {
    if v.len() < 12 || !fps.is_finite() || fps <= 0. {
        return 0;
    }
    let (Some(&a), Some(&b)) = (v.first(), v.last()) else {
        return 0;
    };
    let jump = distance(a, b);
    if !jump.is_finite() || jump <= minimum {
        return 0;
    }
    // Stop scanning as soon as the jump is consistent with the authored motion.
    if v.windows(2).any(|p| distance(p[0], p[1]) * 1.5 >= jump) {
        return 0;
    }
    let seconds = (0.75 * jump / rate).clamp(0.12, 0.65);
    ((seconds * fps).ceil() as usize).max(3).min(v.len() / 4)
}

fn bridge_edges<T: Copy>(v: &mut [T], width: usize, apply: impl Fn(T, f32) -> T) {
    if width == 0 || width > v.len() / 2 {
        return;
    }
    let (start, end) = v.split_at_mut(width);
    for (i, (a, b)) in start.iter_mut().zip(end.iter_mut().rev()).enumerate() {
        let x = (i as f32 + 0.5) / width as f32;
        // Symmetric half-Hermite offset, with zero slope at the inner ends.
        let w = 0.5 - 0.75 * x + 0.25 * x * x * x;
        *a = apply(*a, w);
        *b = apply(*b, -w);
    }
}

fn repair_loop(clip: &mut ActorClip, fps: f32) {
    let root = joaat32("SKEL_ROOT");
    let pelvis = joaat32("SKEL_Pelvis");
    for tr in &mut clip.tracks {
        if let Some(keys) = tr.rot.as_deref_mut() {
            let width = seam_width(
                keys,
                fps,
                2_f32.to_radians(),
                110_f32.to_radians(),
                rotation_gap,
            );
            if width > 0
                && let (Some(&a), Some(&b)) = (keys.first(), keys.last())
                && let Some(d) = unit_quat(a.conj().mul(aligned(a, b)))
            {
                bridge_edges(keys, width, |q, w| {
                    let step = Quat::IDENTITY.slerp(d, w.abs());
                    q.mul(if w < 0. { step.conj() } else { step }).normalize()
                });
            }
        }
        if (tr.bone_hash == root || tr.bone_hash == pelvis)
            && let Some(keys) = tr.trans.as_deref_mut()
        {
            let width = seam_width(keys, fps, 0.002, 0.085, Vec3::dist);
            if width > 0
                && let (Some(&a), Some(&b)) = (keys.first(), keys.last())
            {
                let d = b.sub(a);
                bridge_edges(keys, width, |v, w| v.add(d.scale(w)));
            }
        }
    }
}

// Project the historical bend plane onto the new reach axis. At near-zero
// flexion, a few millimetres of tracking noise can reverse the measured pole.
fn stable_pole(bend: Vec3, dir: Vec3, old: Vec3) -> Option<Vec3> {
    let project = |p: Vec3| unit_vec(p.sub(dir.scale(dir.dot(p))));
    let Some(prior) = project(old) else {
        return project(bend);
    };
    let Some(measured) = project(bend) else {
        return Some(prior);
    };
    let length = bend.len_sq().sqrt();
    let t = smoothstep((length - 0.004) / 0.011);
    if t <= 0. {
        return Some(prior);
    }
    if t >= 1. {
        return Some(measured);
    }
    let sin = dir.dot(prior.cross(measured));
    let cos = prior.dot(measured).clamp(-1., 1.);
    let angle = if cos < -0.99999 {
        std::f32::consts::PI
    } else {
        sin.atan2(cos)
    };
    unit_vec(Quat::from_axis_angle(dir, t * angle).rotate_vec(prior))
}

// Fade into a shared angular limit instead of discarding the entire IK
// correction when a single segment crosses the threshold.
fn contact_rotations(
    s: Vec3,
    e: Vec3,
    w: Vec3,
    goal: ArmGoal,
    limits: [f32; 2],
    floor: f32,
) -> (ArmGoal, Quat, Quat) {
    let u = e.sub(s);
    let f = w.sub(e);
    let du = contact_delta(u, goal.elbow.sub(s));
    let df = contact_delta(f, goal.wrist.sub(goal.elbow));
    let ratio = (quat_angle_rad(du) / limits[0]).max(quat_angle_rad(df) / limits[1]);
    let pose = |amount: f32| {
        let a = Quat::IDENTITY.slerp(du, amount);
        let b = Quat::IDENTITY.slerp(df, amount);
        let elbow = s.add(a.rotate_vec(u));
        let wrist = elbow.add(b.rotate_vec(f));
        let n = unit_vec(wrist.sub(s)).unwrap_or_default();
        let v = elbow.sub(s);
        let pole = unit_vec(v.sub(n.scale(v.dot(n)))).unwrap_or(goal.pole);
        (ArmGoal { elbow, wrist, pole }, a, b)
    };
    if ratio <= 0.85 {
        return pose(1.);
    }
    let mut lo = (0.85 + 0.15 * ((ratio - 0.85) / 0.15).tanh()) / ratio;
    let limited = pose(lo);
    if limited.0.wrist.z >= floor {
        return limited;
    }
    // A supporting palm takes precedence. Restore only the fraction
    // necessary to clear the plane, never scale the lengths of the bones.
    let mut hi = 1.;
    let mut clear = pose(hi);
    if clear.0.wrist.z < floor {
        return clear;
    }
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        let candidate = pose(mid);
        if candidate.0.wrist.z >= floor {
            hi = mid;
            clear = candidate;
        } else {
            lo = mid;
        }
    }
    clear
}

#[cfg(test)]
mod continuity_tests {
    use super::*;
    const X: Vec3 = Vec3::new(1., 0., 0.);
    const Y: Vec3 = Vec3::new(0., 1., 0.);
    const Z: Vec3 = Vec3::new(0., 0., 1.);

    #[test]
    fn pole_does_not_flip_across_extension() {
        let w = X.scale(0.56);
        let mut pole = Y;
        let mut last = None;
        for mm in (-4..=4).rev() {
            let e = Vec3::new(0.30, mm as f32 * 0.001, 0.);
            let g = reach(Vec3::ZERO, e, w, w, pole).unwrap();
            assert!(g.pole.dot(Y) > 0.999);
            if let Some(p) = last {
                assert!(g.elbow.dist(p) < 0.001);
            }
            last = Some(g.elbow);
            pole = g.pole;
        }
    }

    #[test]
    fn angular_limit_is_continuous_for_hands_and_feet() {
        for limits in [[0.35, 0.35], [0.79, 0.87]] {
            let e = X.scale(0.29);
            let w = X.scale(0.55);
            let mut last = None;
            for step in -25..=25 {
                let r = Quat::from_axis_angle(Z, limits[0] + step as f32 * 0.001);
                let goal = ArmGoal {
                    elbow: r.rotate_vec(e),
                    wrist: r.rotate_vec(w),
                    pole: Y,
                };
                let (g, a, b) = contact_rotations(Vec3::ZERO, e, w, goal, limits, -1.);
                assert!(
                    quat_angle_rad(a) <= limits[0] + 1e-5 && quat_angle_rad(b) <= limits[1] + 1e-5
                );
                assert!(g.wrist.y > 0.15);
                assert!((g.elbow.dist(Vec3::ZERO) - 0.29).abs() < 1e-5);
                assert!((g.wrist.dist(g.elbow) - 0.26).abs() < 1e-5);
                if let Some(p) = last {
                    assert!(g.wrist.dist(p) < 0.001);
                }
                last = Some(g.wrist);
            }
        }
    }

    #[test]
    fn floor_has_priority_over_soft_joint_limit() {
        let e = X.scale(0.3);
        let w = X.scale(0.56);
        let g = ArmGoal {
            elbow: Z.scale(0.30),
            wrist: Z.scale(0.56),
            pole: Y,
        };
        let (actual, _, _) = contact_rotations(Vec3::ZERO, e, w, g, [0.79, 0.87], 0.49);
        assert!(actual.wrist.z >= 0.49 && actual.wrist.z < 0.491);
    }

    #[test]
    fn smooth_and_antipodal_channels_remain_intact() {
        let mut keys = vec![Quat::IDENTITY; 40];
        keys[39] = Quat::new(0., 0., 0., -1.);
        assert_eq!(seam_width(&keys, 30., 0.035, 2., rotation_gap), 0);
        let mut v = vec![Vec3::ZERO; 40];
        v[39] = X.scale(0.004);
        assert_eq!(seam_width(&v, 30., 0.002, 0.1, Vec3::dist), 0);
        assert_eq!(seam_width::<Vec3>(&[], 30., 0.002, 0.1, Vec3::dist), 0);
        let mut line: Vec<_> = (0..60).map(|i| X.scale(0.001 * i as f32)).collect();
        let initial = line.clone();
        let width = seam_width(&line, 30., 0.002, 0.085, Vec3::dist);
        let gap = line[59].sub(line[0]);
        bridge_edges(&mut line, width, |v, w| v.add(gap.scale(w)));
        assert_eq!(&line[15..45], &initial[15..45]);
        assert!(line[0].dist(line[59]) < 0.004);
    }

    fn peak<T: Copy>(v: &[T], dist: impl Fn(T, T) -> f32) -> (f32, f32) {
        let gap = dist(v[0], v[v.len() - 1]);
        let interior = v.windows(2).map(|x| dist(x[0], x[1])).fold(0_f32, f32::max);
        (gap, interior)
    }
    #[test]
    fn measure_bundled_loop_edges() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
        if !root.is_dir() {
            return;
        }
        let mut total = 0;
        for dir in std::fs::read_dir(&root).unwrap().flatten() {
            if !dir.path().is_dir() {
                continue;
            }
            for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("panim") {
                    continue;
                }
                let clip = crate::pack::parse_panim(&std::fs::read(&path).unwrap()).unwrap();
                total += 1;
                let (n, _) = loop_grid(&clip.actors, clip.frame_count, clip.fps, clip.looping);
                if !clip.looping || n != clip.frame_count {
                    continue;
                }
                for (id, actor) in clip.actors.iter().enumerate() {
                    let mut out = actor.clone();
                    repair_loop(&mut out, clip.fps);
                    for (a, b) in actor.tracks.iter().zip(&out.tracks) {
                        let report =
                            |unit: &str, (old, inside): (f32, f32), (new, after): (f32, f32)| {
                                assert!(new < old && after <= old + 1e-4);
                                println!(
                                    "EDGE;{};{id};{};{unit};{old:.5};{new:.5};{inside:.5};{after:.5}",
                                    path.strip_prefix(&root).unwrap().display(),
                                    a.bone_hash
                                );
                            };
                        if let (Some(x), Some(y)) = (&a.rot, &b.rot)
                            && x != y
                        {
                            let angle = |p, q| rotation_gap(p, q).to_degrees();
                            assert!(y.iter().all(|q| finite_quat(*q)));
                            assert_eq!(x[x.len() / 2], y[y.len() / 2]);
                            report("deg", peak(x, angle), peak(y, angle));
                        }
                        if let (Some(x), Some(y)) = (&a.trans, &b.trans)
                            && x != y
                        {
                            let mm = |p: Vec3, q| 1000. * p.dist(q);
                            assert!(y.iter().all(|p| finite_vec(*p)));
                            report("mm", peak(x, mm), peak(y, mm));
                        }
                    }
                }
            }
        }
        assert!(total > 0);
    }
}

fn reach(s: Vec3, e: Vec3, w: Vec3, target: Vec3, old_pole: Vec3) -> Option<ArmGoal> {
    let a = s.dist(e);
    let b = e.dist(w);
    if !(0.05..1.0).contains(&a) || !(0.05..1.0).contains(&b) {
        return None;
    }
    let initial = unit_vec(w.sub(s)).or_else(|| unit_vec(e.sub(s)))?;
    let direction = unit_vec(target.sub(s)).unwrap_or(initial);
    let rejection = |p: Vec3, n: Vec3| p.sub(n.scale(n.dot(p)));
    let bend = rejection(e.sub(s), initial);
    let pole = stable_pole(bend, direction, old_pole)
        .or_else(|| unit_vec(rejection(Vec3::new(0., 0., -1.), direction)))
        .or_else(|| unit_vec(rejection(Vec3::new(0., 1., 0.), direction)))?;
    // Never stretch a segment. Preserve ordinary bends exactly.
    let radius = |deg: f32| (a * a + b * b + 2. * a * b * deg.to_radians().cos()).sqrt();
    let d = s.dist(target).clamp(radius(150.), a + b);
    let d = if d > radius(8.) {
        let cos = ((d * d - a * a - b * b) / (2. * a * b)).clamp(-1., 1.);
        radius(guarded_bend(cos.acos().to_degrees()))
    } else { d };
    let x = (a * a - b * b + d * d) / (2. * d);
    let y = (a * a - x * x).max(0.).sqrt();
    Some(ArmGoal {
        elbow: s.add(direction.scale(x)).add(pole.scale(y)),
        wrist: s.add(direction.scale(d)),
        pole,
    })
}

fn contact_goal(
    arm: ArmChainState,
    palm: Vec3,
    bodies: &[Body; 2],
    prev: HandHistory,
    dt: f32,
    floor_z: f32,
) -> Option<ArmGoal> {
    let ArmChainState {
        shoulder: s,
        elbow: e,
        wrist: w,
        ..
    } = arm;
    let min_z = floor_z + 0.030_f32.max(0.035 - palm.z) + 0.001;
    let probes = [(Vec3::ZERO, 0.026), (palm.scale(0.5), 0.032), (palm, 0.035)];
    let project = |mut p: Vec3| {
        for c in bodies.iter().flat_map(Body::iter) {
            for (off, r) in probes {
                p = p.add(c.push(p.add(off), r, s.sub(p)));
            }
        }
        p.z = p.z.max(min_z);
        p
    };
    let penetration = |p: Vec3| {
        bodies
            .iter()
            .flat_map(Body::iter)
            .flat_map(|c| probes.map(|(off,r)| c.push(p.add(off), r, s.sub(p)).len_sq()))
            .fold(0.0_f32, f32::max)
            .sqrt()
    };
    // Stabilize the intended support first. Body collisions and the floor
    // remain authoritative. Do not feed the anchor back into collision history.
    let supported = w.add(prev.support);
    let raw = project(supported).sub(supported);
    // Allow deep intersections to reach the surface. Keep the 14 cm budget
    // for ordinary contacts, including release of the filtered offset.
    let budget = raw.len_sq().sqrt().clamp(0.14, 0.195);
    let offset = prev
        .offset
        .lerp(raw, 1. - (-dt.clamp(0.004, 0.05) / 0.055).exp());
    if offset.len_sq().max(raw.len_sq()).max(prev.support.len_sq()) < 1e-10 && !nearly_straight(s, e, w) {
        return None;
    }
    let mut target = supported.add(offset);
    let mut best = None;
    let mut score = f32::INFINITY;
    // Re-project after filtering so smoothing cannot leave a feasible
    // contact inside. Alternate reach and contact for intersecting proxies.
    for _ in 0..6 {
        let p = project(target);
        let delta = p.sub(w);
        let mut constrained = w.add(delta.scale(budget / delta.len_sq().sqrt().max(budget)));
        // Floor takes precedence over smoothing, the collision budget and reach.
        constrained.z = constrained.z.max(min_z);
        let mut goal = reach(s, e, w, constrained, prev.pole)?;
        if goal.wrist.z < min_z {
            // Intersect the reachable sphere with the floor plane.
            let r = s.dist(goal.wrist);
            let dz = (min_z - s.z).min(r);
            let xy = (r * r - dz * dz).max(0.).sqrt();
            let dir = unit_vec(Vec3::new(constrained.x - s.x, constrained.y - s.y, 0.))
                .unwrap_or(Vec3::new(1., 0., 0.));
            let mut projected = s.add(dir.scale(xy));
            projected.z = s.z + dz;
            goal = reach(s, e, w, projected, prev.pole)?;
        }
        let error = penetration(goal.wrist);
        if error < score {
            score = error;
            best = Some(goal)
        }
        if error < 0.0001 {
            break;
        }
        target = goal.wrist;
    }
    // Do not trade a shallow contact for a deeper one in a narrow gap.
    if w.z >= min_z && score > penetration(w) + 0.0001 {
        None
    } else {
        best
    }
}

struct ContactRig {
    palm_supports: [SupportMemory; 2],
    foot_supports: [SupportMemory; 2],
    torso: [i32; 8],
    legs: [[i32; 3]; 2],
    arms: [Option<[i32; 4]>; 2],
    body: std::cell::Cell<Body>,
    // Retain the previous input as well as this frame's output so a second
    // hook in one frame never filters or flexes the same target twice.
    hands: [std::cell::Cell<(HandHistory, HandHistory)>; 2],
}

impl ContactRig {
    fn resolve(skel: usize) -> Self {
        let id = |name: &str| {
            if skel == 0 {
                -1
            } else {
                bone_index_from_tag(skel, joaat32(name)).unwrap_or(-1)
            }
        };
        let limb = |side: &str, n: &str| id(&format!("SKEL_{side}_{n}"));
        let arms = ["L", "R"].map(|side| {
            let ids = ["Clavicle", "UpperArm", "Forearm", "Hand"].map(|n| limb(side, n));
            (ids[0] >= 0
                && ids
                    .windows(2)
                    .all(|p| p[1] >= 0 && part0_parent(skel, p[1]) == p[0]))
            .then_some(ids)
        });
        Self {
            palm_supports: Default::default(),
            foot_supports: Default::default(),
            torso: [
                "SKEL_Pelvis",
                "SKEL_Spine1",
                "SKEL_Spine2",
                "SKEL_Spine3",
                "SKEL_Spine4",
                "SKEL_Spine5",
                "SKEL_Head",
                "SKEL_Neck0",
            ]
            .map(id),
            legs: ["L", "R"].map(|side| ["Thigh", "Calf", "Foot"].map(|n| limb(side, n))),
            arms,
            body: Default::default(),
            hands: Default::default(),
        }
    }
}

// Object buffers belong exclusively to the current hook. Exchange only
// value snapshots in a common world frame under DRIVER, never partner pointers.
unsafe fn solve_contacts(
    st: &DriverState,
    idx: usize,
    actor: &ActorPoseSlot,
    origin: Vec3,
    yaw: f32,
    contacts: &mut [FingerContact; 2],
) {
    let skel = actor.skel;
    let rig = &actor.limb_helpers.contacts;
    let (Some(buf), Some(n), Some(count)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D8) },
        unsafe { rd::<i32>(skel + 0x1D0) },
    ) else {
        return;
    };
    if idx > 1
        || !is_valid_ptr(buf)
        || n <= 0
        || count <= 0
        || count > unsafe { rd::<i32>(skel + 0x1D4) }.unwrap_or(0)
    {
        return;
    }
    let n = n as usize;
    let objects = buf + n * 0x30 + 0x30;
    let remap = objects + n * 0x30;
    let slot = |i: i32| -> Option<usize> {
        if !(0..count).contains(&i) {
            return None;
        }
        let k = unsafe { rd::<i16>(remap + i as usize * 2) }? as usize;
        (k < n).then_some(k)
    };
    let world = Quat::from_axis_angle(Vec3::new(0., 0., 1.), yaw);
    let read = |i: i32| -> Option<(Quat, Vec3, usize)> {
        let k = slot(i)?;
        let ptr = objects + k * 0x30;
        let [x, y, z, w] = unsafe { rd::<[f32; 4]>(ptr) }?;
        let q = unit_quat(world.mul(Quat::new(x, y, z, w)))?;
        let [x, y, z] = unsafe { rd::<[f32; 3]>(ptr + 0x10) }?;
        let t = origin.add(world.rotate_vec(Vec3::new(x, y, z)));
        finite_vec(t).then_some((q, t, buf + k * 0x30))
    };
    let mut body = Body {
        frame: st.sim_frame,
        ..Default::default()
    };
    let spine = rig.torso.map(read);
    let scale = match (spine[1], spine[5]) {
        (Some((_, a, _)), Some((_, b, _))) => (a.dist(b) / 0.30).clamp(0.8, 1.2),
        _ => 1.,
    };
    let torso = spine.map(|entry| entry.map(|(q, p, _)| (q, p)));
    body.add_torso(torso, scale);
    body.add_front(torso, scale);
    let other = st.actors.get(1 - idx)
        .and_then(Option::as_ref)
        .map(|a| a.limb_helpers.contacts.body.get())
        .filter(|b| st.sim_frame.wrapping_sub(b.frame) <= 1)
        .unwrap_or_default();
    // The actor origin already includes lift, clip offset and individual nudges.
    // The shared support plane follows only the unlifted stage anchor.
    let floor_z = st.anchor.z - 0.96;
    let tracked = |i| actor.resolved.iter().find(|b| b.bone_idx == i);
    let support = |memory: &SupportMemory, (point,gap): (Vec3,f32), weight:f32| {
        support_offset(memory, st.sim_frame, st.last_dt_secs, st.anchor, st.anchor_yaw,
            point, gap, st.blend >= 1. && weight > 0.).scale(weight)
    };
    for (side, (ids, memory)) in rig.legs.iter().zip(&rig.foot_supports).enumerate() {
        let [Some((u, hip, up)), Some((f, knee, fp)), foot] = ids.map(read) else {
            continue;
        };
        let mut end = knee;
        if let (Some((parent, _, _)), Some((h, ankle, hp)), Some(rb)) =
            (spine[0], foot, tracked(ids[2]))
        {
            if tracked(ids[0]).is_some() && tracked(ids[1]).is_some()
                && part0_parent(skel, ids[0]) == rig.torso[0]
                && part0_parent(skel, ids[1]) == ids[0]
                && part0_parent(skel, ids[2]) == ids[1]
            {
                let toe = h.rotate_vec(Vec3::new(0.10 * scale, 0., 0.));
                let shift = support(memory, foot_support(ankle, h, scale, floor_z),
                    support_reach_weight(hip,knee,ankle));
                let mut target = ankle.add(shift);
                for c in other.thighs.iter().flatten() {
                    for off in [Vec3::ZERO, toe] {
                        let push = c.push(target.add(off), 0.038 * scale, hip.sub(ankle));
                        let depth = push.len_sq().sqrt();
                        target = target.add(push.scale(smoothstep((depth - 0.004) / 0.018)));
                    }
                }
                let delta = target.sub(ankle);
                let target = ankle.add(delta.scale(0.035 / ankle.dist(target).max(0.035)));
                let pole = u.rotate_vec(Vec3::new(0., 1., 0.));
                if (nearly_straight(hip, knee, ankle) || target.dist(ankle) > 0.0001)
                    && let Some(g) = reach(hip, knee, ankle, target, pole)
                {
                    let (g, du, df) = contact_rotations(hip, knee, ankle, g, [0.35; 2], f32::NEG_INFINITY);
                    if finite_quat(du) && finite_quat(df) {
                        let thigh = du.mul(u);
                        let calf = df.mul(f);
                        let locals = [
                            parent.conj().mul(thigh),
                            thigh.conj().mul(calf),
                            bound_distal(rb.q_def, calf.conj().mul(h), true, false),
                        ];
                        if locals.iter().all(|q| finite_quat(*q)) {
                            for (dst, q) in [up, fp, hp].into_iter().zip(locals) {
                                let q = q.normalize();
                                unsafe { std::ptr::write_unaligned(dst as *mut [f32; 4], [q.x, q.y, q.z, q.w]) };
                            }
                            end = g.elbow;
                        }
                    }
                }
            }
        }
        body.add_thigh(side, hip, end, scale);
    }
    rig.body.set(body);
    for (((chain, history), contact), memory) in rig.arms.iter().zip(&rig.hands)
        .zip(contacts.iter_mut()).zip(&rig.palm_supports) {
        let Some(ids) = chain else { continue };
        let touch = |w: Vec3, h: Quat| {
            let palm = w.add(h.rotate_vec(Vec3::new(0.062 * scale, 0., 0.)));
            finger_contact(w, palm, floor_z, [&body, &other])
        };
        if let Some((h, w, _)) = read(ids[3]) {
            *contact = touch(w, h);
        }
        // Every rotation written here must be restored by the clip on the
        // next hook, including repeated updates of one simulation frame.
        if !ids[1..]
            .iter()
            .all(|i| actor.resolved.iter().any(|b| b.bone_idx == *i))
        {
            continue;
        }
        let [
            Some((parent, _, _)),
            Some((u, s, up)),
            Some((f, e, fp)),
            Some((h, w, hp)),
        ] = ids.map(read)
        else {
            continue;
        };
        let (prior, last) = history.get();
        let mut prev = if last.frame == Some(st.sim_frame) {
            prior
        } else if last.frame == Some(st.sim_frame.wrapping_sub(1)) {
            last
        } else {
            HandHistory::default()
        };
        // At full extension the elbow plane is undefined. The forearm
        // bends toward local +Y on both rigs, so the elbow lies on -Y.
        if unit_vec(prev.pole).is_none() {
            prev.pole = u.rotate_vec(Vec3::new(0., -1., 0.));
        }
        let arm = ArmChainState {
            shoulder: s,
            elbow: e,
            wrist: w,
            hand_orientation: h,
        };
        history.set((prev, HandHistory {
            frame: Some(st.sim_frame),
            ..Default::default()
        }));
        let Some(hand) = tracked(ids[3]) else { continue };
        let palm_axis = Vec3::new(0.062 * scale, 0., 0.);
        let mut palm = h.rotate_vec(palm_axis);
        prev.support = support(memory, palm_support(w, palm, floor_z),
            support_reach_weight(s,e,w));
        let mut result = None;
        let mut required = floor_z + 0.030_f32.max(0.035 - palm.z);
        for pass in 0..6 {
            let goal = contact_goal(arm, palm, &[body, other], prev, st.last_dt_secs, floor_z);
            let Some(g) = goal else { break };
            let (g, du, df) = contact_rotations(s, e, w, g, [0.79, 0.87], required);
            let un = du.mul(u);
            let fore = df.mul(f);
            // Do not compress an already softened rotation a second time.
            let local = bound_distal(hand.q_def, fore.conj().mul(h), false, false);
            let locals = [parent.conj().mul(un), un.conj().mul(fore), local];
            result = Some((g, locals));
            let actual = fore.mul(local).rotate_vec(palm_axis);
            if g.wrist.z >= floor_z + 0.030_f32.max(0.035 - actual.z)
                && actual.dist(palm) < 0.001
            {
                break;
            }
            palm = actual;
            required = floor_z + 0.030_f32.max(0.035 - palm.z);
            if pass == 4 && g.wrist.z < required {
                // Last resort if wrist orientation and floor projection oscillate.
                // Clear even a vertically downward palm on the final solve.
                palm = Vec3::new(0., 0., -0.062 * scale);
                required = floor_z + 0.035 - palm.z;
            }
        }
        let Some((g, locals)) = result else { continue };
        if !locals.iter().all(|q| finite_quat(*q)) {
            continue;
        }
        for (dst, q) in [up, fp, hp].into_iter().zip(locals) {
            let q = q.normalize();
            unsafe { std::ptr::write_unaligned(dst as *mut [f32; 4], [q.x, q.y, q.z, q.w]) };
        }
        *contact = touch(g.wrist, parent.mul(locals[0]).mul(locals[1]).mul(locals[2]).normalize());
        history.set((prev, HandHistory {
            frame: Some(st.sim_frame),
            offset: g.wrist.sub(w).sub(prev.support),
            support: Vec3::ZERO,
            pole: g.pole,
        }));
    }
}

#[derive(Clone, Copy, Default)]
struct FingerContact {
    floor: f32,
    body: f32,
}

fn finger_contact(wrist: Vec3, palm: Vec3, floor_z: f32, bodies: [&Body; 2]) -> FingerContact {
    let clearance = (wrist.z - 0.030).min(palm.z - 0.035) - floor_z;
    let floor = 1. - smoothstep((clearance - 0.003) / 0.032);
    let mut body = 0_f32;
    for c in bodies.into_iter().flat_map(Body::iter) {
        let ab = c.b.sub(c.a);
        for (p, r) in [(wrist, 0.026), (palm, 0.035)] {
            let t = (p.sub(c.a).dot(ab) / ab.len_sq().max(1e-10)).clamp(0., 1.);
            let gap = p.dist(c.a.add(ab.scale(t))) - c.r - r;
            body = body.max(1. - smoothstep((gap - 0.005) / 0.025));
        }
    }
    FingerContact { floor, body }
}

// Maximum angular excursion from frame zero, measured once at stage load.
// atan2 keeps sub-degree motion measurable even near the identity; q and -q agree.
fn digit_weight(keys: Option<&[Quat]>, toe: bool) -> f32 {
    let Some((first, rest)) = keys.and_then(|k| k.split_first()) else {
        return 1.;
    };
    let mut peak = 0_f32;
    for q in rest {
        let d = first.conj().mul(*q);
        let sin = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
        peak = peak.max(2. * sin.atan2(d.w.abs()).to_degrees());
        if peak >= if toe { 0.001 } else { 2. } {
            return 0.;
        }
    }
    if toe {
        1.
    } else {
        1. - smoothstep((peak - 0.15) / 1.85)
    }
}

fn finger_pose(
    q: Quat,
    digit: usize,
    joint: usize,
    side: usize,
    c: FingerContact,
    weight: f32,
) -> Quat {
    if weight <= 0. {
        return q;
    }
    // Both rigs curl about -Z. Finger10/20/30/40 are metacarpals;
    // their bind spread and roll must survive even on a flat track.
    let z = Vec3::new(0., 0., 1.);
    let mirror = if side == 0 { 1. } else { -1. };
    let extra = (1. - c.floor) * (1. + 0.42 * c.body);
    let delta = if digit == 0 && joint == 0 {
        Quat::from_axis_angle(Vec3::new(0., 1., 0.), mirror * 0.085 * extra)
    } else if joint == 0 {
        Quat::from_axis_angle(z, -0.012 * digit as f32 * extra)
    } else {
        let rest = if digit == 0 {
            [0., 19., 13.]
        } else {
            [0., 14. + 3. * digit as f32, 18. + 4. * digit as f32]
        };
        let Some(&angle) = rest.get(joint) else { return q };
        let target = -angle * extra - 3. * c.floor;
        let twist = wrap_clavicle_deg(2. * q.z.atan2(q.w).to_degrees());
        // Retain intentional static grasps. Only bias their flexion, never erase them.
        let limit = if digit == 0 {
            6.
        } else {
            10. + 2. * digit as f32 + 7. * c.floor + 3. * c.body
        };
        Quat::from_axis_angle(
            z,
            ((target - twist).clamp(-limit, limit) * 0.78).to_radians(),
        )
    };
    q.mul(scaled_quat_delta(delta, weight)).normalize()
}

fn toe_pose(q: Quat, toe: Quat, ankle: Quat, child: bool, outer: bool, weight: f32) -> Quat {
    if weight <= 0. {
        return q;
    }
    let pitch = |d: Quat| wrap_clavicle_deg(2. * d.z.atan2(d.w).to_degrees());
    // Children already inherit 100% of Toe0. Allow slight lag, not a second full bend.
    let follow = if child { -0.22 } else { 0.78 };
    let gain = if outer { 0.80 } else { 1. };
    let deg = (follow * pitch(toe) - 0.12 * pitch(ankle)).clamp(-10., 10.);
    q.mul(Quat::from_axis_angle(
        Vec3::new(0., 0., 1.),
        (deg * gain * weight).to_radians(),
    ))
    .normalize()
}

#[derive(Clone, Copy)]
enum DigitKind {
    Finger(usize, usize),
    Base,
    Toe {
        base: BreastBoneDef,
        foot: BreastBoneDef,
        child: bool,
        outer: bool,
    },
}

struct Digit {
    bone: BreastBoneDef,
    side: usize,
    kind: DigitKind,
    // Index into current/previous resolved bones and procedural influence.
    tracks: [(Option<usize>, f32); 2],
}

#[derive(Default)]
struct DigitRig {
    bones: Vec<Digit>,
    links: Vec<(RollLink, Option<BreastBoneDef>)>,
}

impl DigitRig {
    fn resolve(
        skel: usize,
        clip: &ActorClip,
        resolved: &[ResolvedBone],
        old: Option<&ActorClip>,
        prev: &[ResolvedBone],
    ) -> Self {
        let mut rig = Self::default();
        let count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
        let def = |name: &str| {
            resolve_bone_def_by_name(skel, name).filter(|b| (0..count).contains(&b.bone_idx))
        };
        let parent = |b: BreastBoneDef| part0_parent(skel, b.bone_idx);
        for (side, label) in ["L", "R"].into_iter().enumerate() {
            let mut add = |bone: BreastBoneDef, kind: DigitKind| {
                let info = |src: Option<&ActorClip>, bones: &[ResolvedBone]| {
                    let i = bones.iter().position(|b| b.bone_idx == bone.bone_idx);
                    let keys = i.and_then(|j| src?.tracks.get(bones.get(j)?.track_idx)?.rot.as_deref());
                    (
                        i,
                        digit_weight(keys, !matches!(kind, DigitKind::Finger(..))),
                    )
                };
                rig.bones.push(Digit {
                    bone,
                    side,
                    kind,
                    tracks: [info(Some(clip), resolved), info(old, prev)],
                });
            };
            let sk = |name: &str| def(&format!("SKEL_{label}_{name}"));
            if let (Some(foot), Some(base)) = (sk("Foot"), sk("Toe0"))
                && parent(base) == foot.bone_idx
            {
                add(base, DigitKind::Base);
                for (outer, name) in [(false, "Toe10"), (true, "Toe20")] {
                    let Some(bone) = sk(name) else { continue };
                    let child = parent(bone) == base.bone_idx;
                    if child || parent(bone) == foot.bone_idx {
                        add(
                            bone,
                            DigitKind::Toe {
                                base,
                                foot,
                                child,
                                outer,
                            },
                        );
                    }
                }
            }
            if let Some(hand) = sk("Hand") {
                for digit in 0..5 {
                    let mut expected = hand.bone_idx;
                    for joint in 0..3 {
                        let Some(b) = sk(&format!("Finger{digit}{joint}")) else {
                            break;
                        };
                        if parent(b) != expected {
                            break;
                        }
                        add(b, DigitKind::Finger(digit, joint));
                        expected = b.bone_idx;
                    }
                }
            }
            for &name in DIGIT_HELPERS {
                let Some(tail) = name.get(5..).filter(|_| name.get(3..4) == Some(label)) else {
                    continue;
                };
                let Some(bone) = def(name) else { continue };
                let driver_name = match tail {
                    "ToeCrease" | "Toe" => "Toe0",
                    "HandSide" => "Finger40",
                    _ => match tail.get(..8) { Some(prefix) => prefix, None => continue },
                };
                let Some(mut driver) = sk(driver_name) else {
                    continue;
                };
                // A crease under a metacarpal is a sibling of the moving knuckle.
                // Prefer that joint over the usually static metacarpal.
                if driver_name.starts_with("Finger")
                    && driver_name.ends_with('0')
                    && driver_name != "Finger00"
                    && parent(bone) == driver.bone_idx
                    && let Some(stem) = driver_name.strip_suffix('0')
                    && let Some(knuckle) = sk(&format!("{stem}1"))
                    && parent(knuckle) == driver.bone_idx
                {
                    driver = knuckle;
                }
                if !rig.bones.iter().any(|d| d.bone.bone_idx == driver.bone_idx) {
                    continue;
                }
                let child = parent(bone) == driver.bone_idx;
                if !child && (parent(driver) < 0 || parent(bone) != parent(driver)) {
                    continue;
                }
                let gain = if tail.starts_with("Toe") {
                    0.48
                } else if tail.ends_with("Stretch") || tail == "HandSide" {
                    0.20
                } else {
                    0.34
                };
                let ankle = if driver_name == "Toe0" {
                    sk("Foot")
                } else {
                    None
                };
                rig.links.push((
                    RollLink {
                        bone,
                        driver,
                        axis: Vec3::new(0., 0., 1.),
                        parent_bind: if child { driver.q_def } else { Quat::IDENTITY },
                        parent_weight: if child { 1. } else { -1. },
                        weight: if child { 1. - gain } else { gain },
                        bend: true,
                        parent_bend: true,
                    },
                    ankle,
                ));
            }
        }
        rig
    }
}

struct DigitFrame {
    contacts: [FingerContact; 2],
    cursor: (usize, usize, f32),
    previous: (usize, usize, f32),
    blend: f32,
}

fn apply_digits(
    actor: &ActorPoseSlot,
    frame: DigitFrame,
    read: impl Fn(i32) -> Option<Quat>,
    write: impl Fn(BreastBoneDef, Quat),
) {
    let rig = &actor.limb_helpers.digits;
    for d in &rig.bones {
        // Keep the main sampler's exact output for live rotation channels.
        let [current, previous] = d.tracks;
        if frame.blend >= 1. && current.1 == 0. {
            continue;
        }
        let Some(&contact) = frame.contacts.get(d.side) else { continue };
        let pose = |(index, weight): (Option<usize>, f32), clip: &ActorClip, bones: &[ResolvedBone], cursor, period| {
            let q = index
                .and_then(|i| bones.get(i))
                .and_then(|rb| rb.sample_checked(clip, cursor, period).0)
                .unwrap_or(d.bone.q_def)
                .normalize();
            match d.kind {
                DigitKind::Finger(f, j) => {
                    finger_pose(q, f, j, d.side, contact, weight)
                }
                DigitKind::Base => q,
                DigitKind::Toe {
                    base,
                    foot,
                    child,
                    outer,
                } => {
                    let delta =
                        |b: BreastBoneDef| b.q_def.conj().mul(read(b.bone_idx).unwrap_or(b.q_def));
                    toe_pose(q, delta(base), delta(foot), child, outer, weight)
                }
            }
        };
        let mut q = pose(current, &actor.clip, &actor.resolved, frame.cursor, actor.upper.period);
        if frame.blend < 1.
            && let Some(old) = &actor.prev_clip
        {
            q = pose(previous, old, &actor.prev_resolved, frame.previous, actor.upper.previous_period).slerp(q, frame.blend);
        }
        if finite_quat(q) {
            write(d.bone, q);
        }
    }
    for (link, ankle) in &rig.links {
        if actor
            .resolved
            .iter()
            .any(|b| b.bone_idx == link.bone.bone_idx)
        {
            continue;
        }
        if let Some(mut q) = read(link.driver.bone_idx).and_then(|q| link.local(q)) {
            if let Some(foot) = ankle
                && let Some(local) = read(foot.bone_idx)
            {
                // Add a small crease response even when Toe0 is static.
                let ankle_delta = foot.q_def.conj().mul(local);
                let pitch = toe_pose(
                    Quat::IDENTITY,
                    Quat::IDENTITY,
                    ankle_delta,
                    true,
                    false,
                    0.45,
                );
                let basis = link.parent_bind.conj().mul(link.driver.q_def);
                q = basis.mul(pitch).mul(basis.conj()).mul(q).normalize();
            }
            if finite_quat(q) {
                write(link.bone, q);
            }
        }
    }
}

#[cfg(test)]
mod digit_tests {
    use super::*;
    fn bend(deg: f32) -> Quat {
        Quat::from_axis_angle(Vec3::new(0., 0., 1.), deg.to_radians())
    }

    #[test]
    fn missing_and_flat_fingers_relax_but_small_motion_fades_out() {
        let q = bend(-4.);
        let neg = Quat::new(-q.x, -q.y, -q.z, -q.w);
        assert_eq!(digit_weight(None, false), 1.);
        assert_eq!(digit_weight(Some(&[q, neg, q]), false), 1.);
        let partial = digit_weight(Some(&[q, bend(-5.)]), false);
        assert!(partial > 0. && partial < 1.);
        let pose = |i| finger_pose(q, i, 1, 0, FingerContact::default(), 1.);
        assert!(pose(1).z < q.z && pose(4).z < pose(1).z);
        let thumb = |side| finger_pose(Quat::IDENTITY, 0, 0, side, FingerContact::default(), 1.);
        assert!(thumb(0).y > 0. && thumb(1).y < 0.);
    }

    #[test]
    fn animated_finger_and_toe_preserve_authored_rotation() {
        let keys = [bend(-8.), bend(-16.), bend(-8.)];
        for q in keys {
            let w = digit_weight(Some(&keys), false);
            assert_eq!(w, 0.);
            let c = FingerContact {
                floor: 1.,
                body: 1.,
            };
            assert_eq!(finger_pose(q, 4, 2, 1, c, w).z, q.z);
            let tw = digit_weight(Some(&[q, q.mul(bend(0.01))]), true);
            assert_eq!(tw, 0.);
            assert_eq!(toe_pose(q, bend(30.), bend(40.), true, false, tw).z, q.z);
        }
    }

    #[test]
    fn toe10_and_toe20_inherit_without_doubling_and_respond_to_ankle() {
        let q = Quat::IDENTITY;
        let w = digit_weight(Some(&[q, q]), true);
        assert_eq!(w, 1.);
        for outer in [false, true] {
            let local = toe_pose(q, bend(20.), q, true, outer, w);
            let net = bend(20.).mul(local);
            assert!(net.z > 0. && net.z < bend(20.).z);
            assert!(toe_pose(q, bend(20.), q, false, outer, w).z > 0.);
            assert!(toe_pose(q, q, bend(20.), true, outer, w).z < 0.);
            assert_eq!(toe_pose(q, q, q, true, outer, w).z, 0.);
        }
    }

    #[test]
    fn finger_floor_opens_even_with_body_contact() {
        let mut b = Body::default();
        b.add(Vec3::new(0.13, 0., 0.), Vec3::new(0.13, 0., 0.2), 0.095);
        let p = Vec3::new(0., 0., 0.036);
        let empty = Body::default();
        let body = finger_contact(p, p, -1., [&empty, &b]);
        let floor = finger_contact(p, p, 0., [&empty, &b]);
        let rest = finger_contact(p, p, -1., [&empty, &empty]);
        let pose = |c| finger_pose(bend(-20.), 2, 2, 0, c, 1.).z;
        assert!(pose(body) < pose(rest) && pose(rest) < pose(floor));
        assert_eq!(
            pose(floor),
            pose(FingerContact {
                floor: 1.,
                body: 0.
            })
        );
    }

    #[test]
    fn digit_helpers_do_not_double_inherited_motion() {
        let bone = BreastBoneDef {
            bone_idx: 1,
            q_def: Quat::IDENTITY,
            t_def: Vec3::ZERO,
            s_def: Vec3::ONE,
        };
        for child in [false, true] {
            let link = RollLink {
                bone,
                driver: bone,
                axis: Vec3::new(0., 0., 1.),
                parent_bind: Quat::IDENTITY,
                parent_weight: if child { 1. } else { -1. },
                weight: 0.4,
                bend: true,
                parent_bend: true,
            };
            let local = link.local(bend(-30.)).unwrap();
            let net = if child { bend(-30.).mul(local) } else { local };
            assert!((net.z - bend(-12.).z).abs() < 1e-5);
        }
    }
}

struct LimbHelperRig {
    digits: DigitRig,
    rolls: Vec<RollLink>,
    contacts: ContactRig,
    wrists: [Option<WristRollRig>; 2],
    feet: [Option<FootHelperRig>; 2],
    scapulae: [Option<ScapulaRig>; 2],
    shoulders: [Option<ShoulderChainRig>; 2],
    reset_helpers: Vec<BreastBoneDef>,
}

struct ActorPoseSlot {
    upper: UpperRig,
    ped: usize,
    skel: usize,
    clip: ActorClip,
    resolved: Vec<ResolvedBone>,
    prev_clip: Option<ActorClip>,
    prev_resolved: Vec<ResolvedBone>,
    prev_root_offset: Vec3,
    prev_root_yaw: f32,
    penis_bones: Vec<ResolvedPenisBone>,
    breast_rig: [Option<BreastSideRig>; 2],
    butt_rig: ButtRig,
    limb_helpers: LimbHelperRig,
    oral_rig: OralMouthRig,
    nudge_xyz: Vec3,
    nudge_yaw: f32,
}

struct DriverState {
    base_anchor: Vec3,
    base_anchor_yaw: f32,
    scene_offset: Vec3,
    scene_yaw_offset: f32,
    anchor: Vec3,
    anchor_yaw: f32,
    /// Smoothly cross-faded vertical floor-clearance lift for lying `.panim` poses whose combined
    /// `root_offset.z + SKEL_ROOT.z` sinks below `-0.76 m` (keeps backs/butts/heads resting on top
    /// of floors/decks/beds instead of clipping underground).
    prev_stage_lift_z: f32,
    stage_lift_z: f32,
    fps: f32,
    frame_count: u32,
    looping: bool,
    time_secs: f32,
    prev_cursor: (usize, usize, f32),
    blend: f32, // 0..1 cross-fade from prev_clip -> clip
    blend_duration: f32,
    stage_penis_bend_deg: f32,
    penis_bend_deg: f32,
    prev_oral_mouth_open: f32,
    oral_mouth_open: f32,
    oral_role: OralRole,
    last_dt_secs: f32,
    sim_frame: u64,
    breast_phys: BreastPhysicsState,
    butt_phys: ButtPhysicsState,
    actors: [Option<ActorPoseSlot>; 2],
}

static DRIVER: Mutex<DriverState> = Mutex::new(DriverState {
    base_anchor: Vec3::ZERO,
    base_anchor_yaw: 0.0,
    scene_offset: Vec3::ZERO,
    scene_yaw_offset: 0.0,
    anchor: Vec3::ZERO,
    anchor_yaw: 0.0,
    prev_stage_lift_z: 0.0,
    stage_lift_z: 0.0,
    fps: 30.0,
    frame_count: 1,
    looping: true,
    time_secs: 0.0,
    prev_cursor: (0, 0, 0.0),
    blend: 1.0,
    blend_duration: 0.35,
    stage_penis_bend_deg: 0.0,
    penis_bend_deg: 0.0,
    prev_oral_mouth_open: 0.0,
    oral_mouth_open: 0.0,
    oral_role: OralRole::None,
    last_dt_secs: 0.016,
    sim_frame: 0,
    breast_phys: BreastPhysicsState::new(),
    butt_phys: ButtPhysicsState::new(),
    actors: [None, None],
});

fn read_bone_default(skel: usize, bone_idx: i32) -> (Quat, Vec3, Vec3) {
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let bones_ptr = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x28) }.unwrap_or(0) } else { 0 };
    if bone_idx >= 0 && bone_idx < part0_count && is_valid_ptr(bones_ptr) {
        let rec = bones_ptr + (bone_idx as usize) * 0x50;
        let q = unsafe { rd::<[f32; 4]>(rec) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let t = unsafe { rd::<[f32; 3]>(rec + 0x10) }.unwrap_or([0.0, 0.0, 0.0]);
        let s = unsafe { rd::<[f32; 3]>(rec + 0x20) }.unwrap_or([1.0, 1.0, 1.0]);
        (Quat::new(q[0], q[1], q[2], q[3]).normalize(), Vec3::new(t[0], t[1], t[2]), Vec3::new(s[0], s[1], s[2]))
    } else {
        (Quat::IDENTITY, Vec3::ZERO, Vec3::ONE)
    }
}

fn resolve_breast_rig(skel: usize) -> [Option<BreastSideRig>; 2] {
    let resolve_one = |bm_tag: u32, full_tag: u32, mid_tag: u32| -> Option<BreastSideRig> {
        let bm_idx = bone_index_from_tag(skel, bm_tag)?;
        let full_idx = bone_index_from_tag(skel, full_tag)?;
        let mid_idx = bone_index_from_tag(skel, mid_tag)?;
        let (fq, ft, fs) = read_bone_default(skel, full_idx);
        let (mq, mt, ms) = read_bone_default(skel, mid_idx);
        Some(BreastSideRig {
            bm_idx,
            full: BreastBoneDef { bone_idx: full_idx, q_def: fq, t_def: ft, s_def: fs },
            mid: BreastBoneDef { bone_idx: mid_idx, q_def: mq, t_def: mt, s_def: ms },
        })
    };
    [
        resolve_one(BM_L_BREAST_TAG, SEC_L_FULL_BREAST_TAG, SEC_L_MID_BREAST_TAG),
        resolve_one(BM_R_BREAST_TAG, SEC_R_FULL_BREAST_TAG, SEC_R_MID_BREAST_TAG),
    ]
}

fn resolve_butt_rig(skel: usize) -> ButtRig {
    let resolve_one = |bm_tag: u32, mh_tag: u32| -> Option<ButtSideRig> {
        let bm_idx = bone_index_from_tag(skel, bm_tag)?;
        let mh_idx = bone_index_from_tag(skel, mh_tag)?;
        let (mq, mt, ms) = read_bone_default(skel, mh_idx);
        Some(ButtSideRig {
            bm_idx,
            mh: BreastBoneDef { bone_idx: mh_idx, q_def: mq, t_def: mt, s_def: ms },
        })
    };
    let pelvis_idx = bone_index_from_tag(skel, BM_PELVIS_TAG).unwrap_or(-1);
    let rear = bone_index_from_tag(skel, BM_PELVIS_REAR_TAG).map(|idx| {
        let (q, t, s) = read_bone_default(skel, idx);
        BreastBoneDef { bone_idx: idx, q_def: q, t_def: t, s_def: s }
    });
    ButtRig {
        sides: [resolve_one(BM_L_BUTT_TAG, MH_L_BUTT_TAG), resolve_one(BM_R_BUTT_TAG, MH_R_BUTT_TAG)],
        pelvis_idx,
        rear,
    }
}

pub fn set_butt_physics_enabled(on: bool) {
    BUTT_PHYSICS_ENABLED.store(on, Ordering::Relaxed);
}

pub fn butt_physics_enabled() -> bool {
    BUTT_PHYSICS_ENABLED.load(Ordering::Relaxed)
}

fn resolve_bone_def_by_name(skel: usize, name: &str) -> Option<BreastBoneDef> {
    let bone_idx = bone_index_from_tag(skel, joaat32(name))?;
    let (q_def, t_def, s_def) = read_bone_default(skel, bone_idx);
    Some(BreastBoneDef { bone_idx, q_def, t_def, s_def })
}

fn read_part0_bone_name(skel: usize, bone_idx: i32) -> Option<String> {
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    if bone_idx < 0 || bone_idx >= part0_count {
        return None;
    }
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    if !is_valid_ptr(sd0) {
        return None;
    }
    let bones_ptr = unsafe { rd::<usize>(sd0 + 0x28) }.unwrap_or(0);
    if !is_valid_ptr(bones_ptr) {
        return None;
    }
    let rec = bones_ptr + (bone_idx as usize) * 0x50;
    let name_ptr = unsafe { rd::<usize>(rec + 0x30) }.unwrap_or(0);
    if !is_valid_ptr(name_ptr) {
        return None;
    }
    let mut buf = [0u8; 64];
    let mut len = 0usize;
    while len < buf.len() {
        let ch = unsafe { rd::<u8>(name_ptr + len) }?;
        if ch == 0 {
            break;
        }
        buf[len] = ch;
        len += 1;
    }
    if len == 0 {
        return None;
    }
    std::str::from_utf8(&buf[..len]).ok().map(str::to_owned)
}

fn part0_parent(skel: usize, bone_idx: i32) -> i32 {
    if bone_idx < 0 {
        return -1;
    }
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);
    unsafe { get_bone_parent(bone_idx, part0_count, part0_parents, extra_parents) }
}

fn bone_chain_has(skel: usize, bone_idx: i32, ancestor_idx: i32) -> bool {
    if bone_idx < 0 || ancestor_idx < 0 {
        return false;
    }
    let mut cur = bone_idx;
    for _ in 0..64 {
        let par = part0_parent(skel, cur);
        if par < 0 || par == cur {
            return false;
        }
        if par == ancestor_idx {
            return true;
        }
        cur = par;
    }
    false
}

/// Bind-time rotation of `bone_idx` relative to its ancestor `ancestor_idx` (exclusive).
fn bone_bind_rot_rel_ancestor(skel: usize, bone_idx: i32, ancestor_idx: i32) -> Option<Quat> {
    if bone_idx < 0 || ancestor_idx < 0 {
        return None;
    }
    let mut q = Quat::IDENTITY;
    let mut cur = bone_idx;
    for _ in 0..64 {
        if cur == ancestor_idx {
            return Some(q.normalize());
        }
        let (qb, _, _) = read_bone_default(skel, cur);
        q = qb.mul(q).normalize();
        let par = part0_parent(skel, cur);
        if par < 0 || par == cur {
            return None;
        }
        cur = par;
    }
    None
}

fn classify_scapula_mode(has_clavicle: bool, has_spine6: bool) -> ScapulaMode {
    if has_clavicle {
        ScapulaMode::InheritClavicle
    } else if has_spine6 {
        ScapulaMode::DriveSpine6
    } else {
        ScapulaMode::BindOther
    }
}

fn classify_shoulder_mode(
    has_clavicle: bool,
    has_upperarm: bool,
    has_spine6: bool,
    parent_is_shoulder_helper: bool,
) -> ShoulderHelperMode {
    if has_clavicle || has_upperarm {
        ShoulderHelperMode::BindInherited
    } else if has_spine6 && parent_is_shoulder_helper {
        ShoulderHelperMode::BindSpineDescendant
    } else if has_spine6 {
        ShoulderHelperMode::DriveSpine6
    } else {
        ShoulderHelperMode::BindOther
    }
}

fn resolve_scapula_rig(skel: usize, side: &str) -> Option<ScapulaRig> {
    let bone_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Scapula")))?;
    let (q_def, t_def, s_def) = read_bone_default(skel, bone_idx);
    let parent_idx = part0_parent(skel, bone_idx);
    let parent_name = read_part0_bone_name(skel, parent_idx).unwrap_or_else(|| {
        if parent_idx >= 0 {
            format!("idx{parent_idx}")
        } else {
            "none".to_owned()
        }
    });
    let clavicle_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Clavicle"))).unwrap_or(-1);
    let spine6_idx = bone_index_from_tag(skel, joaat32("SKEL_Spine6")).unwrap_or(-1);
    let mode = if parent_idx < 0 {
        ScapulaMode::Missing
    } else {
        classify_scapula_mode(
            bone_chain_has(skel, bone_idx, clavicle_idx),
            bone_chain_has(skel, bone_idx, spine6_idx),
        )
    };
    let q_parent_rel_spine6 = if mode == ScapulaMode::DriveSpine6 {
        bone_bind_rot_rel_ancestor(skel, parent_idx, spine6_idx).unwrap_or(Quat::IDENTITY)
    } else {
        Quat::IDENTITY
    };
    let bridge = resolve_bone_def_by_name(skel, &format!("BM_{side}_Clavicle"))
        .filter(|b| b.bone_idx == parent_idx);
    Some(ScapulaRig {
        def: BreastBoneDef { bone_idx, q_def, t_def, s_def },
        bridge,
        parent_name,
        mode,
        q_parent_rel_spine6,
    })
}

fn resolve_shoulder_chain(skel: usize, side: &str) -> Option<ShoulderChainRig> {
    let clavicle_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Clavicle"))).unwrap_or(-1);
    let upperarm_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_UpperArm"))).unwrap_or(-1);
    let spine6_idx = bone_index_from_tag(skel, joaat32("SKEL_Spine6")).unwrap_or(-1);
    let mut raw = Vec::new();
    for i in 1..=3 {
        let name = format!("RB_{side}_Shoulder0{i}");
        let Some(bone_idx) = bone_index_from_tag(skel, joaat32(&name)) else { continue };
        let (q_def, t_def, s_def) = read_bone_default(skel, bone_idx);
        raw.push((
            name,
            bone_idx,
            part0_parent(skel, bone_idx),
            BreastBoneDef { bone_idx, q_def, t_def, s_def },
        ));
    }
    if raw.is_empty() {
        return None;
    }
    let helper_indices: Vec<i32> = raw.iter().map(|r| r.1).collect();
    let mut helpers = Vec::with_capacity(raw.len());
    let mut summary = String::new();
    for (name, bone_idx, parent_idx, def) in raw {
        let has_clavicle = bone_chain_has(skel, bone_idx, clavicle_idx);
        let has_upperarm = bone_chain_has(skel, bone_idx, upperarm_idx);
        let has_spine6 = bone_chain_has(skel, bone_idx, spine6_idx);
        let parent_is_shoulder_helper = helper_indices.contains(&parent_idx);
        let mode = classify_shoulder_mode(
            has_clavicle,
            has_upperarm,
            has_spine6,
            parent_is_shoulder_helper,
        );
        let q_parent_rel_spine6 = if mode == ShoulderHelperMode::DriveSpine6 {
            bone_bind_rot_rel_ancestor(skel, parent_idx, spine6_idx).unwrap_or(Quat::IDENTITY)
        } else {
            Quat::IDENTITY
        };
        let parent_name = read_part0_bone_name(skel, parent_idx).unwrap_or_else(|| {
            if parent_idx >= 0 {
                format!("idx{parent_idx}")
            } else {
                "none".to_owned()
            }
        });
        let short_name = name.rsplit('_').next().unwrap_or(name.as_str());
        if !summary.is_empty() {
            summary.push(',');
        }
        summary.push_str(&format!("{short_name}:{parent_name}/{}", mode.label()));
        helpers.push(ShoulderHelperRig {
            def,
            mode,
            q_parent_rel_spine6,
        });
    }
    Some(ShoulderChainRig { helpers, summary })
}

fn resolve_limb_helpers(skel: usize, digits: DigitRig) -> LimbHelperRig {
    let resolve_wrist = |side: &str| -> Option<WristRollRig> {
        let hand_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Hand")))?;
        let (hand_q_def, _, _) = read_bone_default(skel, hand_idx);
        Some(WristRollRig {
            hand_idx,
            hand_q_def,
            wrist03: resolve_bone_def_by_name(skel, &format!("RB_{side}_Wrist03")),
            wrist02: resolve_bone_def_by_name(skel, &format!("RB_{side}_Wrist02")),
            wrist01: resolve_bone_def_by_name(skel, &format!("RB_{side}_Wrist01")),
            mh_wrist: resolve_bone_def_by_name(skel, &format!("MH_{side}_Wrist")),
        })
    };
    let resolve_foot = |side: &str| -> Option<FootHelperRig> {
        let foot_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Foot")))?;
        let toe0_idx = bone_index_from_tag(skel, joaat32(&format!("SKEL_{side}_Toe0")))?;
        let (foot_q_def, _, _) = read_bone_default(skel, foot_idx);
        let (toe0_q_def, _, _) = read_bone_default(skel, toe0_idx);
        Some(FootHelperRig {
            foot_idx,
            foot_q_def,
            toe0_idx,
            toe0_q_def,
            bm_toe: resolve_bone_def_by_name(skel, &format!("BM_{side}_Toe")),
            ankle_counter: resolve_bone_def_by_name(skel, &format!("BM_{side}_AnkleCounter")),
        })
    };
    let mut reset_helpers = Vec::with_capacity(HELPER_RESET_BONES.len());
    for &name in HELPER_RESET_BONES.iter().chain(DIGIT_HELPERS) {
        if let Some(def) = resolve_bone_def_by_name(skel, name) {
            if !digits.links.iter().any(|(l, _)| l.bone.bone_idx == def.bone_idx) {
                reset_helpers.push(def);
            }
        }
    }
    LimbHelperRig {
        digits,
        rolls: resolve_rolls(skel),
        contacts: ContactRig::resolve(skel),
        wrists: [resolve_wrist("L"), resolve_wrist("R")],
        feet: [resolve_foot("L"), resolve_foot("R")],
        scapulae: [resolve_scapula_rig(skel, "L"), resolve_scapula_rig(skel, "R")],
        shoulders: [resolve_shoulder_chain(skel, "L"), resolve_shoulder_chain(skel, "R")],
        reset_helpers,
    }
}

/// Extracts the signed twist angle (radians, `-pi..+pi`) around local `+X` from a unit delta quaternion.
#[inline]
fn extract_twist_x_rad(dq: Quat) -> f32 {
    let (x, w) = if dq.w < 0.0 { (-dq.x, -dq.w) } else { (dq.x, dq.w) };
    2.0 * x.atan2(w)
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn classify_part1_facial_bone(name_lower: &str) -> Option<Part1FacialRole> {
    if name_lower.contains("eyelid") || name_lower.contains("brow") || name_lower.contains("ear") || name_lower.contains("hair") {
        return None;
    }
    if name_lower.contains("corner") || name_lower.contains("modiolus") {
        if name_lower.contains("lip") || name_lower.contains("mouth") || name_lower.contains("facial") {
            if name_lower.contains("_r_") || name_lower.contains("right") || name_lower.ends_with("_r") {
                return Some(Part1FacialRole::LipCornerR);
            }
            return Some(Part1FacialRole::LipCornerL);
        }
    }
    if name_lower.contains("lowerlip")
        || name_lower.contains("liplower")
        || name_lower.contains("lip_low")
        || name_lower.contains("lip_bot")
        || name_lower.contains("lip_d")
        || name_lower.contains("lowlip")
        || name_lower.contains("botlip")
        || name_lower.contains("mentalis")
        || name_lower.contains("chin")
    {
        return Some(Part1FacialRole::LowerLip);
    }
    if name_lower.contains("upperlip")
        || name_lower.contains("lipupper")
        || name_lower.contains("lip_up")
        || name_lower.contains("lip_top")
        || name_lower.contains("lip_u")
        || name_lower.contains("uplip")
        || name_lower.contains("toplip")
    {
        return Some(Part1FacialRole::UpperLip);
    }
    if name_lower.contains("jaw") {
        return Some(Part1FacialRole::Jaw);
    }
    None
}

/// Resolves both `part0` oral bones (`FB_Jaw`, `BM_Chin`, `BM_L/R_Cheek`, `FB_Tongue01..03`)
/// and any attached `part1+` hero-head facial bones (walking `crSkeletonData` parts per `0x1400746E0`).
fn resolve_oral_mouth_rig(skel: usize) -> OralMouthRig {
    let resolve_tag = |tag: u32| -> Option<BreastBoneDef> {
        let bone_idx = bone_index_from_tag(skel, tag)?;
        let (q_def, t_def, s_def) = read_bone_default(skel, bone_idx);
        Some(BreastBoneDef { bone_idx, q_def, t_def, s_def })
    };
    let head_idx = bone_index_from_tag(skel, SKEL_HEAD_TAG).unwrap_or(-1);
    let fb_jaw = resolve_tag(FB_JAW_TAG);
    let fb_jaw_idx = fb_jaw.map(|b| b.bone_idx).unwrap_or(-1);
    let bm_chin = resolve_tag(BM_CHIN_TAG);
    let bm_l_cheek = resolve_tag(BM_L_CHEEK_TAG);
    let bm_r_cheek = resolve_tag(BM_R_CHEEK_TAG);
    let mut tongues = Vec::new();
    for tag in [FB_TONGUE01_TAG, FB_TONGUE02_TAG, FB_TONGUE03_TAG] {
        if let Some(b) = resolve_tag(tag) {
            tongues.push(b);
        }
    }

    let mut part1_bones = Vec::new();
    let mut part1_sample_names = Vec::new();
    let num_parts = unsafe { rd::<i32>(skel + 0x14) }.unwrap_or(0).clamp(0, 16) as usize;
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let total_bones = unsafe { rd::<i32>(skel + 0x1D4) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);

    let mut cum_idx = 0i32;
    for p in 0..num_parts {
        let sd = unsafe { rd::<usize>(skel + 0x18 + p * 8) }.unwrap_or(0);
        if !is_valid_ptr(sd) {
            break;
        }
        let cnt = unsafe { rd::<u16>(sd + 0x6C) }.unwrap_or(0) as i32;
        if p >= 1 && cnt > 0 {
            let bones_ptr = unsafe { rd::<usize>(sd + 0x28) }.unwrap_or(0);
            if is_valid_ptr(bones_ptr) {
                for k in 0..cnt {
                    let bone_idx = cum_idx + k;
                    if bone_idx < 0 || bone_idx >= total_bones {
                        break;
                    }
                    let rec = bones_ptr + (k as usize) * 0x50;
                    let name_ptr = unsafe { rd::<usize>(rec + 0x30) }.unwrap_or(0);
                    if !is_valid_ptr(name_ptr) {
                        continue;
                    }
                    let mut buf = [0u8; 64];
                    let mut len = 0usize;
                    while len < buf.len() {
                        let Some(ch) = (unsafe { rd::<u8>(name_ptr + len) }) else { break };
                        if ch == 0 {
                            break;
                        }
                        buf[len] = ch;
                        len += 1;
                    }
                    let Ok(raw_name) = std::str::from_utf8(&buf[..len]) else { continue };
                    let lower = raw_name.to_ascii_lowercase();
                    if part1_sample_names.len() < 28
                        && (lower.contains("jaw")
                            || lower.contains("lip")
                            || lower.contains("mouth")
                            || lower.contains("chin")
                            || lower.contains("cheek")
                            || lower.contains("facial"))
                    {
                        part1_sample_names.push(raw_name.to_owned());
                    }
                    let Some(role) = classify_part1_facial_bone(&lower) else { continue };
                    // Skip any bone that already descends from FB_Jaw (it inherits FB_Jaw's rotation automatically).
                    let mut under_jaw = false;
                    let mut cur = bone_idx;
                    for _ in 0..24 {
                        let par = unsafe { get_bone_parent(cur, part0_count, part0_parents, extra_parents) };
                        if par < 0 || par >= total_bones {
                            break;
                        }
                        if par == fb_jaw_idx {
                            under_jaw = true;
                            break;
                        }
                        cur = par;
                    }
                    if !under_jaw {
                        let parent_idx = unsafe { get_bone_parent(bone_idx, part0_count, part0_parents, extra_parents) };
                        let q_r = unsafe { rd::<[f32; 4]>(rec) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                        let t_r = unsafe { rd::<[f32; 3]>(rec + 0x10) }.unwrap_or([0.0; 3]);
                        let s_r = unsafe { rd::<[f32; 3]>(rec + 0x20) }.unwrap_or([1.0; 3]);
                        let q_def = Quat::new(q_r[0], q_r[1], q_r[2], q_r[3]).normalize();
                        let t_def = Vec3::new(t_r[0], t_r[1], t_r[2]);
                        let s_def = Vec3::new(s_r[0], s_r[1], s_r[2]);
                        part1_bones.push(Part1FacialBone { bone_idx, parent_idx, role, q_def, t_def, s_def });
                    }
                }
            }
        }
        cum_idx += cnt;
    }

    OralMouthRig {
        head_idx,
        fb_jaw,
        bm_chin,
        bm_l_cheek,
        bm_r_cheek,
        tongues,
        part1_bones,
        part1_sample_names,
    }
}

fn resolve_penis_chain(skel: usize) -> Vec<ResolvedPenisBone> {
    let mut out = Vec::with_capacity(PENIS_CHAIN.len());
    for &(hash, lift_deg, scale, takes_bend) in PENIS_CHAIN {
        if let Some(bone_idx) = bone_index_from_tag(skel, hash) {
            out.push(ResolvedPenisBone { bone_idx, lift_deg, scale, takes_bend });
        }
    }
    out
}

pub fn set_erect_enabled(on: bool) {
    ERECT_ENABLED.store(on, Ordering::Relaxed);
}

pub fn erect_enabled() -> bool {
    ERECT_ENABLED.load(Ordering::Relaxed)
}

pub fn set_breast_physics_enabled(on: bool) {
    BREAST_PHYSICS_ENABLED.store(on, Ordering::Relaxed);
}

pub fn breast_physics_enabled() -> bool {
    BREAST_PHYSICS_ENABLED.load(Ordering::Relaxed)
}

/// Adjusts the live erection bend angle (`-35..+45` deg around `+Z`) on Jason's `MH_C_PenisBase`.
pub fn adjust_penis_bend(delta_deg: f32) -> f32 {
    let Ok(mut st) = DRIVER.lock() else { return 0.0 };
    st.penis_bend_deg = (st.penis_bend_deg + delta_deg).clamp(-35.0, 45.0);
    st.penis_bend_deg
}

/// Re-queries attached drawable bones (such as `MH_C_Penis*` after Jason's pants/underwear stream off).
pub fn refresh_attached_bones() {
    let Ok(mut st) = DRIVER.lock() else { return };
    if let Some(slot) = st.actors[0].as_mut() {
        if slot.penis_bones.len() < PENIS_CHAIN.len() && is_ped_live(slot.ped) {
            if let Some(skel) = entity_skeleton(slot.ped) {
                slot.skel = skel;
                ACTOR_SKEL[0].store(skel, Ordering::Release);
                let found = resolve_penis_chain(skel);
                if found.len() > slot.penis_bones.len() {
                    tracing::info!(
                        "intimacy: resolved {}/{} male genital rig bones (MH_C_PenisBase..Tip)",
                        found.len(),
                        PENIS_CHAIN.len()
                    );
                    slot.penis_bones = found;
                }
            }
        }
    }
}

/// Logs one diagnostic line per actor with resolved track counts, multi-part skeleton totals, and penis bone status.
pub fn log_diagnostics(tag: &str) {
    let Ok(st) = DRIVER.lock() else { return };
    for (idx, opt) in st.actors.iter().enumerate() {
        let Some(slot) = opt.as_ref() else { continue };
        let part0 = unsafe { rd::<i32>(slot.skel + 0x1D0) }.unwrap_or(-1);
        let total = unsafe { rd::<i32>(slot.skel + 0x1D4) }.unwrap_or(-1);
        let active = unsafe { rd::<i32>(slot.skel + 0x1D8) }.unwrap_or(-1);
        let breast_ok = usize::from(slot.breast_rig[0].is_some()) + usize::from(slot.breast_rig[1].is_some());
        let butt_ok = slot.butt_rig.count();
        let (f0, f1) = crate::face::hit_counts();
        tracing::info!(
            "intimacy[diag] {tag} actor{idx}: ped={:#x} skel={:#x} bones=(part0={part0}, total={total}, slots={active}) tracks={}/{} helpers={} penis_bones={}/{} bend={:+.0}deg(stage={:+.0}) breast_rig={breast_ok}/2 butt_rig={butt_ok}/2 oral_rig=(jaw={},part1={}) expr=(hits={},dofs={},face={f0}/{f1}) pose_hits={} upd_hits={} unremapped={} smh_hits={} smh_mismatch={} smh_grooms={}/{} smh_sim_sup={} smh_sim_was_on={} smh_col_clr={} smh_sim_rst={} secmo_sup={} secmo_col_clr={}",
            slot.ped,
            slot.skel,
            slot.resolved.len(),
            slot.clip.tracks.len(),
            slot.limb_helpers.reset_helpers.len(),
            slot.penis_bones.len(),
            PENIS_CHAIN.len(),
            st.penis_bend_deg,
            st.stage_penis_bend_deg,
            usize::from(slot.oral_rig.fb_jaw.is_some()),
            slot.oral_rig.part1_bones.len(),
            EXPR_HITS.load(Ordering::Relaxed),
            EXPR_DOF_MATCHES[idx].load(Ordering::Relaxed),
            POSE_HITS[idx].load(Ordering::Relaxed),
            UPDATE_HITS[idx].load(Ordering::Relaxed),
            UNREMAPPED_PARENTS[idx].load(Ordering::Relaxed),
            SMH_HITS[idx].load(Ordering::Relaxed),
            SMH_MISMATCHES[idx].load(Ordering::Relaxed),
            active_groom_count(idx),
            MAX_GROOMS_PER_ACTOR,
            SMH_SIM_SUPPRESSED[idx].load(Ordering::Relaxed),
            SMH_SIM_WAS_ON[idx].load(Ordering::Relaxed),
            SMH_COL_CLEARED[idx].load(Ordering::Relaxed),
            SMH_SIM_RESETS.load(Ordering::Relaxed),
            SECMO_SUPPRESSED.load(Ordering::Relaxed),
            crate::mandy_sink::secmo_colliders_cleared_count(),
        );
        if idx == 1 && !slot.oral_rig.part1_sample_names.is_empty() {
            tracing::info!(
                "intimacy[diag] {tag} actor1 part1 facial sample ({}): {}",
                slot.oral_rig.part1_sample_names.len(),
                slot.oral_rig.part1_sample_names.join(", ")
            );
        }
    }
}

/// Resolves all track bone hashes in `clip` against `skel` once when a stage starts.
fn resolve_tracks(skel: usize, clip: &ActorClip) -> Vec<ResolvedBone> {
    let mut out = Vec::with_capacity(clip.tracks.len());
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let bones_ptr = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x28) }.unwrap_or(0) } else { 0 };

    for (ti, tr) in clip.tracks.iter().enumerate() {
        let Some(bone_idx) = bone_index_from_tag(skel, tr.bone_hash) else { continue };
        // Read bone's bind-pose default local transform from `crSkeletonData::m_Bones[bone_idx]` (stride 0x50).
        let (q_def, t_def, s_def) = if bone_idx >= 0 && bone_idx < part0_count && is_valid_ptr(bones_ptr) {
            let rec = bones_ptr + (bone_idx as usize) * 0x50;
            let q = unsafe { rd::<[f32; 4]>(rec) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let t = unsafe { rd::<[f32; 3]>(rec + 0x10) }.unwrap_or([0.0, 0.0, 0.0]);
            let s = unsafe { rd::<[f32; 3]>(rec + 0x20) }.unwrap_or([1.0, 1.0, 1.0]);
            (Quat::new(q[0], q[1], q[2], q[3]).normalize(), Vec3::new(t[0], t[1], t[2]), Vec3::new(s[0], s[1], s[2]))
        } else {
            (Quat::IDENTITY, Vec3::ZERO, Vec3::ONE)
        };
        let reference = reference_bind(clip.rig_kind)
            .and_then(|map| map.get(&tr.bone_hash))
            .filter(|_| bone_idx < part0_count && tr.bone_hash != joaat32("SKEL_ROOT"))
            .map(|b| (q_def.mul(b.q().conj()).normalize(), b.t()));
        out.push(ResolvedBone { reference, bone_hash: tr.bone_hash, track_idx: ti, bone_idx, q_def, t_def, s_def });
    }
    out
}

/// Computes the automatic vertical floor-clearance lift (in meters) for a paired `.panim` stage.
///
/// Standing `entity_world_pos.z` sits ~`0.96 m` above the physical floor plane. In lying positions
/// (`Missionary`, `Cowgirl`, `Prone`, `Mating Press`, `Spooning`, etc.), the bottom actor's combined
/// `root_offset.z + min(SKEL_ROOT.z)` reaches `-0.82..-0.92 m`, which leaves only `4..14 cm` above
/// the floor and buries their back, buttocks, shoulders, and head straight into the floor/deck.
/// Lifting the stage smoothly whenever `lowest_root_z < -0.76 m` keeps lying bodies resting cleanly
/// ON TOP of the physical floor/bed surface (`~20 cm` pelvis center clearance), while leaving
/// standing, kneeling, and doggystyle poses (`>= -0.76 m`) at `0.0 m` lift so feet/knees stay planted.
fn compute_stage_floor_lift_z(actor_clips: &[ActorClip]) -> f32 {
    const FLOOR_CLEARANCE_THRESHOLD_Z: f32 = -0.76;
    const MAX_FLOOR_LIFT_Z: f32 = 0.24;
    let h_root = joaat32("SKEL_ROOT");
    let mut lowest_z = 0.0f32;
    let mut found_any = false;
    for clip in actor_clips.iter().take(2) {
        if let Some(tr) = clip.tracks.iter().find(|t| t.bone_hash == h_root) {
            if let Some(trans) = tr.trans.as_ref() {
                for v in trans {
                    let eff = clip.root_offset.z + v.z;
                    if !found_any || eff < lowest_z {
                        lowest_z = eff;
                        found_any = true;
                    }
                }
            }
        }
    }
    if found_any && lowest_z < FLOOR_CLEARANCE_THRESHOLD_Z {
        (FLOOR_CLEARANCE_THRESHOLD_Z - lowest_z).clamp(0.0, MAX_FLOOR_LIFT_Z)
    } else {
        0.0
    }
}

/// Starts or switches the active stage on the Runtime Skeleton Pose Driver.
pub fn set_stage(
    anchor: Vec3,
    anchor_yaw: f32,
    peds: [usize; 2],
    fps: f32,
    frame_count: u32,
    looping: bool,
    actor_clips: &[ActorClip],
    stage_penis_bend_deg: f32,
    oral_mouth_open: f32,
    oral_role: OralRole,
    crossfade: bool,
) -> bool {
    if actor_clips.len() < 2 {
        return false;
    }
    let Some(s0) = entity_skeleton(peds[0]) else { return false };
    let Some(s1) = entity_skeleton(peds[1]) else { return false };
    let skels = [s0, s1];
    // Nouvelle scène : la chaîne IK orale repart d'un état vide.
    crate::oral_addon::chain_ik::reset();

    let Ok(mut st) = DRIVER.lock() else { return false };
    // Capture the outgoing frame before replacing its rate, length and loop mode.
    st.prev_cursor = frame_cursor(st.time_secs, st.fps, st.frame_count, st.looping);
    let prev_blend = smoothstep(st.blend);
    let cur_oral = st.prev_oral_mouth_open + (st.oral_mouth_open - st.prev_oral_mouth_open) * prev_blend;
    let cur_lift_z = st.prev_stage_lift_z + (st.stage_lift_z - st.prev_stage_lift_z) * prev_blend;
    let new_lift_z = compute_stage_floor_lift_z(actor_clips);
    if !crossfade {
        st.base_anchor = anchor;
        st.base_anchor_yaw = anchor_yaw;
        st.scene_offset = Vec3::ZERO;
        st.scene_yaw_offset = 0.0;
    }
    st.anchor = st.base_anchor.add(st.scene_offset);
    st.anchor_yaw = st.base_anchor_yaw + st.scene_yaw_offset;
    st.prev_stage_lift_z = if crossfade { cur_lift_z } else { new_lift_z };
    st.stage_lift_z = new_lift_z;
    if new_lift_z > 0.001 {
        tracing::info!("intimacy[floor]: applied stage floor-clearance lift +{new_lift_z:.3}m");
    }
    let previous_period = st.looping.then_some(st.frame_count as usize);
    let (grid, rate) = loop_grid(actor_clips, frame_count, fps, looping);
    st.fps = rate;
    st.frame_count = grid;
    st.looping = looping;
    st.time_secs = 0.0;
    st.stage_penis_bend_deg = stage_penis_bend_deg;
    st.prev_oral_mouth_open = if crossfade { cur_oral } else { oral_mouth_open };
    st.oral_mouth_open = oral_mouth_open;
    st.oral_role = oral_role;
    st.blend = if crossfade { 0.0 } else { 1.0 };
    let initial_open = if crossfade { cur_oral } else { oral_mouth_open };
    ORAL_MOUTH_OPEN_BITS.store(initial_open.to_bits(), Ordering::Release);
    if oral_mouth_open > 0.005 && oral_role.female_gives_oral() {
        ORAL_LOCK_LOG_BUDGET.store(3, Ordering::Relaxed);
    } else {
        ORAL_MOUTH_TARGET_VALID.store(false, Ordering::Release);
    }
    if oral_mouth_open > 0.005 && oral_role.male_gives_oral() {
        MALE_ORAL_TRACK_LOG_BUDGET.store(3, Ordering::Relaxed);
    } else {
        ORAL_VAGINA_TARGET_VALID.store(false, Ordering::Release);
    }
    if !crossfade {
        st.breast_phys.reset();
        st.butt_phys.reset();
    }

    let h_root = joaat32("SKEL_ROOT");
    let mut max_root_jump = 0.0f32;
    for i in 0..2 {
        let mut clip = actor_clips[i].clone();
        if looping && grid == frame_count {
            repair_loop(&mut clip, fps);
        }
        let old_upper = st.actors[i].as_ref()
            .filter(|old| crossfade && old.skel == skels[i])
            .map(|old| old.upper.state.get());
        let (prev_clip, prev_res, prev_off, prev_yaw, nudge_xyz, nudge_yaw) =
            if let Some(old) = st.actors[i].take() {
                let cur_off = old.prev_root_offset.lerp(old.clip.root_offset, prev_blend);
                let cur_yaw = old.prev_root_yaw + (old.clip.root_yaw - old.prev_root_yaw) * prev_blend;
                if crossfade {
                    // Measure total root displacement (entity offset + SKEL_ROOT translation) so huge
                    // lying<->standing transitions (e.g. Spooning -> Standing Face-to-Face) glide
                    // gently instead of whipping strand hair at 4+ m/s.
                    let old_root_t = old
                        .clip
                        .tracks
                        .iter()
                        .find(|t| t.bone_hash == h_root)
                        .and_then(|t| t.trans.as_ref())
                        .and_then(|v| v.first().copied())
                        .unwrap_or(Vec3::ZERO);
                    let new_root_t = clip
                        .tracks
                        .iter()
                        .find(|t| t.bone_hash == h_root)
                        .and_then(|t| t.trans.as_ref())
                        .and_then(|v| v.first().copied())
                        .unwrap_or(Vec3::ZERO);
                    let d = cur_off.add(old_root_t).dist(clip.root_offset.add(new_root_t));
                    max_root_jump = max_root_jump.max(d);
                    (Some(old.clip), old.resolved, cur_off, cur_yaw, old.nudge_xyz, old.nudge_yaw)
                } else {
                    (None, Vec::new(), clip.root_offset, clip.root_yaw, old.nudge_xyz, old.nudge_yaw)
                }
            } else {
                (None, Vec::new(), clip.root_offset, clip.root_yaw, Vec3::ZERO, 0.0)
            };
        let resolved = resolve_tracks(skels[i], &clip);
        let penis_bones = if i == 0 { resolve_penis_chain(skels[i]) } else { Vec::new() };
        let breast_rig = if i == 1 { resolve_breast_rig(skels[i]) } else { [None, None] };
        let butt_rig = if i == 1 { resolve_butt_rig(skels[i]) } else { ButtRig::empty() };
        let digits = DigitRig::resolve(skels[i], &clip, &resolved, prev_clip.as_ref(), &prev_res);
        let limb_helpers = resolve_limb_helpers(skels[i], digits);
        let oral_rig = resolve_oral_mouth_rig(skels[i]);
        let upper = UpperRig::resolve(&clip, &resolved, looping.then_some(grid as usize), previous_period, old_upper);
        st.actors[i] = Some(ActorPoseSlot {
            upper,
            ped: peds[i],
            skel: skels[i],
            clip,
            resolved,
            prev_clip,
            prev_resolved: prev_res,
            prev_root_offset: prev_off,
            prev_root_yaw: prev_yaw,
            penis_bones,
            breast_rig,
            butt_rig,
            limb_helpers,
            oral_rig,
            nudge_xyz,
            nudge_yaw,
        });
        ACTOR_PED[i].store(peds[i], Ordering::Release);
        ACTOR_SKEL[i].store(skels[i], Ordering::Release);
        let head_idx = bone_index_from_tag(skels[i], SKEL_HEAD_TAG).unwrap_or(-1);
        ACTOR_HEAD_IDX[i].store(head_idx, Ordering::Release);
        let pelvis_idx = bone_index_from_tag(skels[i], SKEL_PELVIS_TAG).unwrap_or(-1);
        ACTOR_PELVIS_IDX[i].store(pelvis_idx, Ordering::Release);
    }
    st.blend_duration = if crossfade {
        (0.35 + max_root_jump * 0.45).clamp(0.35, 0.90)
    } else {
        0.35
    };
    BLEND_ACTIVE.store(crossfade, Ordering::Release);
    SMH_LOG_BUDGET[0].store(2, Ordering::Relaxed);
    SMH_LOG_BUDGET[1].store(2, Ordering::Relaxed);

    if !crossfade {
        clear_groom_tables();
        POSE_HITS[0].store(0, Ordering::Relaxed);
        POSE_HITS[1].store(0, Ordering::Relaxed);
        UPDATE_HITS[0].store(0, Ordering::Relaxed);
        UPDATE_HITS[1].store(0, Ordering::Relaxed);
        UNREMAPPED_PARENTS[0].store(0, Ordering::Relaxed);
        UNREMAPPED_PARENTS[1].store(0, Ordering::Relaxed);
        SMH_HITS[0].store(0, Ordering::Relaxed);
        SMH_HITS[1].store(0, Ordering::Relaxed);
        SMH_MISMATCHES[0].store(0, Ordering::Relaxed);
        SMH_MISMATCHES[1].store(0, Ordering::Relaxed);
        SMH_SIM_SUPPRESSED[0].store(0, Ordering::Relaxed);
        SMH_SIM_SUPPRESSED[1].store(0, Ordering::Relaxed);
        SMH_SIM_WAS_ON[0].store(0, Ordering::Relaxed);
        SMH_SIM_WAS_ON[1].store(0, Ordering::Relaxed);
        SMH_COL_CLEARED[0].store(0, Ordering::Relaxed);
        SMH_COL_CLEARED[1].store(0, Ordering::Relaxed);
        SMH_SIM_LOG_BUDGET[0].store(2, Ordering::Relaxed);
        SMH_SIM_LOG_BUDGET[1].store(6, Ordering::Relaxed);
        SMH_SIM_RESETS.store(0, Ordering::Relaxed);
        SECMO_SUPPRESSED.store(0, Ordering::Relaxed);
        EXPR_HITS.store(0, Ordering::Relaxed);
        EXPR_DOF_MATCHES[0].store(0, Ordering::Relaxed);
        EXPR_DOF_MATCHES[1].store(0, Ordering::Relaxed);
    }

    crate::oral_addon::stage(oral_role.female_gives_oral());
    ACTIVE.store(true, Ordering::Release);
    true
}

/// Advances the synchronized scene clock and cross-fade timer (called once per frame).
pub fn advance_clock(dt_secs: f32, speed: f32) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut st) = DRIVER.try_lock() {
        let next = st.time_secs + dt_secs * speed;
        if !next.is_finite() || dt_secs < 0. { return; }
        st.time_secs = next;
        st.last_dt_secs = motion_dt(dt_secs);
        st.sim_frame = st.sim_frame.wrapping_add(1);
        if st.blend < 1.0 {
            let dur = st.blend_duration.max(0.15);
            st.blend = (st.blend + dt_secs / dur).min(1.0);
            if st.blend >= 1.0 {
                BLEND_ACTIVE.store(false, Ordering::Release);
            }
        }
        let open = st.prev_oral_mouth_open + (st.oral_mouth_open - st.prev_oral_mouth_open) * smoothstep(st.blend);
        ORAL_MOUTH_OPEN_BITS.store(open.to_bits(), Ordering::Release);
        crate::face::set_anim_time(st.time_secs);
    }
}

/// Returns true while a stage cross-fade is interpolating actor root offsets.
pub fn is_blending() -> bool {
    BLEND_ACTIVE.load(Ordering::Acquire)
}

/// Returns the current world `(ped, pos, yaw_rad)` for `actor_idx` (`0` or `1`) while active.
pub fn actor_world_transform(actor_idx: usize) -> Option<(usize, Vec3, f32)> {
    let Ok(st) = DRIVER.lock() else { return None };
    let actor = st.actors.get(actor_idx)?.as_ref()?;
    let local_off = actor.clip.root_offset.add(actor.nudge_xyz).rotate_z(st.anchor_yaw);
    let world_pos = st.anchor.add(Vec3::new(0.0, 0.0, st.stage_lift_z)).add(local_off);
    let world_yaw = st.anchor_yaw + actor.clip.root_yaw + actor.nudge_yaw;
    Some((actor.ped, world_pos, world_yaw))
}

/// Nudges one actor's alignment offset relative to the scene anchor live during playback.
pub fn nudge_actor(actor_idx: usize, dxyz: Vec3, dyaw: f32, reset: bool) -> (Vec3, f32) {
    let Ok(mut st) = DRIVER.lock() else { return (Vec3::ZERO, 0.0) };
    if let Some(slot) = st.actors.get_mut(actor_idx).and_then(|s| s.as_mut()) {
        if reset {
            slot.nudge_xyz = Vec3::ZERO;
            slot.nudge_yaw = 0.0;
        } else {
            slot.nudge_xyz = slot.nudge_xyz.add(dxyz);
            slot.nudge_yaw += dyaw;
        }
        return (slot.nudge_xyz, slot.nudge_yaw);
    }
    (Vec3::ZERO, 0.0)
}

/// Moves and/or rotates the entire paired scene (both actors together) in world space so players
/// can position the couple cleanly onto beds, couches, tables, or away from walls.
/// Returns `(new_anchor, new_anchor_yaw, scene_offset, scene_yaw_offset)`.
pub fn nudge_scene(dxyz_world: Vec3, dyaw: f32, reset: bool) -> Option<(Vec3, f32, Vec3, f32)> {
    let Ok(mut st) = DRIVER.lock() else { return None };
    if st.actors[0].is_none() && st.actors[1].is_none() {
        return None;
    }
    if reset {
        st.scene_offset = Vec3::ZERO;
        st.scene_yaw_offset = 0.0;
    } else {
        // Respect world walls & solid furniture when sliding the scene horizontally (`RB + Stick` / Numpad):
        // probe at waist/hip height with a small clearance margin, falling back to axis-sliding on contact.
        let mut step_xy = Vec3::new(dxyz_world.x, dxyz_world.y, 0.0);
        if step_xy.x != 0.0 || step_xy.y != 0.0 {
            let probe_z = st.anchor.z + st.stage_lift_z - 0.25;
            let cur_xy = Vec3::new(st.anchor.x, st.anchor.y, probe_z);
            let blocked = |dx: f32, dy: f32| -> bool {
                let len = (dx * dx + dy * dy).sqrt();
                if len < 1e-4 {
                    return false;
                }
                let margin = 0.35;
                let ex = cur_xy.x + dx + (dx / len) * margin;
                let ey = cur_xy.y + dy + (dy / len) * margin;
                crate::rva::probe_world_ray(
                    cur_xy,
                    Vec3::new(ex, ey, probe_z),
                    crate::rva::WORLD_PROBE_FLAGS_MAP_AND_PROPS,
                )
                .is_some()
            };
            if blocked(step_xy.x, step_xy.y) {
                let can_x = step_xy.x != 0.0 && !blocked(step_xy.x, 0.0);
                let can_y = step_xy.y != 0.0 && !blocked(0.0, step_xy.y);
                step_xy = Vec3::new(
                    if can_x { step_xy.x } else { 0.0 },
                    if can_y { step_xy.y } else { 0.0 },
                    0.0,
                );
            }
        }
        let next = st.scene_offset.add(Vec3::new(step_xy.x, step_xy.y, dxyz_world.z));
        st.scene_offset = Vec3::new(
            next.x.clamp(-4.0, 4.0),
            next.y.clamp(-4.0, 4.0),
            // Floor guard: never let manual nudge push actors underground below `-0.20 m`.
            next.z.clamp(-0.20, 2.5),
        );
        let pi = std::f32::consts::PI;
        st.scene_yaw_offset = (st.scene_yaw_offset + dyaw + pi).rem_euclid(2.0 * pi) - pi;
    }
    st.anchor = st.base_anchor.add(st.scene_offset);
    st.anchor_yaw = st.base_anchor_yaw + st.scene_yaw_offset;
    Some((st.anchor, st.anchor_yaw, st.scene_offset, st.scene_yaw_offset))
}

/// Returns the current live scene anchor `(world_pos, yaw_rad)` including any user positioning offset.
pub fn current_scene_anchor() -> Option<(Vec3, f32)> {
    let Ok(st) = DRIVER.lock() else { return None };
    if st.actors[0].is_none() && st.actors[1].is_none() {
        return None;
    }
    Some((st.anchor, st.anchor_yaw))
}

static ACTOR_PELVIS_VALID: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static ACTOR_PELVIS_WORLD: [[AtomicU32; 3]; 2] = [
    [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
    [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
];

/// Returns the jitter-free midpoint of both active actors' sampled `.panim` pelvis world positions
/// (computed directly from `st.anchor`, immune to any `CPed` task/physics drift between frames).
pub fn scene_look_center() -> Option<Vec3> {
    let p0 = ACTOR_PELVIS_VALID[0].load(Ordering::Acquire).then(|| {
        Vec3::new(
            f32::from_bits(ACTOR_PELVIS_WORLD[0][0].load(Ordering::Relaxed)),
            f32::from_bits(ACTOR_PELVIS_WORLD[0][1].load(Ordering::Relaxed)),
            f32::from_bits(ACTOR_PELVIS_WORLD[0][2].load(Ordering::Relaxed)),
        )
    });
    let p1 = ACTOR_PELVIS_VALID[1].load(Ordering::Acquire).then(|| {
        Vec3::new(
            f32::from_bits(ACTOR_PELVIS_WORLD[1][0].load(Ordering::Relaxed)),
            f32::from_bits(ACTOR_PELVIS_WORLD[1][1].load(Ordering::Relaxed)),
            f32::from_bits(ACTOR_PELVIS_WORLD[1][2].load(Ordering::Relaxed)),
        )
    });
    match (p0, p1) {
        (Some(a), Some(b)) => Some(a.lerp(b, 0.5).add(Vec3::new(0.0, 0.0, 0.12))),
        (Some(p), None) | (None, Some(p)) => Some(p.add(Vec3::new(0.0, 0.0, 0.12))),
        (None, None) => None,
    }
}

/// Stops overriding poses immediately and releases both actor skeletons back to vanilla animation.
pub fn clear() {
    crate::oral_addon::stage(false);
    crate::oral_addon::chain_ik::reset();
    ACTIVE.store(false, Ordering::Release);
    arm_post_exit_groom_resets();
    BLEND_ACTIVE.store(false, Ordering::Release);
    ACTOR_PELVIS_VALID[0].store(false, Ordering::Release);
    ACTOR_PELVIS_VALID[1].store(false, Ordering::Release);
    ACTOR_PED[0].store(0, Ordering::Release);
    ACTOR_PED[1].store(0, Ordering::Release);
    ACTOR_SKEL[0].store(0, Ordering::Release);
    ACTOR_SKEL[1].store(0, Ordering::Release);
    ACTOR_HEAD_IDX[0].store(-1, Ordering::Release);
    ACTOR_HEAD_IDX[1].store(-1, Ordering::Release);
    ACTOR_PELVIS_IDX[0].store(-1, Ordering::Release);
    ACTOR_PELVIS_IDX[1].store(-1, Ordering::Release);
    ORAL_MOUTH_OPEN_BITS.store(0, Ordering::Release);
    clear_oral_mouth_target();
    ORAL_VAGINA_TARGET_VALID.store(false, Ordering::Release);
    if let Ok(mut st) = DRIVER.lock() {
        st.actors = [None, None];
        st.prev_stage_lift_z = 0.0;
        st.stage_lift_z = 0.0;
        st.stage_penis_bend_deg = 0.0;
        st.prev_oral_mouth_open = 0.0;
        st.oral_mouth_open = 0.0;
        st.oral_role = OralRole::None;
        st.breast_phys.reset();
        st.butt_phys.reset();
    }
}

/// Writes an actor's world transform matrix into BOTH `CPed` (`+0x40..+0x7F`) AND
/// `[skel + 0x08]` (`crSkeleton::m_Parent` when distinct) so both the entity transform and
/// rendered skeleton stay locked to the shared scene anchor without drifting apart.
unsafe fn anchor_ped_matrix(ped: usize, skel: usize, world_pos: Vec3, world_yaw: f32) {
    if !is_ped_live(ped) {
        return;
    }
    let (s, c) = world_yaw.sin_cos();
    // RAGE Z-up: forward = (-sin(yaw), cos(yaw), 0), right = (cos(yaw), sin(yaw), 0), up = (0, 0, 1)
    let right = [c, s, 0.0f32, 0.0];
    let fwd = [-s, c, 0.0f32, 0.0];
    let up = [0.0f32, 0.0, 1.0, 0.0];
    let packed = pack_world_pos(world_pos);
    unsafe {
        std::ptr::write_unaligned((ped + ENT_RIGHT_OFF) as *mut [f32; 4], right);
        std::ptr::write_unaligned((ped + ENT_FWD_OFF) as *mut [f32; 4], fwd);
        std::ptr::write_unaligned((ped + ENT_UP_OFF) as *mut [f32; 4], up);
        std::ptr::write_unaligned((ped + ENT_POS_OFF) as *mut [u32; 4], packed);

        if let Some(parent_mtx) = rd::<usize>(skel + 0x08) {
            if is_valid_ptr(parent_mtx) && parent_mtx != ped + ENT_RIGHT_OFF {
                std::ptr::write_unaligned(parent_mtx as *mut [f32; 4], right);
                std::ptr::write_unaligned((parent_mtx + 0x10) as *mut [f32; 4], fwd);
                std::ptr::write_unaligned((parent_mtx + 0x20) as *mut [f32; 4], up);
                std::ptr::write_unaligned((parent_mtx + 0x30) as *mut [u32; 4], packed);
            }
        }
    }
}

fn frame_cursor(time_secs: f32, fps: f32, frame_count: u32, looping: bool) -> (usize, usize, f32) {
    let fc = frame_count.max(1) as usize;
    if fc == 1 || fps <= 0.0 || !(time_secs * fps).is_finite() {
        return (0, 0, 0.0);
    }
    let f = if looping {
        (time_secs * fps).rem_euclid(fc as f32)
    } else {
        (time_secs * fps).clamp(0.0, (fc - 1) as f32)
    };
    let f0 = (f.floor() as usize) % fc;
    let f1 = if looping { (f0 + 1) % fc } else { (f0 + 1).min(fc - 1) };
    (f0, f1, f - f.floor())
}

/// Exact translation of `0x144DA5A50(skel, bone_idx)`: reads the skeletonData parent index
/// for both `part0` (`bone_idx < part0_count`) and attached `part1+` (`[skel + 0x198]`).
#[inline]
unsafe fn get_bone_parent(bone_idx: i32, part0_count: i32, part0_parents: usize, extra_parents: usize) -> i32 {
    if bone_idx < part0_count {
        if is_valid_ptr(part0_parents) {
            unsafe { rd::<i16>(part0_parents + (bone_idx as usize) * 2).unwrap_or(-1) as i32 }
        } else {
            -1
        }
    } else if is_valid_ptr(extra_parents) {
        let rel = (bone_idx - part0_count) as usize;
        unsafe { rd::<i16>(extra_parents + rel * 2).unwrap_or(-1) as i32 }
    } else {
        -1
    }
}

/// Exact replica of `0x144DA5740`'s object-matrix rebuild pass over `start_bone..end_bone`.
/// Unlike `0x144DA4DB0` (`crSkeleton::Update`), this uses `0x144DA5A50` parent indices and
/// properly handles `parent_slot == -1` via `RVA_COMPUTE_BONE_OBJ` (`0x144DA5AE0`) so no
/// facial/eye/hair/attachment bones ever snap to entity origin `(0, 0, 0)`.
/// Splitting `0..part0_count` and `part0_count..total_bones` lets `part1+` clothing/drawable bones
/// parented under `SEC_*_Breast` or `MH_*_Butt` inherit live jiggle transforms cleanly.
unsafe fn rebuild_object_matrices_range(skel: usize, start_bone: i32, end_bone: i32) -> u64 {
    let (Some(pose_buf), Some(part0_count), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D0) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return 0;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return 0;
    }
    let start = start_bone.clamp(0, total_bones);
    let end = end_bone.clamp(start, total_bones);
    if start >= end {
        return 0;
    }
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);

    let n = active_slots as usize;
    let root_obj_ptr = pose_buf + n * 0x30;
    let obj_base = root_obj_ptr + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;

    let b = base();
    let compute_unremapped: Option<unsafe extern "system" fn(usize, *mut [f32; 12], i32)> = if b != 0 {
        Some(unsafe { std::mem::transmute(b + RVA_COMPUTE_BONE_OBJ) })
    } else {
        None
    };

    #[repr(C, align(16))]
    struct Aligned12([f32; 12]);

    let mut unremapped_cnt = 0u64;
    for bone_idx in start..end {
        let slot = unsafe { rd::<i16>(remap_base + (bone_idx as usize) * 2) }.unwrap_or(-1);
        if slot < 0 || (slot as i32) >= active_slots {
            continue;
        }
        let local_ptr = pose_buf + (slot as usize) * 0x30;
        let lq_r = unsafe { rd::<[f32; 4]>(local_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let lt_r = unsafe { rd::<[f32; 4]>(local_ptr + 0x10) }.unwrap_or([0.0; 4]);
        let ls_r = unsafe { rd::<[f32; 4]>(local_ptr + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
        let lq = Quat::new(lq_r[0], lq_r[1], lq_r[2], lq_r[3]);
        let lt = Vec3::new(lt_r[0], lt_r[1], lt_r[2]);
        let ls = Vec3::new(ls_r[0], ls_r[1], ls_r[2]);

        let parent_idx = unsafe { get_bone_parent(bone_idx, part0_count, part0_parents, extra_parents) };
        let (pq, pt, ps) = if parent_idx < 0 || parent_idx >= total_bones {
            let p0 = unsafe { rd::<[f32; 4]>(root_obj_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let p1 = unsafe { rd::<[f32; 4]>(root_obj_ptr + 0x10) }.unwrap_or([0.0; 4]);
            let p2 = unsafe { rd::<[f32; 4]>(root_obj_ptr + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
            (Quat::new(p0[0], p0[1], p0[2], p0[3]), Vec3::new(p1[0], p1[1], p1[2]), Vec3::new(p2[0], p2[1], p2[2]))
        } else {
            let pslot = unsafe { rd::<i16>(remap_base + (parent_idx as usize) * 2) }.unwrap_or(-1);
            if pslot >= 0 && (pslot as i32) < active_slots {
                let pp = obj_base + (pslot as usize) * 0x30;
                let p0 = unsafe { rd::<[f32; 4]>(pp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let p1 = unsafe { rd::<[f32; 4]>(pp + 0x10) }.unwrap_or([0.0; 4]);
                let p2 = unsafe { rd::<[f32; 4]>(pp + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
                (Quat::new(p0[0], p0[1], p0[2], p0[3]), Vec3::new(p1[0], p1[1], p1[2]), Vec3::new(p2[0], p2[1], p2[2]))
            } else {
                unremapped_cnt += 1;
                if let Some(f) = compute_unremapped {
                    let mut tmp = Aligned12([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0]);
                    unsafe { f(skel, &mut tmp.0, parent_idx) };
                    (
                        Quat::new(tmp.0[0], tmp.0[1], tmp.0[2], tmp.0[3]),
                        Vec3::new(tmp.0[4], tmp.0[5], tmp.0[6]),
                        Vec3::new(tmp.0[8], tmp.0[9], tmp.0[10]),
                    )
                } else {
                    (Quat::IDENTITY, Vec3::ZERO, Vec3::ONE)
                }
            }
        };

        let oq = pq.mul(lq);
        let scaled_lt = Vec3::new(ps.x * lt.x, ps.y * lt.y, ps.z * lt.z);
        let ot = pt.add(pq.rotate_vec(scaled_lt));
        let os = Vec3::new(ps.x * ls.x, ps.y * ls.y, ps.z * ls.z);

        let dst = obj_base + (slot as usize) * 0x30;
        unsafe {
            std::ptr::write_unaligned(dst as *mut [f32; 4], [oq.x, oq.y, oq.z, oq.w]);
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [ot.x, ot.y, ot.z, 0.0]);
            std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [os.x, os.y, os.z, 0.0]);
        }
    }
    unremapped_cnt
}

/// Décompose un os objet en repère parent : `q_local = Q_parent⁻¹ * Q'` et
/// `t_local = R(Q_parent)ᵀ (T' − T_parent) / S_parent`. L'échelle parent s'applique à la
/// translation locale, exactement comme dans `rebuild_object_matrices_range`.
fn local_from_object(parent: (Quat, Vec3, Vec3), q: Quat, t: Vec3) -> (Quat, Vec3) {
    let (pq, pt, ps) = parent;
    let lq = pq.conj().mul(q).normalize();
    let d = pq.conj().rotate_vec(t.sub(pt));
    let lt = Vec3::new(
        d.x / ps.x.max(1e-6),
        d.y / ps.y.max(1e-6),
        d.z / ps.z.max(1e-6),
    );
    (lq, lt)
}

/// Écrit `q`/`t` d'un slot local 48 o sans toucher `t_w` (+0x1C), l'échelle locale (+0x20)
/// ni `s_w` (+0x2C) : la pose stock reste la référence pour tout le reste du slot.
unsafe fn write_local_qt(dst: usize, q: Quat, t: Vec3) {
    let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
    unsafe {
        std::ptr::write_unaligned(dst as *mut [f32; 4], [q.x, q.y, q.z, q.w]);
        std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t.x, t.y, t.z, t_w]);
    }
}

// SKEL_Head : +X vers le palais, +Y vers l'avant. Un pitch positif
// relève l'axe intérieur (-Y) vers +X, sans déplacer le point d'entrée.
fn calibrated_channel(raw: Vec3, head: Quat, [up, fwd, pitch]: [f32; 3]) -> (Vec3, Quat) {
    let entrance = raw.add(head.rotate_vec(Vec3::new(up, fwd, 0.)));
    let channel = head.mul(Quat::from_axis_angle(
        Vec3::new(0., 0., 1.), pitch.to_radians() - std::f32::consts::FRAC_PI_2,
    )).normalize();
    (entrance, channel)
}

/// Résout (ou réapplique) la chaîne IK orale et écrit les 6 slots locaux de
/// `MH_C_PenisBase..Tip`. `true` = pose écrite, `apply_oral_penis_lock` court-circuité.
unsafe fn apply_chain_ik(skel: usize, st: &DriverState, from_pose_tick: bool) -> bool {
    use crate::oral_addon::chain_ik;

    // Même interrupteur que le verrou stock : sans érection active, VISF ne pose rien.
    if !chain_ik::armed() || !ERECT_ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let Some(actor) = st.actors[0].as_ref() else { return false };
    if actor.skel != skel || actor.penis_bones.len() != PENIS_CHAIN.len() {
        return false;
    }
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return false;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return false;
    }
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let slot_of = |bidx: i32| -> Option<usize> {
        if bidx < 0 || bidx >= total_bones {
            return None;
        }
        let s = unsafe { rd::<i16>(remap_base + (bidx as usize) * 2) }.unwrap_or(-1);
        if s >= 0 && (s as i32) < active_slots { Some(s as usize) } else { None }
    };

    // 6/6 : chaque os de `MH_C_PenisBase..Tip` doit avoir un slot actif.
    let mut slots = [0usize; PENIS_CHAIN.len()];
    for (i, pb) in actor.penis_bones.iter().enumerate() {
        let Some(slot) = slot_of(pb.bone_idx) else { return false };
        slots[i] = slot;
    }

    // Base du pénis : objet -> monde (ancre + yaw), même convention que le verrou stock.
    let base_obj_ptr = obj_base + slots[0] * 0x30;
    let bq_r = unsafe { rd::<[f32; 4]>(base_obj_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let bt_r = unsafe { rd::<[f32; 3]>(base_obj_ptr + 0x10) }.unwrap_or([0.0; 3]);
    let base_obj_q = Quat::new(bq_r[0], bq_r[1], bq_r[2], bq_r[3]).normalize();
    let base_obj_t = Vec3::new(bt_r[0], bt_r[1], bt_r[2]);

    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let world_pos0 = st.anchor.add(interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw));
    let world_yaw0 = st.anchor_yaw + interp_yaw + actor.nudge_yaw;
    let yaw = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), world_yaw0);
    let base_w = world_pos0.add(base_obj_t.rotate_z(world_yaw0));
    let base_q_w = yaw.mul(base_obj_q).normalize();

    // Canal bouche publié par `publish_oral_mouth_target`.
    let mouth_w = Vec3::new(
        f32::from_bits(ORAL_MOUTH_TARGET_W[0].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_W[1].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_W[2].load(Ordering::Relaxed)),
    );
    let mouth_q_w = Quat::new(
        f32::from_bits(ORAL_MOUTH_TARGET_Q[0].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_Q[1].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_Q[2].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_Q[3].load(Ordering::Relaxed)),
    )
    .normalize();
    let (entrance, channel) = calibrated_channel(mouth_w.sub(base_w), mouth_q_w, chain_ik::mouth_settings());
    if !entrance.x.is_finite() || !entrance.y.is_finite() || !entrance.z.is_finite() {
        return false;
    }
    // Pré-oriente la base du solveur vers la bouche : le `+X` brut du squelette peut être
    // très éloigné de l'axe bouche/base, ce qui faisait perdre le contact au retrait.
    let base_q_w = aim_base_quat(base_q_w, entrance, chain_ik::base_aim_weight());

    // Un seul `step()` par tick de pose ; l'autre tick réapplique le cache tel quel.
    let solved = if from_pose_tick {
        // Acteur receveur : c'est sa bouche qui se déforme, pas le porteur du pénis.
        let receiver = if st.oral_role.female_gives_oral() { 1 } else { 0 };
        chain_ik::step(chain_ik::Frame {
            actor: receiver,
            partner_local: unsafe { read_bone_obj_translation(skel, actor.oral_rig.head_idx) }
                .map(|head| {
                    crate::oral_addon::oral_expression::partner_local(
                        head, world_pos0, world_yaw0, mouth_w, mouth_q_w,
                    )
                }),
            base: chain_ik::vec3(Vec3::ZERO),
            rotation: chain_ik::quat(base_q_w),
            entrance: chain_ik::vec3(entrance),
            channel_rotation: chain_ik::quat(channel),
            bones: slots.len() as u8,
        })
    } else {
        chain_ik::cached()
    };
    let Some(solved) = solved else { return false };

    // Sorties solveur (repère monde translaté à la base) -> repère objet du squelette.
    let yaw_inv = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), -world_yaw0);
    let mut q_obj = [Quat::IDENTITY; PENIS_CHAIN.len()];
    let mut t_obj = [Vec3::ZERO; PENIS_CHAIN.len()];
    let mut s_obj = [Vec3::ONE; PENIS_CHAIN.len()];
    for i in 0..PENIS_CHAIN.len() {
        let q_w = Quat::new(
            solved[i].rot[0],
            solved[i].rot[1],
            solved[i].rot[2],
            solved[i].rot[3],
        )
        .normalize();
        let t_w = base_w.add(Vec3::new(
            solved[i].pos[0],
            solved[i].pos[1],
            solved[i].pos[2],
        ));
        q_obj[i] = yaw_inv.mul(q_w).normalize();
        t_obj[i] = t_w.sub(world_pos0).rotate_z(-world_yaw0);
        let s = unsafe { rd::<[f32; 3]>(obj_base + slots[i] * 0x30 + 0x20) }.unwrap_or([1.0; 3]);
        s_obj[i] = Vec3::new(s[0], s[1], s[2]);
    }

    // Parent objet de chaque os : `SKEL_Pelvis` pour la base, puis l'os précédent résolu.
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);
    let pelvis_idx = unsafe {
        get_bone_parent(actor.penis_bones[0].bone_idx, part0_count, part0_parents, extra_parents)
    };
    let Some(pelvis_slot) = slot_of(pelvis_idx) else { return false };
    let pp = obj_base + pelvis_slot * 0x30;
    let pq_r = unsafe { rd::<[f32; 4]>(pp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let pt_r = unsafe { rd::<[f32; 3]>(pp + 0x10) }.unwrap_or([0.0; 3]);
    let ps_r = unsafe { rd::<[f32; 3]>(pp + 0x20) }.unwrap_or([1.0; 3]);
    let mut parents = [(Quat::IDENTITY, Vec3::ZERO, Vec3::ONE); PENIS_CHAIN.len()];
    parents[0] = (
        Quat::new(pq_r[0], pq_r[1], pq_r[2], pq_r[3]).normalize(),
        Vec3::new(pt_r[0], pt_r[1], pt_r[2]),
        Vec3::new(ps_r[0], ps_r[1], ps_r[2]),
    );
    for i in 1..PENIS_CHAIN.len() {
        parents[i] = (q_obj[i - 1], t_obj[i - 1], s_obj[i - 1]);
    }

    for i in 0..PENIS_CHAIN.len() {
        let dst = pose_buf + slots[i] * 0x30;
        // `q_local = Q_parent⁻¹ * Q'`, `t_local = R(Q_parent)ᵀ (T' − T_parent) / S_parent`.
        // `t_w` (+0x1C), l'échelle locale (+0x20) et `s_w` (+0x2C) restent ceux de VISF.
        let (lq, lt) = local_from_object(parents[i], q_obj[i], t_obj[i]);
        unsafe { write_local_qt(dst, lq, lt) };
    }
    let lo = actor.penis_bones.iter().map(|b| b.bone_idx).min().unwrap_or(0);
    let hi = actor.penis_bones.iter().map(|b| b.bone_idx).max().unwrap_or(0);
    unsafe { rebuild_object_matrices_range(skel, lo, hi + 1) };
    true
}

/// `secondary_retract` : légère rétraction locale de `FB_Tongue01..03` (acteur 1).
unsafe fn apply_chain_ik_tongue(skel: usize, st: &DriverState) {
    use crate::oral_addon::chain_ik;

    if !chain_ik::valid() {
        return;
    }
    let Some(actor) = st.actors[1].as_ref() else { return };
    if actor.skel != skel || actor.oral_rig.tongues.is_empty() {
        return;
    }
    let retract = chain_ik::weights().secondary_retract;
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return;
    }
    let n = active_slots as usize;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    for (i, tongue) in actor.oral_rig.tongues.iter().take(3).enumerate() {
        if tongue.bone_idx < 0 || tongue.bone_idx >= total_bones {
            continue;
        }
        let slot = unsafe { rd::<i16>(remap_base + (tongue.bone_idx as usize) * 2) }.unwrap_or(-1);
        if slot < 0 || (slot as i32) >= active_slots {
            continue;
        }
        lo = lo.min(tongue.bone_idx);
        hi = hi.max(tongue.bone_idx);
        let w = retract[i.min(2)];
        if w <= 0.001 {
            continue;
        }
        let dst = pose_buf + (slot as usize) * 0x30;
        let t_r = unsafe { rd::<[f32; 3]>(dst + 0x10) }.unwrap_or([0.0; 3]);
        let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
        // Recul le long de l'axe local du segment (-X), 3 mm au maximum.
        let t = Vec3::new(t_r[0] - 0.003 * w, t_r[1], t_r[2]);
        unsafe {
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t.x, t.y, t.z, t_w]);
        }
    }
    if lo <= hi {
        unsafe { rebuild_object_matrices_range(skel, lo, hi + 1) };
    }
}

/// Rebuilds `part0` base body bones, runs live breast/butt jiggle physics + oral mouth tracking on
/// actor 1, then rebuilds `part1+` attached drawable/clothing/facial/genital bones so any clothing
/// parented under `SEC_*_Breast` or `MH_*_Butt` moves in lockstep with zero clipping, and finally
/// runs oral penis tracking on actor 0.
unsafe fn rebuild_skeleton_with_physics(skel: usize, idx: usize, from_pose_tick: bool, rebuilt: Option<u64>) {
    let part0 = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let total = unsafe { rd::<i32>(skel + 0x1D4) }.unwrap_or(0);
    let split = part0.clamp(0, total);
    let u0 = rebuilt.unwrap_or_else(|| unsafe { rebuild_object_matrices_range(skel, 0, split) });
    if idx == 1 {
        if let Ok(mut st) = DRIVER.lock() {
            if st.oral_role.female_gives_oral() {
                unsafe { publish_oral_mouth_target(skel, &st) };
            } else {
                clear_oral_mouth_target();
            }
            if st.oral_role.male_gives_oral() {
                unsafe { publish_oral_vagina_target(skel, &st) };
            } else {
                ORAL_VAGINA_TARGET_VALID.store(false, Ordering::Release);
            }
            // `secondary_retract` : la langue d'actor 1 suit le solveur, jamais `FB_Jaw`.
            unsafe { apply_chain_ik_tongue(skel, &st) };
            if BREAST_PHYSICS_ENABLED.load(Ordering::Relaxed) || BUTT_PHYSICS_ENABLED.load(Ordering::Relaxed) {
                unsafe { apply_breast_physics(skel, &mut st) };
                unsafe { apply_butt_physics(skel, &mut st) };
            }
        }
    } else if idx == 0 && ORAL_VAGINA_TARGET_VALID.load(Ordering::Acquire) {
        if let Ok(st) = DRIVER.lock() {
            if st.oral_role.male_gives_oral() {
                unsafe { apply_male_oral_head_track(skel, &st, split) };
            }
        }
    }
    let u1 = unsafe { rebuild_object_matrices_range(skel, split, total) };
    let unremapped_total = u0 + u1;
    if unremapped_total > 0 {
        UNREMAPPED_PARENTS[idx].store(unremapped_total, Ordering::Relaxed);
    }
    if idx == 0 {
        let mut handled = false;
        if ORAL_MOUTH_TARGET_VALID.load(Ordering::Acquire) {
            if let Ok(st) = DRIVER.lock() {
                if st.oral_role.female_gives_oral() {
                    if crate::oral_addon::active() {
                        if let Some(a) = st.actors[0].as_ref().filter(|a| a.skel == skel) {
                            unsafe { crate::oral_addon::chain(skel, a.penis_bones.iter().map(|b| b.bone_idx)) };
                        }
                    }
                    handled = unsafe { apply_chain_ik(skel, &st, from_pose_tick) };
                    if !handled {
                        unsafe { apply_oral_penis_lock(skel, &st) };
                    }
                }
            }
        }
        if !handled {
            // Hors conditions valides (non oral, `< 6/6`, désarmé) : VISF stock, solveur vidé.
            crate::oral_addon::chain_ik::reset();
        }
    }
}

const CLAVICLE_RETRACTION_RECOVERY: f32 = 0.75;
// Reduced from the initial 0.25 experiment: a 10-11 deg protraction on the `table` contact
// pose drifted the wrist by ~94 mm in FK, so the arm-advancement contribution is damped.
const CLAVICLE_PROTRACTION_GAIN: f32 = 0.15;
const CLAVICLE_MAX_PROTRACTION_DEG: f32 = 28.0;
const CLAVICLE_ELEVATION_RECOVERY: f32 = 0.65;
const CLAVICLE_MAX_ELEVATION_DEG: f32 = 14.0;
const CLAVICLE_DEADZONE_DEG: f32 = 3.0;

/// Quadratic onset joins the original linear response with matching slope.
fn clavicle_excess(deg: f32) -> f32 {
    let x = deg - CLAVICLE_DEADZONE_DEG;
    if x.abs() < 1.0 { 0.25 * (x + 1.0).powi(2) } else { x.max(0.0) }
}

fn clavicle_side(hash: u32) -> Option<f32> {
    match hash {
        4217502645 => Some(1.0),  // SKEL_L_Clavicle
        2972730844 => Some(-1.0), // SKEL_R_Clavicle
        _ => None,
    }
}

/// Wraps an angle difference into `[-180, 180)` degrees.
fn wrap_clavicle_deg(deg: f32) -> f32 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Clavicle +X azimuth in the parent `Spine6` frame, mirrored left/right around the chest.
/// `+X up, +Y forward, +Z left`; the lateral axis is `side * Z`.
fn clavicle_azimuth_deg(v: Vec3, side: f32) -> f32 {
    v.y.atan2(side * v.z).to_degrees()
}

/// Clavicle +X elevation above the horizontal plane in `Spine6`.
fn clavicle_elevation_deg(v: Vec3) -> f32 {
    v.x.atan2((v.y * v.y + v.z * v.z).sqrt()).to_degrees()
}

/// Robust anterior arm measure: angle of the arm direction out of the coronal plane
/// (`asin` of the forward component). Continuous and stable even for a vertical arm,
/// unlike a horizontal azimuth.
fn arm_anterior_deg(dir: Vec3) -> f32 {
    dir.y.clamp(-1.0, 1.0).asin().to_degrees()
}

#[derive(Clone, Copy)]
struct ClavicleAngles {
    retraction_deg: f32,
    depression_deg: f32,
    arm_advance_deg: f32,
    protraction_deg: f32,
    elevation_deg: f32,
}

/// Computes the raw clavicle/arm angles plus the bounded `(protraction_deg, elevation_deg)`
/// correction from the original animated local rotations and their bind defaults. Returns
/// `None` for missing/non-finite data so callers keep the original pose untouched.
fn clavicle_angles_deg(
    hash: u32,
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_def_clavicle: Quat,
    q_def_upperarm: Quat,
) -> Option<ClavicleAngles> {
    let side = clavicle_side(hash)?;
    let inputs = [q_clavicle, q_upperarm, q_def_clavicle, q_def_upperarm];
    for q in inputs {
        if !(q.x.is_finite() && q.y.is_finite() && q.z.is_finite() && q.w.is_finite()) {
            return None;
        }
        let n2 = q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w;
        if !n2.is_finite() || n2 <= 1e-8 {
            return None;
        }
    }
    let q_c = q_clavicle.normalize();
    let q_u = q_upperarm.normalize();
    let qd_c = q_def_clavicle.normalize();
    let qd_u = q_def_upperarm.normalize();

    let x_axis = Vec3::new(1.0, 0.0, 0.0);
    let clav_anim = q_c.rotate_vec(x_axis);
    let clav_ref = qd_c.rotate_vec(x_axis);
    // Positive = animated clavicle is more retracted/depressed than bind.
    let retraction_deg = wrap_clavicle_deg(
        clavicle_azimuth_deg(clav_ref, side) - clavicle_azimuth_deg(clav_anim, side),
    );
    let depression_deg = wrap_clavicle_deg(
        clavicle_elevation_deg(clav_ref) - clavicle_elevation_deg(clav_anim),
    );

    let arm_anim = q_c.mul(q_u).rotate_vec(x_axis);
    let arm_ref = qd_c.mul(qd_u).rotate_vec(x_axis);
    if !(arm_anim.len_sq() > 1e-8 && arm_ref.len_sq() > 1e-8) {
        return None;
    }
    let arm_anim = arm_anim.normalize();
    let arm_ref = arm_ref.normalize();
    let arm_advance_deg = arm_anterior_deg(arm_anim) - arm_anterior_deg(arm_ref);

    let raw = CLAVICLE_RETRACTION_RECOVERY * clavicle_excess(retraction_deg)
        + CLAVICLE_PROTRACTION_GAIN * clavicle_excess(arm_advance_deg);
    let lift = CLAVICLE_ELEVATION_RECOVERY * clavicle_excess(depression_deg);
    let protraction_deg = CLAVICLE_MAX_PROTRACTION_DEG * (raw / CLAVICLE_MAX_PROTRACTION_DEG).tanh();
    let elevation_deg = CLAVICLE_MAX_ELEVATION_DEG * (lift / CLAVICLE_MAX_ELEVATION_DEG).tanh();

    if !(protraction_deg.is_finite() && elevation_deg.is_finite()) {
        return None;
    }
    Some(ClavicleAngles {
        retraction_deg,
        depression_deg,
        arm_advance_deg,
        protraction_deg,
        elevation_deg,
    })
}

/// Computes `(protraction_deg, elevation_deg)` from the original animated clavicle/upper-arm
/// local rotations and their bind defaults. Returns `None` for missing/non-finite data so the
/// callers keep the original pose untouched.
fn clavicle_correction_angles_deg(
    hash: u32,
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_def_clavicle: Quat,
    q_def_upperarm: Quat,
) -> Option<(f32, f32)> {
    clavicle_angles_deg(
        hash,
        q_clavicle,
        q_upperarm,
        q_def_clavicle,
        q_def_upperarm,
    )
    .map(|a| (a.protraction_deg, a.elevation_deg))
}

/// Pre-multiplied world/parent-space delta `D` for a clavicle. The sign conventions and axis
/// match the previously validated 5 deg correction: `Spine6` frame, `+X up, +Y forward,
/// +Z left`, mirrored left/right around the chest.
fn clavicle_correction_delta(
    hash: u32,
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_def_clavicle: Quat,
    q_def_upperarm: Quat,
) -> Option<Quat> {
    let side = clavicle_side(hash)?;
    let (protraction_deg, elevation_deg) = clavicle_correction_angles_deg(
        hash,
        q_clavicle,
        q_upperarm,
        q_def_clavicle,
        q_def_upperarm,
    )?;
    if protraction_deg <= 1e-5 && elevation_deg <= 1e-5 {
        return Some(Quat::IDENTITY);
    }
    let protract_axis = Vec3::new(-side, 0.2 * side, 0.0).normalize();
    // Raising the lateral clavicle direction toward +X: +Y for left, -Y for right.
    let elevate_axis = Vec3::new(0.0, side, 0.0).normalize();
    let d_protract = Quat::from_axis_angle(protract_axis, protraction_deg.to_radians());
    let d_elevate = Quat::from_axis_angle(elevate_axis, elevation_deg.to_radians());
    Some(d_elevate.mul(d_protract).normalize())
}

// MR1, Spine6 space: +X up, +Y forward, +Z left. Mirror around the chest.
fn protract_clavicle(
    hash: u32,
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_def_clavicle: Quat,
    q_def_upperarm: Quat,
) -> Quat {
    match clavicle_correction_delta(
        hash,
        q_clavicle,
        q_upperarm,
        q_def_clavicle,
        q_def_upperarm,
    ) {
        Some(delta) if delta != Quat::IDENTITY => delta.mul(q_clavicle).normalize(),
        _ => q_clavicle,
    }
}

const ARM_COMP_MAX_DEG: f32 = 24.0;
const ARM_COMP_MAX_RAD: f32 = ARM_COMP_MAX_DEG * std::f32::consts::PI / 180.0;
const ARM_COMP_MAX_HAND_DEG: f32 = 30.0;
const ARM_COMP_MAX_HAND_RAD: f32 = ARM_COMP_MAX_HAND_DEG * std::f32::consts::PI / 180.0;
// Limit measured wrist drift, including error from the upper-arm angular cap.
const ARM_COMP_RESIDUAL_SOFT_LIMIT_M: f32 = 0.010;
const ARM_COMP_MIN_CLAVICLE_SCALE: f32 = 0.10;

#[derive(Clone, Copy)]
struct ArmChainSample {
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_forearm: Quat,
    q_hand: Quat,
    t_clavicle: Vec3,
    t_upperarm: Vec3,
    t_forearm: Vec3,
    t_hand: Vec3,
}

#[derive(Clone, Copy)]
struct ArmChainState {
    shoulder: Vec3,
    elbow: Vec3,
    wrist: Vec3,
    hand_orientation: Quat,
}

#[derive(Clone, Copy)]
struct ArmCompensation {
    clavicle_delta: Quat,
    upperarm_delta: Quat,
    hand_delta: Quat,
}

#[derive(Clone, Copy)]
struct ArmCompensationCandidate {
    comp: ArmCompensation,
    drift_after_m: f32,
}

fn finite_quat(q: Quat) -> bool {
    q.x.is_finite() && q.y.is_finite() && q.z.is_finite() && q.w.is_finite()
}

fn unit_quat(q: Quat) -> Option<Quat> {
    if !finite_quat(q) {
        return None;
    }
    let n2 = q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w;
    if !n2.is_finite() || n2 <= 1e-8 {
        return None;
    }
    Some(q.normalize())
}

fn finite_vec(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn unit_vec(v: Vec3) -> Option<Vec3> {
    if !finite_vec(v) {
        return None;
    }
    let n2 = v.len_sq();
    if !n2.is_finite() || n2 <= 1e-12 {
        return None;
    }
    Some(v.scale(1.0 / n2.sqrt()))
}

fn quat_angle_rad(q: Quat) -> f32 {
    2.0 * q.w.abs().clamp(0.0, 1.0).acos()
}

/// Direct kinematics of Clavicle -> UpperArm -> Forearm -> Hand in `Spine6` (zero translation
/// for `Spine6` itself). Returns `None` for invalid data so callers keep the original pose.
fn arm_chain_fk(
    sample: ArmChainSample,
    q_clavicle: Quat,
    q_upperarm: Quat,
    q_forearm: Quat,
    q_hand: Quat,
) -> Option<ArmChainState> {
    let q_c = unit_quat(q_clavicle)?;
    let q_u = unit_quat(q_upperarm)?;
    let q_f = unit_quat(q_forearm)?;
    let q_h = unit_quat(q_hand)?;
    if !finite_vec(sample.t_clavicle)
        || !finite_vec(sample.t_upperarm)
        || !finite_vec(sample.t_forearm)
        || !finite_vec(sample.t_hand)
        || sample.t_forearm.len_sq() <= 1e-10
        || sample.t_hand.len_sq() <= 1e-10
    {
        return None;
    }
    let shoulder = sample.t_clavicle.add(q_c.rotate_vec(sample.t_upperarm));
    let q_uc = q_c.mul(q_u).normalize();
    let elbow = shoulder.add(q_uc.rotate_vec(sample.t_forearm));
    let q_fc = q_uc.mul(q_f).normalize();
    let wrist = elbow.add(q_fc.rotate_vec(sample.t_hand));
    let hand_orientation = q_fc.mul(q_h).normalize();
    if !finite_vec(shoulder)
        || !finite_vec(elbow)
        || !finite_vec(wrist)
        || !finite_quat(hand_orientation)
    {
        return None;
    }
    Some(ArmChainState {
        shoulder,
        elbow,
        wrist,
        hand_orientation,
    })
}

fn arm_bone_lengths_ok(state: &ArmChainState, sample: &ArmChainSample) -> bool {
    let upper = state.elbow.sub(state.shoulder).len_sq().sqrt();
    let fore = state.wrist.sub(state.elbow).len_sq().sqrt();
    let expected_upper = sample.t_forearm.len_sq().sqrt();
    let expected_fore = sample.t_hand.len_sq().sqrt();
    (upper - expected_upper).abs() <= 1e-4 && (fore - expected_fore).abs() <= 1e-4
}

fn elbow_bend_cos(state: &ArmChainState) -> Option<f32> {
    let upper = unit_vec(state.elbow.sub(state.shoulder))?;
    let fore = unit_vec(state.wrist.sub(state.elbow))?;
    let dot = upper.dot(fore);
    if !dot.is_finite() {
        return None;
    }
    Some(dot.clamp(-1.0, 1.0))
}

/// Builds the state D candidate for one side: applies the given clavicle delta, rotates the
/// upper arm by the minimal (clamped) rotation aligning `S1->W1` onto `S1->W0`, and adds a
/// local hand counter-rotation to restore the original world hand orientation. Returns `None`
/// if any input is invalid, the compensation increases wrist drift, or it inverts the elbow,
/// so the caller can keep state C (clavicle only) as the best valid fallback.
fn arm_compensation_candidate(
    sample: ArmChainSample,
    clavicle_delta: Quat,
) -> Option<ArmCompensationCandidate> {
    let delta = unit_quat(clavicle_delta)?;
    let q_clav = unit_quat(sample.q_clavicle)?;
    let q_upper = unit_quat(sample.q_upperarm)?;
    let q_fore = unit_quat(sample.q_forearm)?;
    let q_hand = unit_quat(sample.q_hand)?;
    let q_c = delta.mul(q_clav).normalize();
    if !finite_quat(q_c) {
        return None;
    }
    let state_a = arm_chain_fk(sample, q_clav, q_upper, q_fore, q_hand)?;
    let state_c = arm_chain_fk(sample, q_c, q_upper, q_fore, q_hand)?;
    if !arm_bone_lengths_ok(&state_a, &sample) || !arm_bone_lengths_ok(&state_c, &sample) {
        return None;
    }
    let current = unit_vec(state_c.wrist.sub(state_c.shoulder))?;
    let target = unit_vec(state_a.wrist.sub(state_c.shoulder))?;
    let world_delta = quat_from_to_clamped(current, target, ARM_COMP_MAX_RAD);
    if !finite_quat(world_delta)
        || quat_angle_rad(world_delta) > ARM_COMP_MAX_RAD + 1e-3
    {
        return None;
    }
    // D_local = inverse(Qc) * D * Qc, then pre-multiplied on the local upper-arm rotation.
    let local_delta = q_c.conj().mul(world_delta).mul(q_c).normalize();
    if !finite_quat(local_delta) {
        return None;
    }
    let q_upper_new = local_delta.mul(q_upper).normalize();
    if !finite_quat(q_upper_new) {
        return None;
    }
    let state_d = arm_chain_fk(sample, q_c, q_upper_new, q_fore, q_hand)?;
    if !arm_bone_lengths_ok(&state_d, &sample) {
        return None;
    }
    let drift_before_m = state_c.wrist.dist(state_a.wrist);
    let drift_after_m = state_d.wrist.dist(state_a.wrist);
    if !drift_before_m.is_finite()
        || !drift_after_m.is_finite()
        || drift_after_m > drift_before_m + 1e-6
    {
        return None;
    }
    // A pure upper-arm rotation preserves elbow flexion; also reject any elbow flip.
    let bend_c = elbow_bend_cos(&state_c)?;
    let bend_d = elbow_bend_cos(&state_d)?;
    if (bend_d - bend_c).abs() > 1e-3 {
        return None;
    }
    let upper_c = unit_vec(state_c.elbow.sub(state_c.shoulder))?;
    let upper_d = unit_vec(state_d.elbow.sub(state_d.shoulder))?;
    let upper_dot = upper_c.dot(upper_d);
    if !upper_dot.is_finite() || upper_dot < ARM_COMP_MAX_RAD.cos() - 1e-5 {
        return None;
    }
    // Local hand counter-rotation: restores `Qh0` without touching digits, wrist position or
    // the existing wrist-twist helper distribution (those helpers stay untouched).
    let base_q = q_c.mul(q_upper_new).normalize().mul(q_fore).normalize();
    let hand_local = unit_quat(base_q.conj().mul(state_a.hand_orientation))?;
    let hand_delta = bounded_hand_delta(unit_quat(hand_local.mul(q_hand.conj()))?);
    Some(ArmCompensationCandidate {
        comp: ArmCompensation {
            clavicle_delta: delta,
            upperarm_delta: local_delta,
            hand_delta,
        },
        drift_after_m,
    })
}

fn bounded_hand_delta(delta: Quat) -> Quat {
    let angle = quat_angle_rad(delta);
    if angle > ARM_COMP_MAX_HAND_RAD {
        scaled_quat_delta(delta, ARM_COMP_MAX_HAND_RAD / angle)
    } else {
        delta
    }
}

/// Preserve incomplete-track fallback. For valid chains, retry a smaller correction
/// when the full solve fails or moves the wrist too far from the authored contact.
fn solve_arm_compensation(
    hash: u32,
    sample: ArmChainSample,
    q_def_clavicle: Quat,
    q_def_upperarm: Quat,
) -> Option<ArmCompensation> {
    let q_clav = unit_quat(sample.q_clavicle)?;
    let q_upper = unit_quat(sample.q_upperarm)?;
    let q_def_c = unit_quat(q_def_clavicle)?;
    let q_def_u = unit_quat(q_def_upperarm)?;
    let corrected = unit_quat(protract_clavicle(
        hash, q_clav, q_upper, q_def_c, q_def_u,
    ))?;
    let delta_c = unit_quat(corrected.mul(q_clav.conj()))?;
    let fallback_c = ArmCompensation {
        clavicle_delta: delta_c,
        upperarm_delta: Quat::IDENTITY,
        hand_delta: Quat::IDENTITY,
    };
    if unit_quat(sample.q_forearm).is_none() || unit_quat(sample.q_hand).is_none()
        || unit_vec(sample.t_forearm).is_none() || unit_vec(sample.t_hand).is_none()
    {
        return Some(fallback_c);
    }
    let first = arm_compensation_candidate(sample, delta_c);
    let scale = first.map_or(ARM_COMP_MIN_CLAVICLE_SCALE, |c| {
        (ARM_COMP_RESIDUAL_SOFT_LIMIT_M / c.drift_after_m).clamp(ARM_COMP_MIN_CLAVICLE_SCALE, 1.0)
    });
    if scale < 1.0 {
        let smaller = scaled_quat_delta(delta_c, scale);
        if let Some(retry) = arm_compensation_candidate(sample, smaller) {
            if first.is_none_or(|c| retry.drift_after_m <= c.drift_after_m) {
                return Some(retry.comp);
            }
        }
    }
    first.map(|c| c.comp)
}

#[inline]
fn scaled_quat_delta(delta: Quat, fraction: f32) -> Quat {
    if !finite_quat(delta) || quat_angle_rad(delta) <= 1e-6 {
        return Quat::IDENTITY;
    }
    Quat::IDENTITY
        .slerp(delta, fraction.clamp(0.0, 1.0))
        .normalize()
}

/// Converts a Spine6-frame delta into the local frame of a parent whose bind orientation
/// relative to Spine6 is `q_parent_rel_spine6`: `D_local = Q_parent⁻¹ * D * Q_parent`.
#[inline]
fn parent_frame_delta(delta_spine6: Quat, q_parent_rel_spine6: Quat) -> Quat {
    q_parent_rel_spine6
        .conj()
        .mul(delta_spine6)
        .mul(q_parent_rel_spine6)
        .normalize()
}

fn scapula_local_delta(
    mode: ScapulaMode,
    q_parent_rel_spine6: Quat,
    clavicle_delta: Quat,
) -> Quat {
    match mode {
        ScapulaMode::DriveSpine6 => parent_frame_delta(
            scaled_quat_delta(clavicle_delta, SCAPULA_PROTRACTION_FRACTION),
            q_parent_rel_spine6,
        ),
        _ => Quat::IDENTITY,
    }
}

fn shoulder_local_delta(
    mode: ShoulderHelperMode,
    q_parent_rel_spine6: Quat,
    clavicle_delta: Quat,
) -> Quat {
    match mode {
        ShoulderHelperMode::DriveSpine6 => parent_frame_delta(
            scaled_quat_delta(clavicle_delta, SHOULDER_HELPER_PROTRACTION_FRACTION),
            q_parent_rel_spine6,
        ),
        _ => Quat::IDENTITY,
    }
}

/// Temporary throttled diagnostic for the upper-back pinch investigation. Logs the raw
/// clavicle/arm measurements, the animated-vs-bind clavicle delta, the `.panim` clavicle
/// translation offset, and whether state D (`arm_compensation`) was solved/applied.
#[allow(clippy::too_many_arguments)]
fn log_clavicle_diagnostic(
    actor_idx: usize,
    side: &str,
    frame: u64,
    hash: u32,
    sample: &ArmChainSample,
    q_def_clavicle: Quat,
    t_def_clavicle: Vec3,
    q_def_upperarm: Quat,
    comp: Option<ArmCompensation>,
    applied: bool,
    scapula: Option<&ScapulaRig>,
    shoulders: Option<&ShoulderChainRig>,
) {
    let angles = clavicle_angles_deg(
        hash,
        sample.q_clavicle,
        sample.q_upperarm,
        q_def_clavicle,
        q_def_upperarm,
    );
    let (retraction_deg, depression_deg, arm_advance_deg, protraction_deg, elevation_deg) =
        angles.map_or(
            (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            |a| {
                (
                    a.retraction_deg,
                    a.depression_deg,
                    a.arm_advance_deg,
                    a.protraction_deg,
                    a.elevation_deg,
                )
            },
        );
    let clav_def_delta_deg = quat_angle_rad(
        sample
            .q_clavicle
            .mul(q_def_clavicle.conj())
            .normalize(),
    )
    .to_degrees();
    let t_clav_delta_mm = sample.t_clavicle.dist(t_def_clavicle) * 1000.0;
    let full_delta = clavicle_correction_delta(
        hash,
        sample.q_clavicle,
        sample.q_upperarm,
        q_def_clavicle,
        q_def_upperarm,
    )
    .unwrap_or(Quat::IDENTITY);
    let full_delta_deg = quat_angle_rad(full_delta).to_degrees();
    let (clavicle_scale, upperarm_delta_deg) = comp.map_or((0.0, 0.0), |c| {
        let applied_deg = quat_angle_rad(c.clavicle_delta).to_degrees();
        let scale = if full_delta_deg > 1e-4 {
            applied_deg / full_delta_deg
        } else {
            1.0
        };
        (scale, quat_angle_rad(c.upperarm_delta).to_degrees())
    });
    let (scap_parent, scap_mode, scap_deg) = match scapula {
        Some(rig) => {
            let deg = match (rig.mode, comp) {
                (ScapulaMode::InheritClavicle, Some(c)) => {
                    quat_angle_rad(c.clavicle_delta).to_degrees()
                }
                (ScapulaMode::DriveSpine6, Some(c)) => quat_angle_rad(scapula_local_delta(
                    rig.mode,
                    rig.q_parent_rel_spine6,
                    c.clavicle_delta,
                ))
                .to_degrees(),
                _ => 0.0,
            };
            (rig.parent_name.as_str(), rig.mode.label(), deg)
        }
        None => ("missing", ScapulaMode::Missing.label(), 0.0),
    };
    let shoulder_summary = shoulders.map_or("missing", |s| s.summary.as_str());
    tracing::info!(
        target: "intimacy[clav_diag]",
        "actor={actor_idx} side={side} frame={frame} ret={retraction_deg:.2} dep={depression_deg:.2} adv={arm_advance_deg:.2} prot={protraction_deg:.2} elev={elevation_deg:.2} clav_def={clav_def_delta_deg:.2} t_clav={t_clav_delta_mm:.2}mm solve={solve} applied={applied} clav_scale={clavicle_scale:.3} upper_delta={upperarm_delta_deg:.2} fore={fore} hand={hand} scap_parent={scap_parent} scap_mode={scap_mode} scap_deg={scap_deg:.2} shoulders={shoulder_summary}",
        solve = comp.is_some(),
        fore = finite_quat(sample.q_forearm),
        hand = finite_quat(sample.q_hand),
    );
}

/// Samples one resolved bone track with optional cross-fade from `prev_clip`.
fn sample_resolved_bone(
    actor: &ActorPoseSlot,
    rb: &ResolvedBone,
    f0: usize,
    f1: usize,
    alpha: f32,
    blend: f32,
    prev_cursor: (usize, usize, f32),
) -> (Option<Quat>, Option<Vec3>) {
    let (mut q_tgt, mut t_tgt) = rb.sample_checked(&actor.clip, (f0, f1, alpha), actor.upper.period);

    if blend < 1.0 {
        if let Some(prev) = actor.prev_clip.as_ref() {
            if let Some(prb) = actor.prev_resolved.iter().find(|p| p.bone_idx == rb.bone_idx) {
                let (pq, pt) = prb.sample_checked(prev, prev_cursor, actor.upper.previous_period);
                if let (Some(a), Some(b)) = (pq, q_tgt) {
                    q_tgt = Some(a.slerp(b, blend));
                }
                if let (Some(a), Some(b)) = (pt, t_tgt) {
                    t_tgt = Some(a.lerp(b, blend));
                }
            }
        }
    }
    (q_tgt, t_tgt)
}

/// Applies the sampled `.panim` absolute local bone transforms directly into `skel`'s local pose
/// buffer (`pose_buf + slot*0x30`, verified from `0x144DA5740` & `0x144DA50B0`).
/// Keeps `SKEL_ROOT` (`idx 0`) at its vanilla bind pose and transfers root motion onto its only
/// two children (`SKEL_Pelvis` + `SKEL_Spine_Root`) so `SKEL_ROOT`-referenced systems never detach.
unsafe fn apply_pose_to_skeleton(skel: usize, st: &DriverState, actor_idx: usize, from_fresh_pose: bool) -> Option<u64> {
    let actor = st.actors.get(actor_idx)?.as_ref()?;
    if actor.skel != skel || !is_ped_live(actor.ped) {
        return None;
    }

    // Keep entity & skeleton parent matrix synced smoothly across stage cross-fades so switching
    // stages never applies an instantaneous multi-cm teleport impulse to strand hair simulation.
    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let interp_lift_z = st.prev_stage_lift_z + (st.stage_lift_z - st.prev_stage_lift_z) * sblend;
    let local_off = interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw);
    let world_pos = st.anchor.add(Vec3::new(0.0, 0.0, interp_lift_z)).add(local_off);
    let world_yaw = st.anchor_yaw + interp_yaw + actor.nudge_yaw;
    unsafe { anchor_ped_matrix(actor.ped, skel, world_pos, world_yaw) };

    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return None;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return None;
    }

    let remap_base = pose_buf + (active_slots as usize) * 0x60 + 0x30;
    let (f0, f1, alpha) = frame_cursor(st.time_secs, st.fps, st.frame_count, st.looping);
    let blend = sblend;

    let h_root = joaat32("SKEL_ROOT");
    let h_pelvis = joaat32("SKEL_Pelvis");
    let h_spine_root = joaat32("SKEL_Spine_Root");

    // Pre-extract SKEL_ROOT's relative motion so SKEL_ROOT stays at vanilla bind pose while
    // SKEL_Pelvis & SKEL_Spine_Root inherit the exact mathematically equivalent world transform.
    let mut root_q_rel = Quat::IDENTITY;
    let mut root_t_rel = Vec3::ZERO;
    let mut root_q_def = Quat::IDENTITY;
    let mut root_t_def = Vec3::ZERO;
    if let Some(root_rb) = actor.resolved.iter().find(|r| r.bone_hash == h_root) {
        let (rq, rt) = sample_resolved_bone(actor, root_rb, f0, f1, alpha, blend, st.prev_cursor);
        let q_anim = rq.unwrap_or(root_rb.q_def).normalize();
        let t_anim = rt.unwrap_or(root_rb.t_def);
        root_q_def = root_rb.q_def.normalize();
        root_t_def = root_rb.t_def;
        let q_def_inv = root_q_def.conj();
        root_q_rel = q_def_inv.mul(q_anim).normalize();
        root_t_rel = q_def_inv.rotate_vec(t_anim.sub(root_t_def));
    }

    let expression = crate::oral_addon::oral_expression::current(actor_idx);
    // Actor 0 is the male partner for every VISF scene (including penetration stages whose
    // `oral_role` is `None`). No gender field is stored on `ActorPoseSlot`/`DriverState`, so keep
    // the existing role convention instead of adding a per-frame native gender query here.
    let protract = actor_idx == 0 || actor_idx == 1;
    // Prepare the clavicle/upper-arm/hand corrections from the original animated sampled
    // transforms (after interpolation and cross-fade), before any pose-buffer write and
    // independently of `actor.resolved` track order. Missing/invalid side data leaves that
    // side untouched (or falls back to the clavicle-only state C when arm data is incomplete).
    let h_clav_l = 4217502645u32; // SKEL_L_Clavicle
    let h_clav_r = 2972730844u32; // SKEL_R_Clavicle
    let h_upper_l = joaat32("SKEL_L_UpperArm");
    let h_upper_r = joaat32("SKEL_R_UpperArm");
    let h_fore_l = joaat32("SKEL_L_Forearm");
    let h_fore_r = joaat32("SKEL_R_Forearm");
    let h_hand_l = joaat32("SKEL_L_Hand");
    let h_hand_r = joaat32("SKEL_R_Hand");
    let feet = [joaat32("SKEL_L_Foot"), joaat32("SKEL_R_Foot")];
    // Evaluate once before compensation, using the same clavicle in both passes.
    let upper = actor.upper.prepare(actor, st, actor_idx, root_q_rel, (f0, f1, alpha), blend);
    let diagnostic_frame = from_fresh_pose && st.sim_frame % 60 == 0;
    let mut clavicle_sources = [None; 2];
    let mut arm_compensations: [Option<ArmCompensation>; 2] = [None, None];
    if protract || diagnostic_frame {
        let sides = [
            (h_clav_l, h_upper_l, h_fore_l, h_hand_l),
            (h_clav_r, h_upper_r, h_fore_r, h_hand_r),
        ];
        let invalid_q = Quat::new(f32::NAN, 0.0, 0.0, 0.0);
        for (i, (clav_hash, arm_hash, fore_hash, hand_hash)) in sides.into_iter().enumerate() {
            let side = if i == 0 { "L" } else { "R" };
            let Some(clav_rb) = actor.resolved.iter().find(|r| r.bone_hash == clav_hash) else {
                if diagnostic_frame {
                    tracing::info!(
                        target: "intimacy[clav_diag]",
                        "actor={actor_idx} side={side} frame={} missing=clavicle",
                        st.sim_frame,
                    );
                }
                continue;
            };
            let Some(arm_rb) = actor.resolved.iter().find(|r| r.bone_hash == arm_hash) else {
                if diagnostic_frame {
                    tracing::info!(
                        target: "intimacy[clav_diag]",
                        "actor={actor_idx} side={side} frame={} missing=upperarm",
                        st.sim_frame,
                    );
                }
                continue;
            };
            let (q_clav, t_clav) = sample_resolved_bone(
                actor,
                clav_rb,
                f0,
                f1,
                alpha,
                blend,
                st.prev_cursor,
            );
            clavicle_sources[i] = Some((clav_rb.bone_idx, q_clav.unwrap_or(clav_rb.q_def)));
            let (q_arm, t_arm) = sample_resolved_bone(
                actor,
                arm_rb,
                f0,
                f1,
                alpha,
                blend,
                st.prev_cursor,
            );
            let mut q_fore = invalid_q;
            let mut t_fore = Vec3::ZERO;
            if let Some(rb) = actor.resolved.iter().find(|r| r.bone_hash == fore_hash) {
                let (q, t) = sample_resolved_bone(
                    actor,
                    rb,
                    f0,
                    f1,
                    alpha,
                    blend,
                    st.prev_cursor,
                );
                q_fore = q.unwrap_or(rb.q_def);
                t_fore = t.unwrap_or(rb.t_def);
            }
            let mut q_hand = invalid_q;
            let mut t_hand = Vec3::ZERO;
            if let Some(rb) = actor.resolved.iter().find(|r| r.bone_hash == hand_hash) {
                let (q, t) = sample_resolved_bone(
                    actor,
                    rb,
                    f0,
                    f1,
                    alpha,
                    blend,
                    st.prev_cursor,
                );
                q_hand = q.unwrap_or(rb.q_def);
                t_hand = t.unwrap_or(rb.t_def);
            }
            let sample = ArmChainSample {
                q_clavicle: actor.upper.rotation(&upper, clav_rb, &actor.resolved).or(q_clav).unwrap_or(clav_rb.q_def),
                q_upperarm: q_arm.unwrap_or(arm_rb.q_def),
                q_forearm: q_fore,
                q_hand,
                t_clavicle: t_clav.unwrap_or(clav_rb.t_def),
                t_upperarm: t_arm.unwrap_or(arm_rb.t_def),
                t_forearm: t_fore,
                t_hand,
            };
            let comp = solve_arm_compensation(clav_hash, sample, clav_rb.q_def, arm_rb.q_def);
            if protract {
                arm_compensations[i] = comp;
            }
            if diagnostic_frame {
                log_clavicle_diagnostic(
                    actor_idx,
                    side,
                    st.sim_frame,
                    clav_hash,
                    &sample,
                    clav_rb.q_def,
                    clav_rb.t_def,
                    arm_rb.q_def,
                    comp,
                    protract,
                    actor.limb_helpers.scapulae[i].as_ref(),
                    actor.limb_helpers.shoulders[i].as_ref(),
                );
            }
        }
    }
    for rb in &actor.resolved {
        if rb.bone_idx < 0 || rb.bone_idx >= total_bones {
            continue;
        }
        let slot = unsafe { rd::<i16>(remap_base + (rb.bone_idx as usize) * 2) }.unwrap_or(-1);
        if slot < 0 || (slot as i32) >= active_slots {
            continue;
        }

        let (q_final, t_final) = if rb.bone_hash == h_root {
            // Keep SKEL_ROOT at exact vanilla bind pose!
            (rb.q_def.normalize(), rb.t_def)
        } else {
            let (q_tgt, t_tgt) = sample_resolved_bone(actor, rb, f0, f1, alpha, blend, st.prev_cursor);
            let q_base = actor.upper.rotation(&upper, rb, &actor.resolved).or(q_tgt).unwrap_or(rb.q_def).normalize();
            let t_base = t_tgt.unwrap_or(rb.t_def);
            if rb.bone_hash == h_pelvis || rb.bone_hash == h_spine_root {
                (root_q_rel.mul(q_base).normalize(), root_t_rel.add(root_q_rel.rotate_vec(t_base)))
            } else {
                (q_base, t_base)
            }
        };

        let (q_final, t_final) = expression.map_or((q_final, t_final), |layer| {
            layer.local(rb.bone_hash, q_final, t_final)
        });
        let correction = if protract {
            if rb.bone_hash == h_clav_l {
                arm_compensations[0].map(|c| c.clavicle_delta)
            } else if rb.bone_hash == h_clav_r {
                arm_compensations[1].map(|c| c.clavicle_delta)
            } else if rb.bone_hash == h_upper_l {
                arm_compensations[0].map(|c| c.upperarm_delta)
            } else if rb.bone_hash == h_upper_r {
                arm_compensations[1].map(|c| c.upperarm_delta)
            } else if rb.bone_hash == h_hand_l {
                arm_compensations[0].map(|c| c.hand_delta)
            } else if rb.bone_hash == h_hand_r {
                arm_compensations[1].map(|c| c.hand_delta)
            } else {
                None
            }
        } else {
            None
        };
        let q_final = correction.map_or(q_final, |d| d.mul(q_final).normalize());

        let q_final = if feet.contains(&rb.bone_hash) {
            bound_distal(rb.q_def, q_final, true, true)
        } else if [h_hand_l, h_hand_r].contains(&rb.bone_hash) {
            bound_distal(rb.q_def, q_final, false, true)
        } else {
            q_final
        };

        if rb.bone_hash == h_pelvis && actor_idx < 2 {
            // `t_final` is in `SKEL_ROOT`-rotated local space; transform through `SKEL_ROOT`'s
            // bind pose `(root_q_def, root_t_def)` into actor Z-up object space first!
            let pelv_obj = root_t_def.add(root_q_def.rotate_vec(t_final));
            let pelv_w = world_pos.add(pelv_obj.rotate_z(world_yaw));
            if pelv_w.x.is_finite() && pelv_w.y.is_finite() && pelv_w.z.is_finite() {
                ACTOR_PELVIS_WORLD[actor_idx][0].store(pelv_w.x.to_bits(), Ordering::Relaxed);
                ACTOR_PELVIS_WORLD[actor_idx][1].store(pelv_w.y.to_bits(), Ordering::Relaxed);
                ACTOR_PELVIS_WORLD[actor_idx][2].store(pelv_w.z.to_bits(), Ordering::Relaxed);
                ACTOR_PELVIS_VALID[actor_idx].store(true, Ordering::Release);
            }
        }

        let dst = pose_buf + (slot as usize) * 0x30;
        let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
        let s_w = unsafe { rd::<f32>(dst + 0x2C) }.unwrap_or(0.0);
        unsafe {
            std::ptr::write_unaligned(dst as *mut [f32; 4], [q_final.x, q_final.y, q_final.z, q_final.w]);
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t_final.x, t_final.y, t_final.z, t_w]);
            std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [rb.s_def.x, rb.s_def.y, rb.s_def.z, s_w]);
        }
    }

    // Fallback jaw/chin pose ONLY for generic peds without FaceEngine `FacialTranslation` DOFs.
    // For Mandy & hero peds, `hook_expr_process_all` (`0x14011B580`) drives Rockstar's native
    // `FaceEngine` expressions (`FacialTranslation` -> lips, jaw, teeth, tongue, AND GPU MorphShapes)
    // directly so bones and morph blendshapes stay 100% synchronized.
    let actor_giving_oral = (actor_idx == 1 && st.oral_role.female_gives_oral())
        || (actor_idx == 0 && st.oral_role.male_gives_oral());
    if actor_giving_oral && EXPR_DOF_MATCHES[actor_idx].load(Ordering::Relaxed) == 0 {
        let mouth_open = st.prev_oral_mouth_open + (st.oral_mouth_open - st.prev_oral_mouth_open) * smoothstep(blend);
        let mouth_open = expression.map_or(mouth_open, |layer| layer.fallback(mouth_open));
        if mouth_open > 0.005 {
            unsafe {
                apply_oral_mouth_pose(
                    actor,
                    mouth_open,
                    actor_idx == 0 && st.oral_role.male_gives_oral(),
                    st.time_secs,
                    pose_buf,
                    remap_base,
                    total_bones,
                    active_slots,
                );
            }
        }
    }

    // Apply male erection pose directly onto attached drawable `MH_C_PenisBase..Tip` part bones:
    // right after `0x144DA5740` fills `[pose_buf + slot*0x30]` with `bodygenitalsgen_mr1`'s fresh
    // bind pose, rotate each shaft bone around sagittal `+Z` and apply length/girth scale.
    if from_fresh_pose && actor_idx == 0 && ERECT_ENABLED.load(Ordering::Relaxed) && !actor.penis_bones.is_empty() {
        let z_axis = Vec3::new(0.0, 0.0, 1.0);
        for pb in &actor.penis_bones {
            if pb.bone_idx < 0 || pb.bone_idx >= total_bones {
                continue;
            }
            let slot = unsafe { rd::<i16>(remap_base + (pb.bone_idx as usize) * 2) }.unwrap_or(-1);
            if slot < 0 || (slot as i32) >= active_slots {
                continue;
            }
            let dst = pose_buf + (slot as usize) * 0x30;
            let q_cur_raw = unsafe { rd::<[f32; 4]>(dst) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let s_cur_raw = unsafe { rd::<[f32; 4]>(dst + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
            let q_cur = Quat::new(q_cur_raw[0], q_cur_raw[1], q_cur_raw[2], q_cur_raw[3]).normalize();
            let total_bend = (st.stage_penis_bend_deg + st.penis_bend_deg).clamp(-45.0, 55.0);
            let deg = pb.lift_deg + if pb.takes_bend { total_bend } else { 0.0 };
            let q_erect = q_cur.mul(Quat::from_axis_angle(z_axis, deg.to_radians())).normalize();
            unsafe {
                std::ptr::write_unaligned(dst as *mut [f32; 4], [q_erect.x, q_erect.y, q_erect.z, q_erect.w]);
                std::ptr::write_unaligned(
                    (dst + 0x20) as *mut [f32; 4],
                    [
                        s_cur_raw[0] * pb.scale[0],
                        s_cur_raw[1] * pb.scale[1],
                        s_cur_raw[2] * pb.scale[2],
                        0.0,
                    ],
                );
            }
        }
    }

    let split = unsafe { rd::<i32>(skel + 0x1D0) }?.clamp(0, total_bones);
    // Provisional FK only: contact targets need the animated joint positions.
    // No muscle, scapula or roll output is generated until IK has finished.
    unsafe { rebuild_object_matrices_range(skel, 0, split) };
    let mut digits = DigitFrame {
        contacts: [FingerContact::default(); 2],
        cursor: (f0, f1, alpha),
        previous: st.prev_cursor,
        blend,
    };
    unsafe {
        solve_contacts(st, actor_idx, actor, world_pos, world_yaw, &mut digits.contacts);
        apply_limb_helpers(actor, &clavicle_sources, pose_buf, remap_base, total_bones, active_slots, digits);
        Some(rebuild_object_matrices_range(skel, 0, split))
    }
}

/// Fallback `part0` jaw/chin/tongue pose used ONLY if a generic NPC has no FaceEngine expression DOFs.
unsafe fn apply_oral_mouth_pose(
    actor: &ActorPoseSlot,
    open: f32,
    is_male_oral: bool,
    anim_t: f32,
    pose_buf: usize,
    remap_base: usize,
    total_bones: i32,
    active_slots: i32,
) {
    let rig = &actor.oral_rig;
    let w = open.clamp(0.0, 1.5);

    let slot_of = |bone_idx: i32| -> Option<usize> {
        if bone_idx < 0 || bone_idx >= total_bones {
            return None;
        }
        let s = unsafe { rd::<i16>(remap_base + (bone_idx as usize) * 2) }.unwrap_or(-1);
        if s >= 0 && (s as i32) < active_slots { Some(s as usize) } else { None }
    };

    // 1) Primary jaw hinge: `FB_Jaw` (`0x067C_5ECA`). Verified from `packs.rpf @ 0x45417010`.
    if let Some(jaw) = rig.fb_jaw {
        if let Some(slot) = slot_of(jaw.bone_idx) {
            let dst = pose_buf + slot * 0x30;
            let q_open = jaw.q_def.mul(Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), (28.0 * w).to_radians())).normalize();
            let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
            unsafe {
                std::ptr::write_unaligned(dst as *mut [f32; 4], [q_open.x, q_open.y, q_open.z, q_open.w]);
                std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [jaw.t_def.x, jaw.t_def.y, jaw.t_def.z, t_w]);
            }
        }
    }

    // 2) `BM_Chin` drop.
    if let Some(chin) = rig.bm_chin {
        if let Some(slot) = slot_of(chin.bone_idx) {
            let dst = pose_buf + slot * 0x30;
            let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
            let t_new = chin.t_def.add(Vec3::new(-0.026 * w, -0.008 * w, 0.0));
            unsafe {
                std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t_new.x, t_new.y, t_new.z, t_w]);
            }
        }
    }

    // 3) Subtle sucked-in cheek contour (`BM_L/R_Cheek`).
    for (cheek_opt, z_sign) in [(rig.bm_l_cheek, -1.0f32), (rig.bm_r_cheek, 1.0f32)] {
        if let Some(ch) = cheek_opt {
            if let Some(slot) = slot_of(ch.bone_idx) {
                let dst = pose_buf + slot * 0x30;
                let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
                let t_new = ch.t_def.add(Vec3::new(-0.004 * w, 0.004 * w, z_sign * 0.006 * w));
                unsafe {
                    std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t_new.x, t_new.y, t_new.z, t_w]);
                }
            }
        }
    }

    // 4) Position tongue (`FB_Tongue01..03`): relax downward during female-to-male oral,
    //    or pulse rhythmically forward (+Y) during male-to-female cunnilingus / facesitting.
    let lick_fwd = if is_male_oral {
        (0.004 + 0.007 * (0.5 + 0.5 * (anim_t * 7.5).sin())) * w
    } else {
        0.0
    };
    for tg in &rig.tongues {
        if let Some(slot) = slot_of(tg.bone_idx) {
            let dst = pose_buf + slot * 0x30;
            let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
            let t_new = tg.t_def.add(Vec3::new(-0.004 * w, lick_fwd, 0.0));
            unsafe {
                std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [t_new.x, t_new.y, t_new.z, t_w]);
            }
        }
    }
}

/// Detour of `crExpressions::ProcessAll(exprs, frame_proxy, ctx, scratch, mode_tag, extra)` (`0x14011B580`).
/// Lock-free hot path: injects verified `FaceEngine` `FacialTranslation` (`0x364D_3BDB`) DOFs into
/// BOTH Jason's (`ACTOR_SKEL[0]`) and Mandy's (`ACTOR_SKEL[1]`) live `crFrame` (`[frame_proxy + 0x20]`),
/// then lets Rockstar's native `FaceEngine` evaluate all eyelids, brows, lips, cheeks, jaw, teeth,
/// tongue, wrinkles, and GPU `MorphShape` blendshapes automatically.
pub extern "system" fn hook_expr_process_all(
    exprs: usize,
    frame_proxy: usize,
    ctx: usize,
    scratch: usize,
    mode_tag: u32,
    extra: usize,
) -> usize {
    if ACTIVE.load(Ordering::Acquire) && is_valid_ptr(frame_proxy) {
        let skel = unsafe { rd::<usize>(frame_proxy + 0x08) }.unwrap_or(0);
        if skel != 0 {
            let a0 = ACTOR_SKEL[0].load(Ordering::Relaxed);
            let a1 = ACTOR_SKEL[1].load(Ordering::Relaxed);
            if skel == a0 {
                let now = crate::now_ms();
                let hits = unsafe { crate::face::inject_actor_facial_dofs(frame_proxy, 0, now) };
                if hits > 0 {
                    EXPR_DOF_MATCHES[0].fetch_add(hits as u64, Ordering::Relaxed);
                }
            } else if skel == a1 {
                let now = crate::now_ms();
                let hits = unsafe { crate::face::inject_actor_facial_dofs(frame_proxy, 1, now) };
                EXPR_HITS.fetch_add(1, Ordering::Relaxed);
                if hits > 0 {
                    EXPR_DOF_MATCHES[1].fetch_add(hits as u64, Ordering::Relaxed);
                }
            }
        }
    }

    let orig_addr = ORIG_EXPR_PROCESS_ALL.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize, usize, usize, usize, u32, usize) -> usize =
            unsafe { std::mem::transmute(orig_addr) };
        orig(exprs, frame_proxy, ctx, scratch, mode_tag, extra)
    } else {
        0
    }
}

/// Drives forearm/wrist twist roll bones (`RB_L/R_Wrist03..01`, `MH_L/R_Wrist`), syncs toe/ankle
/// mesh helpers (`BM_L/R_Toe`, `BM_L/R_AnkleCounter`), drives `SKEL_L/R_Scapula` and
/// `RB_L/R_Shoulder01..03` per their resolved parent branch, and resets stale vanilla footwear/
/// heel/hand/limb helper bones to clean bind pose right before `rebuild_object_matrices_exact`.
unsafe fn apply_limb_helpers(
    actor: &ActorPoseSlot,
    clavicle_sources: &[Option<(i32, Quat)>; 2],
    pose_buf: usize,
    remap_base: usize,
    total_bones: i32,
    active_slots: i32,
    digits: DigitFrame,
) {
    let write_local = |def: BreastBoneDef, q: Quat| {
        if def.bone_idx < 0 || def.bone_idx >= total_bones {
            return;
        }
        let slot = unsafe { rd::<i16>(remap_base + (def.bone_idx as usize) * 2) }.unwrap_or(-1);
        if slot < 0 || (slot as i32) >= active_slots {
            return;
        }
        let dst = pose_buf + (slot as usize) * 0x30;
        let t_w = unsafe { rd::<f32>(dst + 0x1C) }.unwrap_or(0.0);
        let s_w = unsafe { rd::<f32>(dst + 0x2C) }.unwrap_or(0.0);
        unsafe {
            std::ptr::write_unaligned(dst as *mut [f32; 4], [q.x, q.y, q.z, q.w]);
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [def.t_def.x, def.t_def.y, def.t_def.z, t_w]);
            std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [def.s_def.x, def.s_def.y, def.s_def.z, s_w]);
        }
    };

    let read_local_q = |bone_idx: i32| -> Option<Quat> {
        if bone_idx < 0 || bone_idx >= total_bones {
            return None;
        }
        let slot = unsafe { rd::<i16>(remap_base + (bone_idx as usize) * 2) }.unwrap_or(-1);
        if slot < 0 || (slot as i32) >= active_slots {
            return None;
        }
        let raw = unsafe { rd::<[f32; 4]>(pose_buf + (slot as usize) * 0x30)? };
        unit_quat(Quat::new(raw[0], raw[1], raw[2], raw[3]))
    };

    let tracked = |i| actor.resolved.iter().any(|b| b.bone_idx == i);
    // 1) Reset stale vanilla footwear/heel/phone/idle helper bones to clean bind pose.
    for &def in &actor.limb_helpers.reset_helpers {
        if !tracked(def.bone_idx) {
            write_local(def, def.q_def);
        }
    }

    // 2) Distribute SKEL_L/R_Hand forearm pronation/supination twist across RB_*_Wrist03..01 & MH_*_Wrist.
    let axis_x = Vec3::new(1.0, 0.0, 0.0);
    for w_opt in &actor.limb_helpers.wrists {
        let Some(w) = w_opt else { continue };
        let Some(q_hand) = read_local_q(w.hand_idx) else { continue };
        let dq = w.hand_q_def.conj().mul(q_hand).normalize();
        let twist = extract_twist_x_rad(dq);
        if let Some(b) = w.wrist03 {
            write_local(b, b.q_def.mul(Quat::from_axis_angle(axis_x, twist * 0.25)).normalize());
        }
        if let Some(b) = w.wrist02 {
            write_local(b, b.q_def.mul(Quat::from_axis_angle(axis_x, twist * 0.50)).normalize());
        }
        if let Some(b) = w.wrist01 {
            write_local(b, b.q_def.mul(Quat::from_axis_angle(axis_x, twist * 0.75)).normalize());
        }
        if let Some(b) = w.mh_wrist {
            write_local(b, b.q_def.mul(Quat::IDENTITY.slerp(dq, 0.50)).normalize());
        }
    }

    // Use the final IK contacts and ankle, before the existing Toe0 mesh sync.
    apply_digits(actor, digits, read_local_q, write_local);

    // 3) Sync sibling BM_L/R_Toe with SKEL_L/R_Toe0 and blend BM_L/R_AnkleCounter with SKEL_L/R_Foot.
    for f_opt in &actor.limb_helpers.feet {
        let Some(f) = f_opt else { continue };
        if let (Some(bm_toe), Some(q_toe0)) = (f.bm_toe, read_local_q(f.toe0_idx)) {
            let dq_toe = f.toe0_q_def.conj().mul(q_toe0).normalize();
            write_local(bm_toe, bm_toe.q_def.mul(dq_toe).normalize());
        }
        if let (Some(ankle_c), Some(q_foot)) = (f.ankle_counter, read_local_q(f.foot_idx)) {
            let dq_foot = f.foot_q_def.conj().mul(q_foot).normalize();
            write_local(ankle_c, ankle_c.q_def.mul(Quat::IDENTITY.slerp(dq_foot, 0.50)).normalize());
        }
    }

    // Independent Spine6 roots receive the calibrated correction. Branches
    // under the clavicle inherit it, retaining any authored scapula motion.
    for side_idx in 0..2 {
        // Compare with the authored clavicle, not bind: the scapula may
        // already contain the clip's shoulder movement.
        let clavicle_delta = clavicle_sources[side_idx]
            .and_then(|(i, authored)| unit_quat(read_local_q(i)?.mul(authored.conj())))
            .unwrap_or(Quat::IDENTITY);
        if let Some(scap) = actor.limb_helpers.scapulae[side_idx].as_ref() {
            if let Some(bridge) = scap.bridge {
                write_local(bridge, bridge.q_def);
            }
            let d_local = scapula_local_delta(scap.mode, scap.q_parent_rel_spine6, clavicle_delta);
            let source = if tracked(scap.def.bone_idx) {
                read_local_q(scap.def.bone_idx).unwrap_or(scap.def.q_def)
            } else { scap.def.q_def };
            write_local(scap.def, d_local.mul(source).normalize());
        }
        if let Some(chain) = actor.limb_helpers.shoulders[side_idx].as_ref() {
            for helper in &chain.helpers {
                let d_local =
                    shoulder_local_delta(helper.mode, helper.q_parent_rel_spine6, clavicle_delta);
                if !actor.limb_helpers.rolls.iter().any(|l| l.bone.bone_idx == helper.def.bone_idx) {
                    write_local(helper.def, d_local.mul(helper.def.q_def).normalize());
                }
            }
        }
    }
    // Segment-linked helpers override the generic shoulder reset only
    // when the runtime hierarchy proves that they follow the arm.
    drive_final_rolls(&actor.limb_helpers.rolls, read_local_q, write_local);
}

fn drive_final_rolls(links: &[RollLink], read: impl Fn(i32) -> Option<Quat>,
    write: impl Fn(BreastBoneDef, Quat)) {
    for link in links {
        let q = read(link.driver.bone_idx).and_then(|q| link.local(q));
        write(link.bone, q.unwrap_or(link.bone.q_def));
    }
}

/// Real-time 3D coupled spring-damper breast physics for actor 1 (`SEC_L/R_Full_Breast` + `SEC_L/R_Mid_Breast`).
/// Runs immediately after `rebuild_object_matrices_exact` so it reads live posed `obj[BM_L/R_Breast]`
/// orientation/position, integrates inertial thrust acceleration + posture gravity delta once per frame,
/// and updates both local `pose_buf` and `obj_base` for the 4 `SEC_*_Breast` bones.
unsafe fn apply_breast_physics(skel: usize, st: &mut DriverState) {
    if !BREAST_PHYSICS_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let breast_rig = match st.actors[1].as_ref() {
        Some(a) if a.skel == skel => a.breast_rig,
        _ => return,
    };
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return;
    }

    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let dt = st.last_dt_secs.clamp(0.004, 0.05);
    let sim_frame = st.sim_frame;

    // Slight natural L/R frequency asymmetry so both breasts don't move identically in lockstep.
    let params = [(14.5f32, 0.23f32, 18.5f32, 0.20f32), (15.3f32, 0.22f32, 19.2f32, 0.19f32)];
    let axis_x = Vec3::new(1.0, 0.0, 0.0);
    let axis_z = Vec3::new(0.0, 0.0, 1.0);
    let world_g = Vec3::new(0.0, 0.0, -9.81);
    let rest_g_local = Vec3::new(-9.81, 0.0, 0.0);

    for side_idx in 0..2 {
        let Some(rig) = breast_rig[side_idx] else { continue };
        if rig.bm_idx < 0
            || rig.bm_idx >= total_bones
            || rig.full.bone_idx < 0
            || rig.full.bone_idx >= total_bones
            || rig.mid.bone_idx < 0
            || rig.mid.bone_idx >= total_bones
        {
            continue;
        }
        let bm_slot = unsafe { rd::<i16>(remap_base + (rig.bm_idx as usize) * 2) }.unwrap_or(-1);
        let full_slot = unsafe { rd::<i16>(remap_base + (rig.full.bone_idx as usize) * 2) }.unwrap_or(-1);
        let mid_slot = unsafe { rd::<i16>(remap_base + (rig.mid.bone_idx as usize) * 2) }.unwrap_or(-1);
        if bm_slot < 0
            || full_slot < 0
            || mid_slot < 0
            || (bm_slot as i32) >= active_slots
            || (full_slot as i32) >= active_slots
            || (mid_slot as i32) >= active_slots
        {
            continue;
        }

        let bm_ptr = obj_base + (bm_slot as usize) * 0x30;
        let bq_r = unsafe { rd::<[f32; 4]>(bm_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let bt_r = unsafe { rd::<[f32; 4]>(bm_ptr + 0x10) }.unwrap_or([0.0; 4]);
        let bs_r = unsafe { rd::<[f32; 4]>(bm_ptr + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
        let q_bm = Quat::new(bq_r[0], bq_r[1], bq_r[2], bq_r[3]).normalize();
        let t_bm = Vec3::new(bt_r[0], bt_r[1], bt_r[2]);
        let s_bm = Vec3::new(bs_r[0], bs_r[1], bs_r[2]);
        if !t_bm.x.is_finite() || !t_bm.y.is_finite() || !t_bm.z.is_finite() {
            continue;
        }

        let spring = &mut st.breast_phys.sides[side_idx];
        if !spring.initialized {
            spring.initialized = true;
            spring.last_sim_frame = sim_frame;
            spring.prev_pos = t_bm;
            spring.prev_vel = Vec3::ZERO;
            spring.acc_filt = Vec3::ZERO;
        } else if spring.last_sim_frame != sim_frame {
            spring.last_sim_frame = sim_frame;
            let dp = t_bm.sub(spring.prev_pos);
            spring.prev_pos = t_bm;
            if dp.len_sq() > 0.09 {
                // Stage switch or teleport — zero transient velocity spike cleanly.
                spring.prev_vel = Vec3::ZERO;
                spring.acc_filt = spring.acc_filt.scale(0.3);
            } else {
                let raw_vel = dp.scale(1.0 / dt);
                let mut raw_acc = raw_vel.sub(spring.prev_vel).scale(1.0 / dt);
                let acc_mag = raw_acc.len_sq().sqrt();
                if acc_mag > 42.0 {
                    raw_acc = raw_acc.scale(42.0 / acc_mag);
                }
                spring.prev_vel = raw_vel;
                spring.acc_filt = spring.acc_filt.lerp(raw_acc, 0.55);
            }

            let q_bm_inv = q_bm.conj();
            let a_inert_local = q_bm_inv.rotate_vec(spring.acc_filt.scale(-1.0));
            let dg_local = q_bm_inv.rotate_vec(world_g).sub(rest_g_local);
            let drive_local = a_inert_local.scale(1.65).add(dg_local.scale(0.18));
            let (wf, zf, wm, zm) = params[side_idx];
            spring.step(drive_local, dt, wf, zf, wm, zm);
        }

        let df = spring.full_x;
        let dm = spring.mid_x;

        // Verified right-handed `SEC_*_Breast` axes: +X = UP, +Y = OUTWARD (nipple), +Z = LATERAL.
        // Bounce UP (+dx) rotates around -Z; lateral sway (+dz) rotates around +X.
        let write_bone = |def: BreastBoneDef,
                          slot: usize,
                          d: Vec3,
                          rot_z_gain: f32,
                          rot_x_gain: f32,
                          max_rot_z: f32,
                          max_rot_x: f32,
                          t_gain: f32,
                          pq: Quat,
                          pt: Vec3,
                          ps: Vec3|
         -> (Quat, Vec3, Vec3) {
            let pitch_z = (-d.x * rot_z_gain).clamp(-max_rot_z, max_rot_z);
            let yaw_x = (d.z * rot_x_gain).clamp(-max_rot_x, max_rot_x);
            let q_delta = Quat::from_axis_angle(axis_z, pitch_z)
                .mul(Quat::from_axis_angle(axis_x, yaw_x))
                .normalize();
            let lq = def.q_def.mul(q_delta).normalize();
            let lt = def.t_def.add(Vec3::new(d.x * t_gain, d.y * t_gain, d.z * (t_gain * 0.85)));
            let ls = def.s_def;

            let local_ptr = pose_buf + slot * 0x30;
            let t_w = unsafe { rd::<f32>(local_ptr + 0x1C) }.unwrap_or(0.0);
            let s_w = unsafe { rd::<f32>(local_ptr + 0x2C) }.unwrap_or(0.0);
            unsafe {
                std::ptr::write_unaligned(local_ptr as *mut [f32; 4], [lq.x, lq.y, lq.z, lq.w]);
                std::ptr::write_unaligned((local_ptr + 0x10) as *mut [f32; 4], [lt.x, lt.y, lt.z, t_w]);
                std::ptr::write_unaligned((local_ptr + 0x20) as *mut [f32; 4], [ls.x, ls.y, ls.z, s_w]);
            }

            let oq = pq.mul(lq).normalize();
            let scaled_lt = Vec3::new(ps.x * lt.x, ps.y * lt.y, ps.z * lt.z);
            let ot = pt.add(pq.rotate_vec(scaled_lt));
            let os = Vec3::new(ps.x * ls.x, ps.y * ls.y, ps.z * ls.z);
            let dst = obj_base + slot * 0x30;
            unsafe {
                std::ptr::write_unaligned(dst as *mut [f32; 4], [oq.x, oq.y, oq.z, oq.w]);
                std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [ot.x, ot.y, ot.z, 0.0]);
                std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [os.x, os.y, os.z, 0.0]);
            }
            (oq, ot, os)
        };

        let (fq, ft, fs) = write_bone(
            rig.full,
            full_slot as usize,
            df,
            16.0,
            14.0,
            0.34, // ~19.5 deg max pitch
            0.28, // ~16.0 deg max sway
            0.45,
            q_bm,
            t_bm,
            s_bm,
        );
        let _ = write_bone(
            rig.mid,
            mid_slot as usize,
            dm,
            14.0,
            12.0,
            0.24, // ~13.8 deg max secondary ripple
            0.20,
            0.35,
            fq,
            ft,
            fs,
        );
    }
}

/// Real-time 3D spring-damper booty jiggle physics for actor 1 (`MH_L_Butt`, `MH_R_Butt`, plus
/// sympathetic `BM_pelvisRear`). Driven by live posed `obj[BM_L/R_Butt]` pelvic thrust acceleration
/// and posture gravity delta (`+X` = DOWN, `+Y` = FORWARD so `-Y` = backward cheek, `+Z` = RIGHT).
unsafe fn apply_butt_physics(skel: usize, st: &mut DriverState) {
    if !BUTT_PHYSICS_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let butt_rig = match st.actors[1].as_ref() {
        Some(a) if a.skel == skel => a.butt_rig,
        _ => return,
    };
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return;
    }

    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let dt = st.last_dt_secs.clamp(0.004, 0.05);
    let sim_frame = st.sim_frame;

    // Slight natural L/R asymmetry (~2.1-2.2 Hz resonant bounce for glutes).
    let params = [(13.4f32, 0.24f32), (14.1f32, 0.23f32)];
    let axis_x = Vec3::new(1.0, 0.0, 0.0);
    let axis_z = Vec3::new(0.0, 0.0, 1.0);
    let world_g = Vec3::new(0.0, 0.0, -9.81);
    // In `BM_L/R_Butt` standing bind pose, local `+X` points DOWN (`-Z_world`), so bind gravity is `(+9.81, 0, 0)`.
    let rest_g_local = Vec3::new(9.81, 0.0, 0.0);
    let mut avg_disp = Vec3::ZERO;
    let mut active_sides = 0.0f32;

    for side_idx in 0..2 {
        let Some(rig) = butt_rig.sides[side_idx] else { continue };
        if rig.bm_idx < 0 || rig.bm_idx >= total_bones || rig.mh.bone_idx < 0 || rig.mh.bone_idx >= total_bones {
            continue;
        }
        let bm_slot = unsafe { rd::<i16>(remap_base + (rig.bm_idx as usize) * 2) }.unwrap_or(-1);
        let mh_slot = unsafe { rd::<i16>(remap_base + (rig.mh.bone_idx as usize) * 2) }.unwrap_or(-1);
        if bm_slot < 0 || mh_slot < 0 || (bm_slot as i32) >= active_slots || (mh_slot as i32) >= active_slots {
            continue;
        }

        let bm_ptr = obj_base + (bm_slot as usize) * 0x30;
        let bq_r = unsafe { rd::<[f32; 4]>(bm_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let bt_r = unsafe { rd::<[f32; 4]>(bm_ptr + 0x10) }.unwrap_or([0.0; 4]);
        let bs_r = unsafe { rd::<[f32; 4]>(bm_ptr + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
        let q_bm = Quat::new(bq_r[0], bq_r[1], bq_r[2], bq_r[3]).normalize();
        let t_bm = Vec3::new(bt_r[0], bt_r[1], bt_r[2]);
        let s_bm = Vec3::new(bs_r[0], bs_r[1], bs_r[2]);
        if !t_bm.x.is_finite() || !t_bm.y.is_finite() || !t_bm.z.is_finite() {
            continue;
        }

        let spring = &mut st.butt_phys.sides[side_idx];
        if !spring.initialized {
            spring.initialized = true;
            spring.last_sim_frame = sim_frame;
            spring.prev_pos = t_bm;
            spring.prev_vel = Vec3::ZERO;
            spring.acc_filt = Vec3::ZERO;
        } else if spring.last_sim_frame != sim_frame {
            spring.last_sim_frame = sim_frame;
            let dp = t_bm.sub(spring.prev_pos);
            spring.prev_pos = t_bm;
            if dp.len_sq() > 0.09 {
                spring.prev_vel = Vec3::ZERO;
                spring.acc_filt = spring.acc_filt.scale(0.3);
            } else {
                let raw_vel = dp.scale(1.0 / dt);
                let mut raw_acc = raw_vel.sub(spring.prev_vel).scale(1.0 / dt);
                let acc_mag = raw_acc.len_sq().sqrt();
                if acc_mag > 45.0 {
                    raw_acc = raw_acc.scale(45.0 / acc_mag);
                }
                spring.prev_vel = raw_vel;
                spring.acc_filt = spring.acc_filt.lerp(raw_acc, 0.58);
            }

            let q_bm_inv = q_bm.conj();
            let a_inert_local = q_bm_inv.rotate_vec(spring.acc_filt.scale(-1.0));
            let dg_local = q_bm_inv.rotate_vec(world_g).sub(rest_g_local);
            // Add subtle outward lateral spread on forward/backward thrust slap (`a_inert_local.y`).
            let spread_sign = if side_idx == 0 { -1.0f32 } else { 1.0f32 }; // Left cheek = -Z, Right cheek = +Z
            let slap_spread = spread_sign * a_inert_local.y * 0.28;
            let drive_local = Vec3::new(
                a_inert_local.x * 1.85 + dg_local.x * 0.16,
                a_inert_local.y * 1.85 + dg_local.y * 0.16,
                a_inert_local.z * 1.70 + dg_local.z * 0.14 + slap_spread,
            );
            let (w, z) = params[side_idx];
            spring.step(drive_local, dt, w, z);
        }

        let d = spring.x;
        avg_disp = avg_disp.add(d);
        active_sides += 1.0;

        // Verified right-handed `MH_L/R_Butt` axes: +X = DOWN, -Y = BACKWARD cheek, +Z = RIGHT.
        // Moving backward cheek DOWN (+dx) rotates around +Z; moving RIGHT (+dz) rotates around -X.
        let pitch_z = (d.x * 12.0).clamp(-0.24, 0.24);
        let yaw_x = (-d.z * 10.0).clamp(-0.20, 0.20);
        let q_delta = Quat::from_axis_angle(axis_z, pitch_z)
            .mul(Quat::from_axis_angle(axis_x, yaw_x))
            .normalize();
        let lq = rig.mh.q_def.mul(q_delta).normalize();
        let lt = rig.mh.t_def.add(Vec3::new(d.x * 0.65, d.y * 0.70, d.z * 0.55));
        let ls = rig.mh.s_def;

        let local_ptr = pose_buf + (mh_slot as usize) * 0x30;
        let t_w = unsafe { rd::<f32>(local_ptr + 0x1C) }.unwrap_or(0.0);
        let s_w = unsafe { rd::<f32>(local_ptr + 0x2C) }.unwrap_or(0.0);
        unsafe {
            std::ptr::write_unaligned(local_ptr as *mut [f32; 4], [lq.x, lq.y, lq.z, lq.w]);
            std::ptr::write_unaligned((local_ptr + 0x10) as *mut [f32; 4], [lt.x, lt.y, lt.z, t_w]);
            std::ptr::write_unaligned((local_ptr + 0x20) as *mut [f32; 4], [ls.x, ls.y, ls.z, s_w]);
        }

        let oq = q_bm.mul(lq).normalize();
        let scaled_lt = Vec3::new(s_bm.x * lt.x, s_bm.y * lt.y, s_bm.z * lt.z);
        let ot = t_bm.add(q_bm.rotate_vec(scaled_lt));
        let os = Vec3::new(s_bm.x * ls.x, s_bm.y * ls.y, s_bm.z * ls.z);
        let dst = obj_base + (mh_slot as usize) * 0x30;
        unsafe {
            std::ptr::write_unaligned(dst as *mut [f32; 4], [oq.x, oq.y, oq.z, oq.w]);
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [ot.x, ot.y, ot.z, 0.0]);
            std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [os.x, os.y, os.z, 0.0]);
        }
    }

    // Subtle sympathetic follow-through on `BM_pelvisRear` so the upper glute crest blends smoothly.
    if active_sides > 0.0 && butt_rig.pelvis_idx >= 0 && butt_rig.pelvis_idx < total_bones {
        if let Some(rear) = butt_rig.rear {
            let p_slot = unsafe { rd::<i16>(remap_base + (butt_rig.pelvis_idx as usize) * 2) }.unwrap_or(-1);
            let r_slot = unsafe { rd::<i16>(remap_base + (rear.bone_idx as usize) * 2) }.unwrap_or(-1);
            if p_slot >= 0 && r_slot >= 0 && (p_slot as i32) < active_slots && (r_slot as i32) < active_slots {
                let p_ptr = obj_base + (p_slot as usize) * 0x30;
                let pq_r = unsafe { rd::<[f32; 4]>(p_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let pt_r = unsafe { rd::<[f32; 4]>(p_ptr + 0x10) }.unwrap_or([0.0; 4]);
                let ps_r = unsafe { rd::<[f32; 4]>(p_ptr + 0x20) }.unwrap_or([1.0, 1.0, 1.0, 0.0]);
                let pq = Quat::new(pq_r[0], pq_r[1], pq_r[2], pq_r[3]).normalize();
                let pt = Vec3::new(pt_r[0], pt_r[1], pt_r[2]);
                let ps = Vec3::new(ps_r[0], ps_r[1], ps_r[2]);

                let d = avg_disp.scale(0.35 / active_sides);
                let lq = rear.q_def.mul(Quat::from_axis_angle(axis_z, (d.x * 6.0).clamp(-0.10, 0.10))).normalize();
                let lt = rear.t_def.add(Vec3::new(d.x * 0.45, d.y * 0.45, d.z * 0.35));
                let ls = rear.s_def;
                let local_ptr = pose_buf + (r_slot as usize) * 0x30;
                let t_w = unsafe { rd::<f32>(local_ptr + 0x1C) }.unwrap_or(0.0);
                let s_w = unsafe { rd::<f32>(local_ptr + 0x2C) }.unwrap_or(0.0);
                unsafe {
                    std::ptr::write_unaligned(local_ptr as *mut [f32; 4], [lq.x, lq.y, lq.z, lq.w]);
                    std::ptr::write_unaligned((local_ptr + 0x10) as *mut [f32; 4], [lt.x, lt.y, lt.z, t_w]);
                    std::ptr::write_unaligned((local_ptr + 0x20) as *mut [f32; 4], [ls.x, ls.y, ls.z, s_w]);
                }
                let oq = pq.mul(lq).normalize();
                let scaled_lt = Vec3::new(ps.x * lt.x, ps.y * lt.y, ps.z * lt.z);
                let ot = pt.add(pq.rotate_vec(scaled_lt));
                let os = Vec3::new(ps.x * ls.x, ps.y * ls.y, ps.z * ls.z);
                let dst = obj_base + (r_slot as usize) * 0x30;
                unsafe {
                    std::ptr::write_unaligned(dst as *mut [f32; 4], [oq.x, oq.y, oq.z, oq.w]);
                    std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [ot.x, ot.y, ot.z, 0.0]);
                    std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [os.x, os.y, os.z, 0.0]);
                }
            }
        }
    }
}

/// Minimum-arc unit quaternion rotating `from` onto `to`, with rotation angle clamped
/// to `max_rad`, including a deterministic perpendicular axis for antiparallel vectors.
fn quat_from_to_clamped(from: Vec3, to: Vec3, max_rad: f32) -> Quat {
    let u = from.normalize();
    let v = to.normalize();
    let dot = (u.x * v.x + u.y * v.y + u.z * v.z).clamp(-1.0, 1.0);
    if dot > 0.999_999 {
        return Quat::IDENTITY;
    }
    let cross = u.cross(v);
    let clen = cross.len_sq().sqrt();
    let (axis, angle) = if clen < 1e-6 {
        if dot >= 0.0 {
            return Quat::IDENTITY;
        }
        let reference = if u.x.abs() < 0.9 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        (u.cross(reference).normalize(), dot.acos())
    } else {
        (cross.scale(1.0 / clen), dot.acos())
    };
    Quat::from_axis_angle(axis, angle.min(max_rad)).normalize()
}

/// Pré-oriente la base du solveur (`+X` = axe de la tige) vers `target` par rotation minimale,
/// interpolée depuis l'orientation squelette brute par `weight` (`0..=1`).
fn aim_base_quat(base_q: Quat, target: Vec3, weight: f32) -> Quat {
    let raw = base_q.normalize();
    let w = weight.clamp(0.0, 1.0);
    let target_len_sq = target.len_sq();
    if w <= 0.0 || !target_len_sq.is_finite() || target_len_sq <= 1e-12 {
        return raw;
    }
    let dir = target.scale(1.0 / target_len_sq.sqrt());
    let shaft = raw.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
    let delta = quat_from_to_clamped(shaft, dir, std::f32::consts::PI);
    let aimed = delta.mul(raw).normalize();
    raw.slerp(aimed, w).normalize()
}

/// Invalide la cible bouche (position et orientation) : plus aucun canal n'est publié.
fn clear_oral_mouth_target() {
    ORAL_MOUTH_TARGET_Q[0].store(0, Ordering::Relaxed);
    ORAL_MOUTH_TARGET_Q[1].store(0, Ordering::Relaxed);
    ORAL_MOUTH_TARGET_Q[2].store(0, Ordering::Relaxed);
    ORAL_MOUTH_TARGET_Q[3].store(1.0f32.to_bits(), Ordering::Relaxed);
    ORAL_MOUTH_TARGET_VALID.store(false, Ordering::Release);
}

/// Computes actor 1's (Mandy's) live world-space open-mouth center (`SKEL_Head` local `(-0.022, +0.088, 0.0)`)
/// right after `rebuild_object_matrices_exact` and publishes it lock-free so actor 0's penis shaft locks
/// straight into her mouth on every frame of the bobbing cycle.
unsafe fn publish_oral_mouth_target(skel: usize, st: &DriverState) {
    let Some(actor) = st.actors[1].as_ref() else { return };
    if actor.skel != skel {
        return;
    }
    let head_idx = ACTOR_HEAD_IDX[1].load(Ordering::Relaxed);
    if head_idx < 0 {
        return;
    }
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || head_idx >= total_bones || active_slots <= 0 {
        return;
    }
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let slot = unsafe { rd::<i16>(remap_base + (head_idx as usize) * 2) }.unwrap_or(-1);
    if slot < 0 || (slot as i32) >= active_slots {
        return;
    }
    let hp = obj_base + (slot as usize) * 0x30;
    let hq_r = unsafe { rd::<[f32; 4]>(hp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let ht_r = unsafe { rd::<[f32; 3]>(hp + 0x10) }.unwrap_or([0.0; 3]);
    let hq = Quat::new(hq_r[0], hq_r[1], hq_r[2], hq_r[3]).normalize();
    let ht = Vec3::new(ht_r[0], ht_r[1], ht_r[2]);
    // Exact open-mouth center between upper incisors (X=-0.0043) and open lower teeth (X~-0.044) at lips plane Y=+0.088.
    let mouth_obj = ht.add(hq.rotate_vec(Vec3::new(-0.022, 0.088, 0.0)));

    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let world_pos = st.anchor.add(interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw));
    let world_yaw = st.anchor_yaw + interp_yaw + actor.nudge_yaw;
    let mouth_w = world_pos.add(mouth_obj.rotate_z(world_yaw));
    // Orientation monde du canal bouche : `+X` du canal pointera vers `-Y` de la tête.
    let mouth_q_w = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), world_yaw).mul(hq).normalize();
    if mouth_w.x.is_finite()
        && mouth_w.y.is_finite()
        && mouth_w.z.is_finite()
        && mouth_q_w.x.is_finite()
        && mouth_q_w.y.is_finite()
        && mouth_q_w.z.is_finite()
        && mouth_q_w.w.is_finite()
    {
        if crate::oral_addon::active() {
            unsafe { crate::oral_addon::mouth(skel, actor.oral_rig.fb_jaw.map(|j| j.bone_idx), hq, ht, mouth_obj, mouth_w) };
        }
        ORAL_MOUTH_TARGET_W[0].store(mouth_w.x.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_W[1].store(mouth_w.y.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_W[2].store(mouth_w.z.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_Q[0].store(mouth_q_w.x.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_Q[1].store(mouth_q_w.y.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_Q[2].store(mouth_q_w.z.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_Q[3].store(mouth_q_w.w.to_bits(), Ordering::Relaxed);
        ORAL_MOUTH_TARGET_VALID.store(true, Ordering::Release);
    } else {
        // Cible non finie : seule cette invalidation explicite vide aussi le solveur.
        clear_oral_mouth_target();
        crate::oral_addon::chain_ik::reset();
    }
}

/// Locks Jason's erect penis chain (`MH_C_PenisBase..Tip`) onto Mandy's live world-space open-mouth
/// target every frame during oral stages (`0.0 mm` vertical/lateral error across the full bobbing cycle).
/// Runs immediately after `rebuild_object_matrices_exact(skel, 0)` so `obj[MH_C_PenisBase..Tip]` are fresh.
unsafe fn apply_oral_penis_lock(skel: usize, st: &DriverState) {
    if !ERECT_ENABLED.load(Ordering::Relaxed) || !ORAL_MOUTH_TARGET_VALID.load(Ordering::Acquire) {
        return;
    }
    let open = f32::from_bits(ORAL_MOUTH_OPEN_BITS.load(Ordering::Relaxed));
    let Some(actor) = st.actors[0].as_ref() else { return };
    if actor.skel != skel || actor.penis_bones.len() < 2 {
        return;
    }
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return;
    }
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;

    let slot_of = |bidx: i32| -> Option<usize> {
        if bidx < 0 || bidx >= total_bones {
            return None;
        }
        let s = unsafe { rd::<i16>(remap_base + (bidx as usize) * 2) }.unwrap_or(-1);
        if s >= 0 && (s as i32) < active_slots { Some(s as usize) } else { None }
    };

    let base_pb = actor.penis_bones[0];
    let tip_pb = *actor.penis_bones.last().unwrap();
    let (Some(base_slot), Some(tip_slot)) = (slot_of(base_pb.bone_idx), slot_of(tip_pb.bone_idx)) else {
        return;
    };

    let base_obj_ptr = obj_base + base_slot * 0x30;
    let tip_obj_ptr = obj_base + tip_slot * 0x30;
    let b_t_r = unsafe { rd::<[f32; 3]>(base_obj_ptr + 0x10) }.unwrap_or([0.0; 3]);
    let t_t_r = unsafe { rd::<[f32; 3]>(tip_obj_ptr + 0x10) }.unwrap_or([0.0; 3]);
    let base_obj = Vec3::new(b_t_r[0], b_t_r[1], b_t_r[2]);
    let tip_obj = Vec3::new(t_t_r[0], t_t_r[1], t_t_r[2]);
    let shaft_obj = tip_obj.sub(base_obj);
    if shaft_obj.len_sq() < 1e-4 {
        return;
    }

    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let world_pos0 = st.anchor.add(interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw));
    let world_yaw0 = st.anchor_yaw + interp_yaw + actor.nudge_yaw;

    let mouth_w = Vec3::new(
        f32::from_bits(ORAL_MOUTH_TARGET_W[0].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_W[1].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_MOUTH_TARGET_W[2].load(Ordering::Relaxed)),
    );
    let base_w = world_pos0.add(base_obj.rotate_z(world_yaw0));
    let target_w = mouth_w.sub(base_w);
    let dist_sq = target_w.len_sq();
    // Only lock when Mandy's mouth is within plausible oral proximity (4 cm .. 38 cm of base).
    if !(0.0016..=0.1444).contains(&dist_sq) {
        return;
    }

    let target_obj = target_w.rotate_z(-world_yaw0).normalize();
    let cur_dir_obj = shaft_obj.normalize();
    let w_blend = open.clamp(0.0, 1.0);
    let dq_obj = Quat::IDENTITY.slerp(
        quat_from_to_clamped(cur_dir_obj, target_obj, 28.0f32.to_radians()),
        w_blend,
    );

    // Resolve MH_C_PenisBase parent (`SKEL_Pelvis`) object rotation so we also keep local `pose_buf` in sync.
    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);
    let parent_idx = unsafe { get_bone_parent(base_pb.bone_idx, part0_count, part0_parents, extra_parents) };
    let (pq, pt, ps) = if let Some(pslot) = slot_of(parent_idx) {
        let pp = obj_base + pslot * 0x30;
        let q = unsafe { rd::<[f32; 4]>(pp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let t = unsafe { rd::<[f32; 3]>(pp + 0x10) }.unwrap_or([0.0; 3]);
        let s = unsafe { rd::<[f32; 3]>(pp + 0x20) }.unwrap_or([1.0; 3]);
        (Quat::new(q[0], q[1], q[2], q[3]).normalize(), Vec3::new(t[0], t[1], t[2]), Vec3::new(s[0], s[1], s[2]))
    } else {
        return;
    };

    // Apply `dq_obj` to `MH_C_PenisBase`'s local quaternion (`pq * lq_new = dq_obj * (pq * lq_old)`),
    // then propagate exact forward kinematics down the 6-bone `MH_C_PenisBase..Tip` chain.
    let base_loc_ptr = pose_buf + base_slot * 0x30;
    let blq_r = unsafe { rd::<[f32; 4]>(base_loc_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let blq_old = Quat::new(blq_r[0], blq_r[1], blq_r[2], blq_r[3]).normalize();
    let dq_parent = pq.conj().mul(dq_obj).mul(pq).normalize();
    let blq_new = dq_parent.mul(blq_old).normalize();
    unsafe {
        std::ptr::write_unaligned(base_loc_ptr as *mut [f32; 4], [blq_new.x, blq_new.y, blq_new.z, blq_new.w]);
    }

    let mut cur_pq = pq;
    let mut cur_pt = pt;
    let mut cur_ps = ps;
    for pb in &actor.penis_bones {
        let Some(sl) = slot_of(pb.bone_idx) else { break };
        let lp = pose_buf + sl * 0x30;
        let lq_r = unsafe { rd::<[f32; 4]>(lp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let lt_r = unsafe { rd::<[f32; 3]>(lp + 0x10) }.unwrap_or([0.0; 3]);
        let ls_r = unsafe { rd::<[f32; 3]>(lp + 0x20) }.unwrap_or([1.0; 3]);
        let lq = Quat::new(lq_r[0], lq_r[1], lq_r[2], lq_r[3]).normalize();
        let lt = Vec3::new(lt_r[0], lt_r[1], lt_r[2]);
        let ls = Vec3::new(ls_r[0], ls_r[1], ls_r[2]);

        let oq = cur_pq.mul(lq).normalize();
        let scaled_lt = Vec3::new(cur_ps.x * lt.x, cur_ps.y * lt.y, cur_ps.z * lt.z);
        let ot = cur_pt.add(cur_pq.rotate_vec(scaled_lt));
        let os = Vec3::new(cur_ps.x * ls.x, cur_ps.y * ls.y, cur_ps.z * ls.z);
        let dst = obj_base + sl * 0x30;
        unsafe {
            std::ptr::write_unaligned(dst as *mut [f32; 4], [oq.x, oq.y, oq.z, oq.w]);
            std::ptr::write_unaligned((dst + 0x10) as *mut [f32; 4], [ot.x, ot.y, ot.z, 0.0]);
            std::ptr::write_unaligned((dst + 0x20) as *mut [f32; 4], [os.x, os.y, os.z, 0.0]);
        }
        cur_pq = oq;
        cur_pt = ot;
        cur_ps = os;
    }

    let should_log = ORAL_LOCK_LOG_BUDGET
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |c| c.checked_sub(1))
        .is_ok();
    if should_log {
        let corr_deg = 2.0 * dq_obj.w.abs().min(1.0).acos().to_degrees();
        tracing::info!(
            "intimacy[oral_lock] locked shaft -> mouth (dist={:.3}m, corr={:.1}deg, open={:.2})",
            dist_sq.sqrt(),
            corr_deg,
            open
        );
    }
}

/// Computes actor 1's (female / Lucia's) live world-space vaginal entrance (`FR1_VAGINA_IN_PELVIS` in
/// `SKEL_Pelvis` local space, verified from `core_restofworld.rpf @ 0xb01010`) and publishes it lock-free
/// so actor 0's head gently tracks toward it during cunnilingus / facesitting / mutual 69.
unsafe fn publish_oral_vagina_target(skel: usize, st: &DriverState) {
    let open = f32::from_bits(ORAL_MOUTH_OPEN_BITS.load(Ordering::Relaxed));
    if open <= 0.005 {
        ORAL_VAGINA_TARGET_VALID.store(false, Ordering::Release);
        return;
    }
    let Some(actor) = st.actors[1].as_ref() else { return };
    if actor.skel != skel {
        return;
    }
    let pelvis_idx = ACTOR_PELVIS_IDX[1].load(Ordering::Relaxed);
    if pelvis_idx < 0 {
        return;
    }
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || pelvis_idx >= total_bones || active_slots <= 0 {
        return;
    }
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let slot = unsafe { rd::<i16>(remap_base + (pelvis_idx as usize) * 2) }.unwrap_or(-1);
    if slot < 0 || (slot as i32) >= active_slots {
        return;
    }
    let pp = obj_base + (slot as usize) * 0x30;
    let pq_r = unsafe { rd::<[f32; 4]>(pp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let pt_r = unsafe { rd::<[f32; 3]>(pp + 0x10) }.unwrap_or([0.0; 3]);
    let pq = Quat::new(pq_r[0], pq_r[1], pq_r[2], pq_r[3]).normalize();
    let pt = Vec3::new(pt_r[0], pt_r[1], pt_r[2]);
    let vag_obj = pt.add(pq.rotate_vec(FR1_VAGINA_IN_PELVIS));

    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let world_pos = st.anchor.add(interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw));
    let world_yaw = st.anchor_yaw + interp_yaw + actor.nudge_yaw;
    let vag_w = world_pos.add(vag_obj.rotate_z(world_yaw));
    if vag_w.x.is_finite() && vag_w.y.is_finite() && vag_w.z.is_finite() {
        ORAL_VAGINA_TARGET_W[0].store(vag_w.x.to_bits(), Ordering::Relaxed);
        ORAL_VAGINA_TARGET_W[1].store(vag_w.y.to_bits(), Ordering::Relaxed);
        ORAL_VAGINA_TARGET_W[2].store(vag_w.z.to_bits(), Ordering::Relaxed);
        ORAL_VAGINA_TARGET_VALID.store(true, Ordering::Release);
    }
}

/// Gently aims actor 0's (male partner's) `SKEL_Head` face (+Y) toward actor 1's live `FR1_VAGINA_IN_PELVIS`
/// target during `OralRole::MaleToFemale` / `Mutual69` stages (clamped to ±22 deg so neck anatomy stays
/// completely natural). Runs right before `part1+` rebuild so all facial/jaw/tongue/eye/hair bones follow
/// in lockstep with zero lag.
unsafe fn apply_male_oral_head_track(skel: usize, st: &DriverState, part0_split: i32) {
    if !ORAL_VAGINA_TARGET_VALID.load(Ordering::Acquire) {
        return;
    }
    let open = f32::from_bits(ORAL_MOUTH_OPEN_BITS.load(Ordering::Relaxed));
    if open <= 0.005 {
        return;
    }
    let Some(actor) = st.actors[0].as_ref() else { return };
    if actor.skel != skel {
        return;
    }
    let head_idx = ACTOR_HEAD_IDX[0].load(Ordering::Relaxed);
    if head_idx < 0 {
        return;
    }
    let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
        unsafe { rd::<usize>(skel) },
        unsafe { rd::<i32>(skel + 0x1D4) },
        unsafe { rd::<i32>(skel + 0x1D8) },
    ) else {
        return;
    };
    if !is_valid_ptr(pose_buf) || head_idx >= total_bones || active_slots <= 0 {
        return;
    }
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let slot_of = |bidx: i32| -> Option<usize> {
        if bidx < 0 || bidx >= total_bones {
            return None;
        }
        let s = unsafe { rd::<i16>(remap_base + (bidx as usize) * 2) }.unwrap_or(-1);
        if s >= 0 && (s as i32) < active_slots { Some(s as usize) } else { None }
    };
    let Some(head_slot) = slot_of(head_idx) else { return };

    let hp = obj_base + head_slot * 0x30;
    let hq_r = unsafe { rd::<[f32; 4]>(hp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let ht_r = unsafe { rd::<[f32; 3]>(hp + 0x10) }.unwrap_or([0.0; 3]);
    let hq = Quat::new(hq_r[0], hq_r[1], hq_r[2], hq_r[3]).normalize();
    let ht = Vec3::new(ht_r[0], ht_r[1], ht_r[2]);

    let sblend = smoothstep(st.blend);
    let interp_off = actor.prev_root_offset.lerp(actor.clip.root_offset, sblend);
    let interp_yaw = actor.prev_root_yaw + (actor.clip.root_yaw - actor.prev_root_yaw) * sblend;
    let world_pos0 = st.anchor.add(interp_off.add(actor.nudge_xyz).rotate_z(st.anchor_yaw));
    let world_yaw0 = st.anchor_yaw + interp_yaw + actor.nudge_yaw;

    let vag_w = Vec3::new(
        f32::from_bits(ORAL_VAGINA_TARGET_W[0].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_VAGINA_TARGET_W[1].load(Ordering::Relaxed)),
        f32::from_bits(ORAL_VAGINA_TARGET_W[2].load(Ordering::Relaxed)),
    );
    let head_w = world_pos0.add(ht.rotate_z(world_yaw0));
    let target_w = vag_w.sub(head_w);
    let dist_sq = target_w.len_sq();
    // Only engage when actor0's head is within plausible cunnilingus / facesitting proximity (5 cm .. 45 cm).
    if !(0.0025..=0.2025).contains(&dist_sq) {
        return;
    }

    let target_dir_obj = target_w.rotate_z(-world_yaw0).normalize();
    let cur_fwd_obj = hq.rotate_vec(Vec3::new(0.0, 1.0, 0.0)).normalize();
    let w_blend = (open.clamp(0.0, 1.0) * 0.85).clamp(0.0, 0.85);
    let dq_obj = Quat::IDENTITY.slerp(
        quat_from_to_clamped(cur_fwd_obj, target_dir_obj, 22.0f32.to_radians()),
        w_blend,
    );

    let part0_count = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let sd0 = unsafe { rd::<usize>(skel + 0x18) }.unwrap_or(0);
    let part0_parents = if is_valid_ptr(sd0) { unsafe { rd::<usize>(sd0 + 0x40) }.unwrap_or(0) } else { 0 };
    let extra_parents = unsafe { rd::<usize>(skel + 0x198) }.unwrap_or(0);
    let parent_idx = unsafe { get_bone_parent(head_idx, part0_count, part0_parents, extra_parents) };
    let Some(pslot) = slot_of(parent_idx) else { return };
    let pp = obj_base + pslot * 0x30;
    let pq_r = unsafe { rd::<[f32; 4]>(pp) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let pq = Quat::new(pq_r[0], pq_r[1], pq_r[2], pq_r[3]).normalize();

    let head_loc_ptr = pose_buf + head_slot * 0x30;
    let hlq_r = unsafe { rd::<[f32; 4]>(head_loc_ptr) }.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let hlq_old = Quat::new(hlq_r[0], hlq_r[1], hlq_r[2], hlq_r[3]).normalize();
    let dq_parent = pq.conj().mul(dq_obj).mul(pq).normalize();
    let hlq_new = dq_parent.mul(hlq_old).normalize();
    let oq_new = pq.mul(hlq_new).normalize();
    unsafe {
        std::ptr::write_unaligned(head_loc_ptr as *mut [f32; 4], [hlq_new.x, hlq_new.y, hlq_new.z, hlq_new.w]);
        std::ptr::write_unaligned(hp as *mut [f32; 4], [oq_new.x, oq_new.y, oq_new.z, oq_new.w]);
        if head_idx + 1 < part0_split {
            let _ = rebuild_object_matrices_range(skel, head_idx + 1, part0_split);
        }
    }

    let should_log = MALE_ORAL_TRACK_LOG_BUDGET
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |c| c.checked_sub(1))
        .is_ok();
    if should_log {
        let corr_deg = 2.0 * dq_obj.w.abs().min(1.0).acos().to_degrees();
        tracing::info!(
            "intimacy[male_oral] tracking actor0 head -> FR1_VAGINA_IN_PELVIS (dist={:.3}m, corr={:.1}deg, open={:.2})",
            dist_sq.sqrt(),
            corr_deg,
            open
        );
    }
}

/// Detour of `crSkeleton::PoseAndUpdateFused(crSkeleton*, crFrameData*, u16*)` (`0x144DA5740`).
/// This is the actual per-frame ped animation worker path (`0x142BB4390` & `0x1448AB3F0`).
/// Lets RAGE populate all 560/596+ bones (preserving facial `FB_*`, hair, and `bodygenitalsgen_mr1`
/// bind poses), overrides our 60 body tracks + 6 penis bones in local space, runs our exact
/// `0x144DA5740`-matching object-matrix rebuild pass, and applies real-time spring-damper breast physics.
pub extern "system" fn hook_pose_update(skel: usize, frame_data: usize, map: usize) {
    let orig_pose = ORIG_POSE_UPDATE.load(Ordering::Acquire);
    if orig_pose != 0 {
        let f: extern "system" fn(usize, usize, usize) = unsafe { std::mem::transmute(orig_pose) };
        f(skel, frame_data, map);
    }

    if ACTIVE.load(Ordering::Acquire) {
        let a0 = ACTOR_SKEL[0].load(Ordering::Relaxed);
        let a1 = ACTOR_SKEL[1].load(Ordering::Relaxed);
        if skel == a0 || skel == a1 {
            let idx = usize::from(skel == a1);
            POSE_HITS[idx].fetch_add(1, Ordering::Relaxed);
            crate::oral_addon::pose(idx);
            let rebuilt = DRIVER.lock().ok().and_then(|st| unsafe {
                apply_pose_to_skeleton(skel, &st, idx, true)
            });
            unsafe { rebuild_skeleton_with_physics(skel, idx, true, rebuilt) };
        }
    }
}

/// Detour of `crSkeleton::Update(crSkeleton*)` (`0x144DA4DB0`).
pub extern "C" fn hook_skel_update(skel: usize) {
    if ACTIVE.load(Ordering::Acquire) {
        let a0 = ACTOR_SKEL[0].load(Ordering::Relaxed);
        let a1 = ACTOR_SKEL[1].load(Ordering::Relaxed);
        if skel == a0 || skel == a1 {
            let idx = usize::from(skel == a1);
            UPDATE_HITS[idx].fetch_add(1, Ordering::Relaxed);
            let rebuilt = DRIVER.lock().ok().and_then(|st| unsafe {
                apply_pose_to_skeleton(skel, &st, idx, false)
            });
            unsafe { rebuild_skeleton_with_physics(skel, idx, false, rebuilt) };
            return;
        }
    }

    let orig_addr = ORIG_SKEL_UPDATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "C" fn(usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(skel);
    }
}

/// Reads the live object-space translation `obj[slot].t` for `bone_idx` from `skel`.
unsafe fn read_bone_obj_translation(skel: usize, bone_idx: i32) -> Option<Vec3> {
    if bone_idx < 0 || !is_valid_ptr(skel) {
        return None;
    }
    let pose_buf = unsafe { rd::<usize>(skel)? };
    let total_bones = unsafe { rd::<i32>(skel + 0x1D4)? };
    let active_slots = unsafe { rd::<i32>(skel + 0x1D8)? };
    if !is_valid_ptr(pose_buf) || bone_idx >= total_bones || active_slots <= 0 {
        return None;
    }
    let n = active_slots as usize;
    let remap_base = pose_buf + n * 0x60 + 0x30;
    let slot = unsafe { rd::<i16>(remap_base + (bone_idx as usize) * 2)? };
    if slot < 0 || (slot as i32) >= active_slots {
        return None;
    }
    let obj_t = pose_buf + n * 0x30 + 0x30 + (slot as usize) * 0x30 + 0x10;
    let t = unsafe { rd::<[f32; 3]>(obj_t)? };
    Some(Vec3::new(t[0], t[1], t[2]))
}

/// Computes object-space `[min, max]` across all active core bones (`0..part0_count`) of `skel`.
unsafe fn read_skeleton_core_bounds(skel: usize) -> Option<([f32; 3], [f32; 3])> {
    if !is_valid_ptr(skel) {
        return None;
    }
    let pose_buf = unsafe { rd::<usize>(skel)? };
    let part0 = unsafe { rd::<i32>(skel + 0x1D0)? };
    let total = unsafe { rd::<i32>(skel + 0x1D4)? };
    let active_slots = unsafe { rd::<i32>(skel + 0x1D8)? };
    if !is_valid_ptr(pose_buf) || part0 <= 0 || active_slots <= 0 {
        return None;
    }
    let count = part0.min(total).min(640) as usize;
    let n = active_slots as usize;
    let obj_base = pose_buf + n * 0x30 + 0x30;
    let remap_base = pose_buf + n * 0x60 + 0x30;

    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for bone_idx in 1..count {
        let Some(slot) = (unsafe { rd::<i16>(remap_base + bone_idx * 2) }) else { continue };
        if slot < 0 || (slot as i32) >= active_slots {
            continue;
        }
        let Some(t) = (unsafe { rd::<[f32; 3]>(obj_base + (slot as usize) * 0x30 + 0x10) }) else {
            continue;
        };
        if t.iter().all(|v| v.is_finite() && v.abs() < 10.0) {
            for k in 0..3 {
                mn[k] = mn[k].min(t[k]);
                mx[k] = mx[k].max(t[k]);
            }
            any = true;
        }
    }
    if any { Some((mn, mx)) } else { None }
}

/// Detour of `smhGroomInstance::UpdateBBox(groom, out_bbox, skel, lod, expand)` (`0x144EDDD90`).
/// Ensures strand-hair quantization AABB (`groom[+0x60..+0x6B]` + `*out_bbox`) tracks the active
/// posed `SKEL_Head` / body skeleton in entity object space during kneeling and lying scenes so
/// `smh_pose_0CS_UpdatePosePosition` never clamps hair vertices flat onto a stale standing box.
pub extern "system" fn hook_update_groom_bbox(
    groom: usize,
    out_bbox: *mut [f32; 8],
    skel: usize,
    lod: u32,
    expand: u8,
) {
    let orig_addr = ORIG_SMH_UPDATE_BBOX.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize, *mut [f32; 8], usize, u32, u8) = unsafe { std::mem::transmute(orig_addr) };
        orig(groom, out_bbox, skel, lod, expand);
    }

    if !ACTIVE.load(Ordering::Acquire)
        || !is_valid_ptr(groom)
        || !is_valid_ptr(out_bbox as usize)
        || !is_valid_ptr(skel)
    {
        return;
    }

    let a0 = ACTOR_SKEL[0].load(Ordering::Relaxed);
    let a1 = ACTOR_SKEL[1].load(Ordering::Relaxed);
    let mut actor_idx: Option<usize> = if skel == a0 && a0 != 0 {
        Some(0)
    } else if skel == a1 && a1 != 0 {
        Some(1)
    } else {
        None
    };

    let mut skel_mismatch = false;
    if actor_idx.is_none() {
        let skel_parent = unsafe { rd::<usize>(skel + 0x08) }.unwrap_or(0);
        let skel_pos = if is_valid_ptr(skel_parent) {
            unsafe { rd::<[u32; 4]>(skel_parent + 0x30) }.map(crate::math::unpack_world_pos)
        } else {
            None
        };
        for i in 0..2 {
            let ped = ACTOR_PED[i].load(Ordering::Relaxed);
            let askel = ACTOR_SKEL[i].load(Ordering::Relaxed);
            let askel_parent = if is_valid_ptr(askel) { unsafe { rd::<usize>(askel + 0x08) }.unwrap_or(0) } else { 0 };
            let ptr_match = (ped != 0 && skel_parent == ped + ENT_RIGHT_OFF)
                || (askel_parent != 0 && skel_parent == askel_parent);
            let pos_match = match (skel_pos, if ped != 0 { unsafe { rd::<[u32; 4]>(ped + ENT_POS_OFF) }.map(crate::math::unpack_world_pos) } else { None }) {
                (Some(a), Some(b)) => a.sub(b).len_sq() < 0.0625,
                _ => false,
            };
            if ptr_match || pos_match {
                actor_idx = Some(i);
                skel_mismatch = true;
                break;
            }
        }
    }
    let Some(idx) = actor_idx else { return };
    let actor_skel = ACTOR_SKEL[idx].load(Ordering::Relaxed);
    if !is_valid_ptr(actor_skel) {
        return;
    }
    track_active_groom(idx, groom);

    let hit_n = SMH_HITS[idx].fetch_add(1, Ordering::Relaxed);
    if skel_mismatch {
        SMH_MISMATCHES[idx].fetch_add(1, Ordering::Relaxed);
    }

    let orig_box = unsafe { out_bbox.read_unaligned() };
    let head_idx = ACTOR_HEAD_IDX[idx].load(Ordering::Relaxed);
    let head_t = unsafe { read_bone_obj_translation(actor_skel, head_idx) };

    // Resolve groom LOD asset pointer (same as 0x144EDDE11 / 0x145423820).
    let r14 = unsafe { rd::<usize>(groom + 0x158) }.unwrap_or(0);
    let asset = if is_valid_ptr(r14) {
        unsafe { rd::<usize>(r14) }.unwrap_or(0)
    } else {
        let lod_sel = (unsafe { rd::<u8>(groom + 0x213) }.unwrap_or(0) & 3) as usize;
        unsafe { rd::<usize>(groom + 0x168 + lod_sel * 8) }.unwrap_or(0)
    };
    let part_class = if is_valid_ptr(asset) { unsafe { rd::<u32>(asset + 0xCC) }.unwrap_or(0) } else { 0 };
    let tags = if is_valid_ptr(asset) { unsafe { rd::<[u32; 4]>(asset + 0xB8) }.unwrap_or([0; 4]) } else { [0; 4] };
    let weights = if is_valid_ptr(asset) { unsafe { rd::<[u8; 4]>(asset + 0x120) }.unwrap_or([0; 4]) } else { [0; 4] };

    #[repr(C, align(16))]
    struct Aligned8([f32; 8]);
    #[repr(C, align(16))]
    struct Aligned4([f32; 4]);

    let b = base();
    let mut recomp = Aligned8(orig_box);
    let mut have_recomp = false;
    if b != 0 && is_valid_ptr(asset) {
        let flags24 = unsafe { rd::<u32>(asset + 0x24) }.unwrap_or(0);
        let has_extra = u8::from((flags24 & (1 << 10)) != 0);
        let compute_fn: unsafe extern "system" fn(*mut [f32; 8], usize, usize, usize, *mut f32, u8) =
            unsafe { std::mem::transmute(b + RVA_SMH_COMPUTE_BBOX) };
        unsafe { compute_fn(&mut recomp.0, asset, actor_skel, 0, std::ptr::null_mut(), has_extra) };
        if recomp.0[0..3].iter().all(|v| v.is_finite()) && recomp.0[4..7].iter().all(|v| v.is_finite()) {
            have_recomp = true;
        }
    }

    let is_body_hair = part_class == PART_CLASS_BODY_HAIR && !tags.contains(&SKEL_HEAD_TAG);
    let mut final_min = if have_recomp {
        [recomp.0[0], recomp.0[1], recomp.0[2]]
    } else {
        [orig_box[0], orig_box[1], orig_box[2]]
    };
    let mut final_max = if have_recomp {
        [recomp.0[4], recomp.0[5], recomp.0[6]]
    } else {
        [orig_box[4], orig_box[5], orig_box[6]]
    };

    if !is_body_hair {
        if let Some(ht) = head_t {
            if ht.x.is_finite()
                && ht.y.is_finite()
                && ht.z.is_finite()
                && ht.x.abs() < 10.0
                && ht.y.abs() < 10.0
                && ht.z.abs() < 10.0
            {
                let pad = if BLEND_ACTIVE.load(Ordering::Relaxed) { 0.72f32 } else { 0.55f32 };
                let hmin = [ht.x - pad, ht.y - pad, ht.z - pad];
                let hmax = [ht.x + pad, ht.y + pad, ht.z + pad];
                let rc_cx = 0.5 * (final_min[0] + final_max[0]);
                let rc_cy = 0.5 * (final_min[1] + final_max[1]);
                let rc_cz = 0.5 * (final_min[2] + final_max[2]);
                let dist_sq = (rc_cx - ht.x).powi(2) + (rc_cy - ht.y).powi(2) + (rc_cz - ht.z).powi(2);
                if dist_sq > 0.36 {
                    final_min = hmin;
                    final_max = hmax;
                } else {
                    for k in 0..3 {
                        final_min[k] = final_min[k].min(hmin[k]);
                        final_max[k] = final_max[k].max(hmax[k]);
                    }
                }
            }
        }
    } else if let Some((bmin, bmax)) = unsafe { read_skeleton_core_bounds(actor_skel) } {
        for k in 0..3 {
            final_min[k] = final_min[k].min(bmin[k] - 0.20);
            final_max[k] = final_max[k].max(bmax[k] + 0.20);
        }
    }

    if b != 0
        && final_min.iter().all(|v| v.is_finite())
        && final_max.iter().all(|v| v.is_finite())
        && (0..3).all(|k| final_max[k] > final_min[k] + 0.01)
    {
        let pack_fn: unsafe extern "system" fn(usize, *const [f32; 4], *const [f32; 4]) =
            unsafe { std::mem::transmute(b + RVA_SMH_PACK_BBOX) };
        let mn = Aligned4([final_min[0], final_min[1], final_min[2], 0.0]);
        let mx = Aligned4([final_max[0], final_max[1], final_max[2], 0.0]);
        unsafe {
            pack_fn(groom, &mn.0, &mx.0);
            out_bbox.write_unaligned([
                final_min[0],
                final_min[1],
                final_min[2],
                0.0,
                final_max[0],
                final_max[1],
                final_max[2],
                0.0,
            ]);
        }
    }

    let should_log = SMH_LOG_BUDGET[idx]
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
        .is_ok();
    if should_log {
        let ht = head_t.unwrap_or(Vec3::ZERO);
        tracing::info!(
            "intimacy[smh] actor{idx} hit={hit_n} groom={groom:#x} skel={skel:#x} mismatch={skel_mismatch} lod={lod} exp={expand} r14={r14:#x} class={part_class:#x} tags=[{:#x},{:#x}] w=[{},{}] head=({:.2},{:.2},{:.2}) orig=({:.2},{:.2},{:.2})..({:.2},{:.2},{:.2}) recomp=({:.2},{:.2},{:.2})..({:.2},{:.2},{:.2}) final=({:.2},{:.2},{:.2})..({:.2},{:.2},{:.2})",
            tags[0],
            tags[1],
            weights[0],
            weights[1],
            ht.x,
            ht.y,
            ht.z,
            orig_box[0],
            orig_box[1],
            orig_box[2],
            orig_box[4],
            orig_box[5],
            orig_box[6],
            recomp.0[0],
            recomp.0[1],
            recomp.0[2],
            recomp.0[4],
            recomp.0[5],
            recomp.0[6],
            final_min[0],
            final_min[1],
            final_min[2],
            final_max[0],
            final_max[1],
            final_max[2],
        );
    }
}

/// Detour of `smhGroomInstance::BuildSimDispatch(groom, out_dispatch)` (`0x1451FC540`).
/// While a paired intimacy scene is active, clears `[out_dispatch + 0xE8] & 0x02` (routes the
/// active actors' strand hair natively through Rockstar's `smh_pose` skinned path instead of
/// `smh_sim` colliding against stale standing capsules) and clears `[out_dispatch + 0xEA] & 0x40`
/// (resets sim state). On the first frame after scene exit, performs a one-shot reset of `0xEA`
/// bit `6` while leaving `0xE8` bit `1` untouched so full `smh_sim` resumes cleanly from standing.
pub extern "system" fn hook_smh_build_sim_dispatch(groom: usize, out_dispatch: *mut u8) {
    let orig_addr = ORIG_SMH_BUILD_SIM_DISPATCH.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize, *mut u8) = unsafe { std::mem::transmute(orig_addr) };
        orig(groom, out_dispatch);
    }
    if !is_valid_ptr(groom) || !is_valid_ptr(out_dispatch as usize) {
        return;
    }
    if ACTIVE.load(Ordering::Acquire) {
        if let Some(actor_idx) = find_active_groom_actor(groom) {
            let (f_e8, f_ea, col_ab) = unsafe {
                let e8 = out_dispatch.add(0xE8).read();
                let ea = out_dispatch.add(0xEA).read();
                out_dispatch.add(0xE8).write(e8 & !0x02);
                out_dispatch.add(0xEA).write(ea & !0x40);
                // Belt-and-suspenders guard on `groom[+0xAB]` (`groom[+0xA8] >> 24`, written by
                // `SmhPreDispatch` @ `0x142BD3C43` -> `0x145338000` right before `BuildSimDispatch`):
                // ensures `smh_pose_0:CS_UpdatePosePosition` skips `label_0678` (stale body OBB/capsule
                // colliders) and outputs pure 8-bone LBS skinned strand positions.
                let p_ab = (groom as *mut u8).add(0xAB);
                let ab = p_ab.read();
                if ab != 0 {
                    p_ab.write(0);
                }
                (e8, ea, ab)
            };
            SMH_SIM_SUPPRESSED[actor_idx].fetch_add(1, Ordering::Relaxed);
            if col_ab != 0 {
                SMH_COL_CLEARED[actor_idx].fetch_add(1, Ordering::Relaxed);
            }
            if (f_e8 & 0x02) != 0 || col_ab != 0 {
                if (f_e8 & 0x02) != 0 {
                    SMH_SIM_WAS_ON[actor_idx].fetch_add(1, Ordering::Relaxed);
                }
                let should_log = SMH_SIM_LOG_BUDGET[actor_idx]
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                    .is_ok();
                if should_log {
                    tracing::info!(
                        "intimacy[smh_sim] suppressed actor{actor_idx} groom={groom:#x} (e8=0x{f_e8:02x}->0x{:02x}, ea=0x{f_ea:02x}->0x{:02x}, col_ab={col_ab}->0)",
                        f_e8 & !0x02,
                        f_ea & !0x40
                    );
                }
            }
        }
    } else if take_reset_groom(groom) {
        unsafe {
            let f_ea = out_dispatch.add(0xEA).read();
            out_dispatch.add(0xEA).write(f_ea & !0x40);
        }
        SMH_SIM_RESETS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Resolves `comp = [ctx + 0x00]` (`CAnimDirectorComponentSecMo*`) ONLY if `ACTIVE` is true and
/// its owning `CEntity*` (`[[comp + 0x08] + 0x00]`) is one of our two live intimacy scene actors.
#[inline]
fn secmo_active_actor_comp(ctx: usize) -> Option<usize> {
    if !ACTIVE.load(Ordering::Acquire) || !is_valid_ptr(ctx) {
        return None;
    }
    let comp = unsafe { rd::<usize>(ctx)? };
    if !is_valid_ptr(comp) {
        return None;
    }
    let anim_dir = unsafe { rd::<usize>(comp + 0x08)? };
    if !is_valid_ptr(anim_dir) {
        return None;
    }
    let ent = unsafe { rd::<usize>(anim_dir)? };
    if ent == 0 {
        return None;
    }
    let p0 = ACTOR_PED[0].load(Ordering::Relaxed);
    let p1 = ACTOR_PED[1].load(Ordering::Relaxed);
    if (p0 != 0 && ent == p0) || (p1 != 0 && ent == p1) {
        Some(comp)
    } else {
        None
    }
}

/// Detour of `CAnimDirectorComponentSecMo::SyncNodeFlags(ctx, node)` (`0x142BA5D80`).
/// Temporarily masks `[comp + 0x1F0]` bits `2..6` (`& !0x7C`), sets cloth/secmo LOD (`+0x184/+0x188`)
/// to `3.0` (skinned LOD >= 2) and weight (`+0x18C`) to `0.0` for our two active scene actors, calls
/// Rockstar's original sync function (which natively switches `crmtNodeCloth` / `crmtNodeSecondaryMotion`
/// into pure skinned mode), and immediately restores the exact original component fields so there is
/// zero persistent mutation when the scene ends.
pub extern "system" fn hook_secmo_sync_node_flags(ctx: usize, node: usize) {
    let orig_addr = ORIG_SECMO_SYNC_NODE_FLAGS.load(Ordering::Acquire);
    if orig_addr == 0 {
        return;
    }
    let orig: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(orig_addr) };
    if let Some(comp) = secmo_active_actor_comp(ctx) {
        unsafe {
            let p_1f0 = (comp + 0x1F0) as *mut u8;
            let p_184 = (comp + 0x184) as *mut f32;
            let p_188 = (comp + 0x188) as *mut f32;
            let p_18c = (comp + 0x18C) as *mut f32;
            let orig_1f0 = p_1f0.read();
            let orig_184 = p_184.read_unaligned();
            let orig_188 = p_188.read_unaligned();
            let orig_18c = p_18c.read_unaligned();
            p_1f0.write(orig_1f0 & !0x7C);
            p_184.write_unaligned(3.0f32);
            p_188.write_unaligned(3.0f32);
            p_18c.write_unaligned(0.0f32);
            orig(ctx, node);
            p_1f0.write(orig_1f0);
            p_184.write_unaligned(orig_184);
            p_188.write_unaligned(orig_188);
            p_18c.write_unaligned(orig_18c);
        }
        SECMO_SUPPRESSED.fetch_add(1, Ordering::Relaxed);
    } else {
        orig(ctx, node);
    }
}

/// Detour of `CAnimDirectorComponentSecMo::InitNodeFlags(ctx, node)` (`0x142BA64C0`).
/// Ensures outfit/cloth rebuilds that occur while a scene is active (e.g. toggling undress mid-scene)
/// also initialize `crmtNodeCloth` / `crmtNodeSecondaryMotion` cleanly into skinned mode, then
/// immediately restores `[comp + 0x1F0]`.
pub extern "system" fn hook_secmo_init_node_flags(ctx: usize, node: usize) {
    let orig_addr = ORIG_SECMO_INIT_NODE_FLAGS.load(Ordering::Acquire);
    if orig_addr == 0 {
        return;
    }
    let orig: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(orig_addr) };
    if let Some(comp) = secmo_active_actor_comp(ctx) {
        unsafe {
            let p_1f0 = (comp + 0x1F0) as *mut u8;
            let orig_1f0 = p_1f0.read();
            p_1f0.write(orig_1f0 & !0x7C);
            orig(ctx, node);
            p_1f0.write(orig_1f0);
        }
        SECMO_SUPPRESSED.fetch_add(1, Ordering::Relaxed);
    } else {
        orig(ctx, node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mr1_bind_quat(name: &str) -> Quat {
        let bind: serde_json::Value =
            serde_json::from_str(include_str!("../../../tools/intimacy/rigs/gta6_mr1_bind.json"))
                .expect("MR1 bind JSON");
        let r = bind[name]["local_rot"].as_array().expect("local_rot");
        Quat::new(
            r[0].as_f64().unwrap() as f32,
            r[1].as_f64().unwrap() as f32,
            r[2].as_f64().unwrap() as f32,
            r[3].as_f64().unwrap() as f32,
        )
        .normalize()
    }

    fn mr1_bind_pos(name: &str) -> Vec3 {
        let bind: serde_json::Value =
            serde_json::from_str(include_str!("../../../tools/intimacy/rigs/gta6_mr1_bind.json"))
                .expect("MR1 bind JSON");
        let p = bind[name]["local_pos"].as_array().expect("local_pos");
        Vec3::new(
            p[0].as_f64().unwrap() as f32,
            p[1].as_f64().unwrap() as f32,
            p[2].as_f64().unwrap() as f32,
        )
    }

    fn fr1_bind_quat(name: &str) -> Quat {
        let bind: serde_json::Value =
            serde_json::from_str(include_str!("../../../tools/intimacy/rigs/gta6_fr1_bind.json"))
                .expect("FR1 bind JSON");
        let r = bind[name]["local_rot"].as_array().expect("local_rot");
        Quat::new(
            r[0].as_f64().unwrap() as f32,
            r[1].as_f64().unwrap() as f32,
            r[2].as_f64().unwrap() as f32,
            r[3].as_f64().unwrap() as f32,
        )
        .normalize()
    }

    fn mr1_clavicle_rig(side: f32) -> (u32, u32, Quat, Quat) {
        if side > 0.0 {
            (
                4217502645,
                joaat32("SKEL_L_UpperArm"),
                mr1_bind_quat("SKEL_L_Clavicle"),
                mr1_bind_quat("SKEL_L_UpperArm"),
            )
        } else {
            (
                2972730844,
                joaat32("SKEL_R_UpperArm"),
                mr1_bind_quat("SKEL_R_Clavicle"),
                mr1_bind_quat("SKEL_R_UpperArm"),
            )
        }
    }

    /// Rotates a bind clavicle rotation about `Spine6` +X to impose a known posterior
    /// retraction (`retract_deg > 0`) or protraction (`retract_deg < 0`) relative to bind.
    fn mr1_retracted_clavicle(side: f32, q_def: Quat, retract_deg: f32) -> Quat {
        Quat::from_axis_angle(Vec3::new(side, 0.0, 0.0), retract_deg.to_radians())
            .mul(q_def)
            .normalize()
    }

    /// Rotates a bind clavicle rotation about `Spine6` mirrored +Y to impose depression.
    fn mr1_depressed_clavicle(side: f32, q_def: Quat, depress_deg: f32) -> Quat {
        Quat::from_axis_angle(Vec3::new(0.0, -side, 0.0), depress_deg.to_radians())
            .mul(q_def)
            .normalize()
    }

    /// Local upper-arm rotation that places the arm along `target_dir` in `Spine6` for the
    /// given animated clavicle rotation.
    fn arm_local_for_world_dir(q_clavicle: Quat, target_dir: Vec3) -> Quat {
        let q_world = quat_from_to_clamped(
            Vec3::new(1.0, 0.0, 0.0),
            target_dir.normalize(),
            std::f32::consts::PI,
        );
        q_clavicle.conj().mul(q_world).normalize()
    }

    fn mr1_arm_sample(
        side: f32,
        q_clav: Quat,
        q_upper: Quat,
        q_fore: Quat,
        q_hand: Quat,
    ) -> ArmChainSample {
        let s = if side > 0.0 { "L" } else { "R" };
        ArmChainSample {
            q_clavicle: q_clav,
            q_upperarm: q_upper,
            q_forearm: q_fore,
            q_hand,
            t_clavicle: mr1_bind_pos(&format!("SKEL_{s}_Clavicle")),
            t_upperarm: mr1_bind_pos(&format!("SKEL_{s}_UpperArm")),
            t_forearm: mr1_bind_pos(&format!("SKEL_{s}_Forearm")),
            t_hand: mr1_bind_pos(&format!("SKEL_{s}_Hand")),
        }
    }

    /// MR1 bind-based arm scenario with a retracted/depressed clavicle and a bent arm.
    fn mr1_arm_scenario(
        side: f32,
        retract: f32,
        depress: f32,
    ) -> (u32, Quat, Quat, ArmChainSample) {
        let s = if side > 0.0 { "L" } else { "R" };
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(side);
        let q_fore_def = mr1_bind_quat(&format!("SKEL_{s}_Forearm"));
        let q_hand_def = mr1_bind_quat(&format!("SKEL_{s}_Hand"));
        let q_clav =
            mr1_depressed_clavicle(side, mr1_retracted_clavicle(side, q_def_clav, retract), depress);
        let q_upper = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 25.0_f32.to_radians())
            .mul(q_def_arm)
            .normalize();
        let q_fore = Quat::from_axis_angle(Vec3::new(0.0, side, 0.0), 45.0_f32.to_radians())
            .mul(q_fore_def)
            .normalize();
        let q_hand = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 8.0_f32.to_radians())
            .mul(q_hand_def)
            .normalize();
        (
            hash,
            q_def_clav,
            q_def_arm,
            mr1_arm_sample(side, q_clav, q_upper, q_fore, q_hand),
        )
    }

    fn mirror_z_quat(q: Quat) -> Quat {
        Quat::new(-q.x, -q.y, q.z, q.w)
    }

    fn mirror_z_vec(v: Vec3) -> Vec3 {
        Vec3::new(v.x, v.y, -v.z)
    }

    fn mirror_arm_sample(s: ArmChainSample) -> ArmChainSample {
        ArmChainSample {
            q_clavicle: mirror_z_quat(s.q_clavicle),
            q_upperarm: mirror_z_quat(s.q_upperarm),
            q_forearm: mirror_z_quat(s.q_forearm),
            q_hand: mirror_z_quat(s.q_hand),
            t_clavicle: mirror_z_vec(s.t_clavicle),
            t_upperarm: mirror_z_vec(s.t_upperarm),
            t_forearm: mirror_z_vec(s.t_forearm),
            t_hand: mirror_z_vec(s.t_hand),
        }
    }

    fn solve_and_eval_arm(
        hash: u32,
        q_def_clav: Quat,
        q_def_arm: Quat,
        sample: ArmChainSample,
    ) -> (ArmCompensation, ArmChainState, ArmChainState, ArmChainState) {
        let comp = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
        let q_clav_c =
            protract_clavicle(hash, sample.q_clavicle, sample.q_upperarm, q_def_clav, q_def_arm);
        let q_clav_d = comp.clavicle_delta.mul(sample.q_clavicle).normalize();
        let q_upper_d = comp.upperarm_delta.mul(sample.q_upperarm).normalize();
        let q_hand_d = comp.hand_delta.mul(sample.q_hand).normalize();
        let a = arm_chain_fk(
            sample,
            sample.q_clavicle,
            sample.q_upperarm,
            sample.q_forearm,
            sample.q_hand,
        )
        .unwrap();
        let c = arm_chain_fk(
            sample,
            q_clav_c,
            sample.q_upperarm,
            sample.q_forearm,
            sample.q_hand,
        )
        .unwrap();
        let d = arm_chain_fk(sample, q_clav_d, q_upper_d, sample.q_forearm, q_hand_d).unwrap();
        (comp, a, c, d)
    }

    fn assert_quat_unit(q: Quat) {
        let n2 = q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w;
        assert!(finite_quat(q) && (n2 - 1.0).abs() < 1e-4, "q={q:?} n2={n2}");
    }

    #[test]
    fn arm_compensation_reduces_wrist_drift_and_preserves_shoulder() {
        for side in [1.0f32, -1.0] {
            let (hash, q_def_clav, q_def_arm, sample) = mr1_arm_scenario(side, 16.0, 12.0);
            let (comp, a, full, d) = solve_and_eval_arm(hash, q_def_clav, q_def_arm, sample);
            // Compare against the actual (possibly attenuated) clavicle rotation.
            let c = arm_chain_fk(sample, comp.clavicle_delta.mul(sample.q_clavicle),
                sample.q_upperarm, sample.q_forearm, sample.q_hand).unwrap();
            assert!(d.wrist.dist(a.wrist) <= full.wrist.dist(a.wrist) + 1e-5);
            let drift_c = c.wrist.dist(a.wrist);
            let drift_d = d.wrist.dist(a.wrist);
            let residual =
                (a.wrist.dist(c.shoulder) - c.wrist.dist(c.shoulder)).abs();
            assert!(drift_c > 0.005, "side {side} drift_c={drift_c}");
            assert!(
                drift_d < drift_c * 0.5,
                "side {side}: drift {drift_c} -> {drift_d}"
            );
            assert!(
                (drift_d - residual).abs() <= 5e-4,
                "side {side}: drift_d={drift_d} residual={residual}"
            );
            assert!(
                d.shoulder.dist(c.shoulder) < 1e-5,
                "side {side}: shoulder moved between C and D"
            );
            assert!(
                (d.shoulder.dist(a.shoulder) - c.shoulder.dist(a.shoulder)).abs() < 1e-5,
                "side {side}: corrected shoulder displacement changed"
            );
        }
    }

    #[test]
    fn arm_compensation_preserves_bone_lengths_and_elbow_flexion() {
        for side in [1.0f32, -1.0] {
            let (hash, q_def_clav, q_def_arm, sample) = mr1_arm_scenario(side, 16.0, 12.0);
            let (_, a, c, d) = solve_and_eval_arm(hash, q_def_clav, q_def_arm, sample);
            let len_upper = |s: &ArmChainState| s.elbow.dist(s.shoulder);
            let len_fore = |s: &ArmChainState| s.wrist.dist(s.elbow);
            for (name, state) in [("A", &a), ("C", &c), ("D", &d)] {
                assert!(
                    (len_upper(state) - len_upper(&a)).abs() < 1e-5,
                    "side {side} {name}: upper-arm length changed"
                );
                assert!(
                    (len_fore(state) - len_fore(&a)).abs() < 1e-5,
                    "side {side} {name}: forearm length changed"
                );
            }
            let bend = |s: &ArmChainState| elbow_bend_cos(s).unwrap();
            assert!((bend(&c) - bend(&a)).abs() < 1e-5);
            assert!(
                (bend(&d) - bend(&a)).abs() < 1e-5,
                "side {side}: elbow flexion changed"
            );
        }
    }

    #[test]
    fn arm_compensation_preserves_hand_orientation_and_wrist_position() {
        for side in [1.0f32, -1.0] {
            let (hash, q_def_clav, q_def_arm, sample) = mr1_arm_scenario(side, 16.0, 12.0);
            let (comp, a, c, d) = solve_and_eval_arm(hash, q_def_clav, q_def_arm, sample);
            let hand_err = |q: Quat| quat_angle_rad(q.mul(a.hand_orientation.conj()).normalize());
            assert!(
                hand_err(c.hand_orientation) > 0.02,
                "side {side}: test pose should have a measurable hand orientation error"
            );
            assert!(
                hand_err(d.hand_orientation) < 1e-4,
                "side {side}: hand orientation not preserved ({})",
                hand_err(d.hand_orientation)
            );
            let q_clav_d = comp.clavicle_delta.mul(sample.q_clavicle).normalize();
            let q_upper_d = comp.upperarm_delta.mul(sample.q_upperarm).normalize();
            let no_hand =
                arm_chain_fk(sample, q_clav_d, q_upper_d, sample.q_forearm, sample.q_hand)
                    .unwrap();
            assert!(
                d.wrist.dist(no_hand.wrist) < 1e-6,
                "side {side}: hand compensation displaced the wrist"
            );
        }
    }

    #[test]
    fn arm_compensation_is_symmetric_left_right() {
        let (hash_l, q_def_clav_l, q_def_arm_l, sample_l) = mr1_arm_scenario(1.0, 16.0, 12.0);
        let (hash_r, q_def_clav_r, q_def_arm_r, _) = mr1_arm_scenario(-1.0, 16.0, 12.0);
        let sample_r = mirror_arm_sample(sample_l);
        let (comp_l, a_l, c_l, d_l) = solve_and_eval_arm(hash_l, q_def_clav_l, q_def_arm_l, sample_l);
        let (comp_r, a_r, c_r, d_r) = solve_and_eval_arm(hash_r, q_def_clav_r, q_def_arm_r, sample_r);
        for (l, r) in [
            (a_l.shoulder, a_r.shoulder),
            (a_l.elbow, a_r.elbow),
            (a_l.wrist, a_r.wrist),
            (c_l.shoulder, c_r.shoulder),
            (d_l.shoulder, d_r.shoulder),
            (d_l.wrist, d_r.wrist),
        ] {
            assert!(
                l.dist(mirror_z_vec(r)) < 1e-5,
                "asymmetric position: {:?} vs mirrored {:?}",
                l,
                r
            );
        }
        assert!((c_l.wrist.dist(a_l.wrist) - c_r.wrist.dist(a_r.wrist)).abs() < 1e-5);
        assert!((d_l.wrist.dist(a_l.wrist) - d_r.wrist.dist(a_r.wrist)).abs() < 1e-5);
        let angle_diff = |ql: Quat, qr: Quat| {
            (quat_angle_rad(ql) - quat_angle_rad(qr)).abs()
        };
        assert!(angle_diff(comp_l.upperarm_delta, comp_r.upperarm_delta) < 1e-4);
        assert!(angle_diff(comp_l.hand_delta, comp_r.hand_delta) < 1e-4);
        assert!(angle_diff(comp_l.clavicle_delta, comp_r.clavicle_delta) < 1e-4);
    }

    #[test]
    fn arm_compensation_handles_collinear_and_opposite_directions() {
        let u = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(
            quat_from_to_clamped(u, u, ARM_COMP_MAX_RAD),
            Quat::IDENTITY
        );
        let opposite = quat_from_to_clamped(u, u.scale(-1.0), ARM_COMP_MAX_RAD);
        assert_quat_unit(opposite);
        assert!((quat_angle_rad(opposite) - ARM_COMP_MAX_RAD).abs() < 1e-4);
        assert_eq!(
            opposite,
            quat_from_to_clamped(u, u.scale(-1.0), ARM_COMP_MAX_RAD),
            "opposite-direction axis must be deterministic"
        );
        assert!(finite_vec(opposite.rotate_vec(u)));

        // Collinear/no-drift case: bind pose needs no arm compensation at all.
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let s = "L";
        let sample = mr1_arm_sample(
            1.0,
            q_def_clav,
            q_def_arm,
            mr1_bind_quat(&format!("SKEL_{s}_Forearm")),
            mr1_bind_quat(&format!("SKEL_{s}_Hand")),
        );
        let comp = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
        assert!(quat_angle_rad(comp.clavicle_delta) < 1e-5);
        assert!(quat_angle_rad(comp.upperarm_delta) < 1e-5);
        assert!(quat_angle_rad(comp.hand_delta) < 1e-5);
    }

    #[test]
    fn arm_compensation_is_numerically_stable_without_accumulation() {
        let (hash, q_def_clav, q_def_arm, sample) = mr1_arm_scenario(-1.0, 18.0, 14.0);
        let first = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
        for _ in 0..3 {
            let again = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
            assert_eq!(again.clavicle_delta, first.clavicle_delta);
            assert_eq!(again.upperarm_delta, first.upperarm_delta);
            assert_eq!(again.hand_delta, first.hand_delta);
        }
        // A different pose in between must not leak any state.
        let (_, _, bind_def_clav, bind_def_arm) = mr1_clavicle_rig(1.0);
        let bind_sample = mr1_arm_sample(
            1.0,
            bind_def_clav,
            bind_def_arm,
            mr1_bind_quat("SKEL_L_Forearm"),
            mr1_bind_quat("SKEL_L_Hand"),
        );
        let _ = solve_arm_compensation(4217502645, bind_sample, bind_def_clav, bind_def_arm);
        let again = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
        assert_eq!(again.clavicle_delta, first.clavicle_delta);
        assert_eq!(again.upperarm_delta, first.upperarm_delta);
        assert_eq!(again.hand_delta, first.hand_delta);

        for q in [
            first.clavicle_delta,
            first.upperarm_delta,
            first.hand_delta,
        ] {
            assert_quat_unit(q);
        }
        // Small input perturbation stays bounded and continuous.
        let mut perturbed = sample;
        perturbed.q_upperarm = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 1e-3)
            .mul(sample.q_upperarm)
            .normalize();
        let p = solve_arm_compensation(hash, perturbed, q_def_clav, q_def_arm).unwrap();
        assert_quat_unit(p.upperarm_delta);
        let delta_upper = p
            .upperarm_delta
            .mul(first.upperarm_delta.conj())
            .normalize();
        assert!(quat_angle_rad(delta_upper) < 0.05);

        // Missing/invalid forearm data falls back to state C, not to the original uncorrected pose.
        let expected_q_clav = protract_clavicle(
            hash,
            sample.q_clavicle,
            sample.q_upperarm,
            q_def_clav,
            q_def_arm,
        );
        let mut bad_fore = sample;
        bad_fore.q_forearm = Quat::new(f32::NAN, 0.0, 0.0, 0.0);
        let fallback = solve_arm_compensation(hash, bad_fore, q_def_clav, q_def_arm).unwrap();
        assert_eq!(fallback.upperarm_delta, Quat::IDENTITY);
        assert_eq!(fallback.hand_delta, Quat::IDENTITY);
        let fallback_q = fallback.clavicle_delta.mul(sample.q_clavicle).normalize();
        assert!(quat_angle_rad(fallback_q.mul(expected_q_clav.conj()).normalize()) < 1e-4);
        let mut bad_translation = sample;
        bad_translation.t_forearm = Vec3::ZERO;
        let fallback_t =
            solve_arm_compensation(hash, bad_translation, q_def_clav, q_def_arm).unwrap();
        assert_eq!(fallback_t.upperarm_delta, Quat::IDENTITY);
        assert_eq!(fallback_t.hand_delta, Quat::IDENTITY);

        // Invalid clavicle data preserves the original pose for the whole side.
        let mut bad_clav = sample;
        bad_clav.q_clavicle = Quat::new(f32::NAN, 0.0, 0.0, 0.0);
        assert!(solve_arm_compensation(hash, bad_clav, q_def_clav, q_def_arm).is_none());
    }

    #[test]
    fn arm_compensation_degrades_clavicle_progressively_on_excessive_residual() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let s = "L";
        let q_clav =
            mr1_depressed_clavicle(1.0, mr1_retracted_clavicle(1.0, q_def_clav, 60.0), 80.0);
        let q_upper = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), (-30.0_f32).to_radians())
            .mul(Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 180.0_f32.to_radians()))
            .mul(q_def_arm)
            .normalize();
        let q_fore = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 45.0_f32.to_radians())
            .mul(mr1_bind_quat(&format!("SKEL_{s}_Forearm")))
            .normalize();
        let sample = mr1_arm_sample(
            1.0,
            q_clav,
            q_upper,
            q_fore,
            mr1_bind_quat(&format!("SKEL_{s}_Hand")),
        );
        let (comp, a, c, d) = solve_and_eval_arm(hash, q_def_clav, q_def_arm, sample);
        let delta_c = protract_clavicle(hash, q_clav, q_upper, q_def_clav, q_def_arm)
            .mul(q_clav.conj())
            .normalize();
        let ratio = quat_angle_rad(comp.clavicle_delta) / quat_angle_rad(delta_c);
        assert!(
            (ARM_COMP_MIN_CLAVICLE_SCALE - 0.02..0.95).contains(&ratio),
            "unexpected degradation ratio {ratio}"
        );
        let residual_c = (a.wrist.dist(c.shoulder) - c.wrist.dist(c.shoulder)).abs();
        let residual_d = (a.wrist.dist(d.shoulder) - d.wrist.dist(d.shoulder)).abs();
        assert!(residual_c > ARM_COMP_RESIDUAL_SOFT_LIMIT_M, "residual_c={residual_c}");
        assert!(
            residual_d < residual_c,
            "degradation must reduce residual: {residual_c} -> {residual_d}"
        );
        assert!(d.shoulder.dist(a.shoulder) < c.shoulder.dist(a.shoulder));
        assert_quat_unit(comp.clavicle_delta);
        assert_quat_unit(comp.upperarm_delta);
        assert_quat_unit(comp.hand_delta);
    }

    #[test]
    fn hand_limit_preserves_counter_rotation_across_threshold() {
        for deg in [29.9_f32, 30.0, 30.1, 45.0] {
            let q = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), deg.to_radians());
            let bounded = bounded_hand_delta(q);
            assert_quat_unit(bounded);
            assert!((quat_angle_rad(bounded).to_degrees() - deg.min(30.0)).abs() < 0.001);
            assert!(bounded.y > 0.0);
        }
    }

    #[test]
    fn shoulder_onset_has_continuous_slope() {
        for x in [2.0, 3.0, 4.0] {
            let left = clavicle_excess(x) - clavicle_excess(x - 0.01);
            let right = clavicle_excess(x + 0.01) - clavicle_excess(x);
            assert!((left - right).abs() < 0.0001);
        }
        assert_eq!(clavicle_excess(1.9), 0.0);
    }

    #[test]
    fn tight_poses_keep_wrist_close_on_both_sides() {
        for side in [1.0, -1.0] {
            for (ret, dep) in [(21.0, 8.0), (35.0, 21.6)] {
                let (hash, qc, qu, sample) = mr1_arm_scenario(side, ret, dep);
                let (comp, a, c, d) = solve_and_eval_arm(hash, qc, qu, sample);
                let drift = d.wrist.dist(a.wrist);
                assert!(drift < c.wrist.dist(a.wrist));
                assert!(drift < 0.030);
                assert!(quat_angle_rad(comp.clavicle_delta) > 0.01);
                assert!((elbow_bend_cos(&a).unwrap() - elbow_bend_cos(&d).unwrap()).abs() < 1e-4);
                assert!(quat_angle_rad(d.hand_orientation.mul(a.hand_orientation.conj())) < 0.002);
            }
        }
    }

    #[test]
    fn fr1_tight_pose_preserves_both_arm_chains() {
        let bind: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tools/intimacy/rigs/gta6_fr1_bind.json"
        )).unwrap();
        for (side, label) in [(1.0, "L"), (-1.0, "R")] {
            let name = |bone: &str| format!("SKEL_{label}_{bone}");
            let pos = |bone: &str| {
                let p = &bind[name(bone)]["local_pos"];
                let axis = |i: usize| p[i].as_f64().unwrap() as f32;
                Vec3::new(axis(0), axis(1), axis(2))
            };
            let qc = fr1_bind_quat(&name("Clavicle"));
            let qu = fr1_bind_quat(&name("UpperArm"));
            let sample = ArmChainSample {
                q_clavicle: mr1_depressed_clavicle(side, mr1_retracted_clavicle(side, qc, 35.0), 21.6),
                q_upperarm: qu,
                q_forearm: fr1_bind_quat(&name("Forearm")),
                q_hand: fr1_bind_quat(&name("Hand")),
                t_clavicle: pos("Clavicle"),
                t_upperarm: pos("UpperArm"),
                t_forearm: pos("Forearm"),
                t_hand: pos("Hand"),
            };
            let hash = joaat32(&name("Clavicle"));
            let (_, a, c, d) = solve_and_eval_arm(hash, qc, qu, sample);
            assert!(d.wrist.dist(a.wrist) < c.wrist.dist(a.wrist));
            assert!(d.wrist.dist(a.wrist) < 0.030);
            assert!(arm_bone_lengths_ok(&d, &sample));
            assert!(quat_angle_rad(d.hand_orientation.mul(a.hand_orientation.conj())) < 0.002);
        }
    }

    #[test]
    fn clavicles_move_forward_and_up_symmetrically() {
        let x_axis = Vec3::new(1.0, 0.0, 0.0);
        let mut corrected = [(Quat::IDENTITY, Vec3::ZERO); 2];
        for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
            let (hash, arm_hash, q_def_clav, q_def_arm) = mr1_clavicle_rig(side);
            // Real MR1 bind rotations must produce zero correction.
            let bind_angles =
                clavicle_correction_angles_deg(hash, q_def_clav, q_def_arm, q_def_clav, q_def_arm)
                    .unwrap();
            assert!(bind_angles.0.abs() < 1e-4 && bind_angles.1.abs() < 1e-4);
            assert_eq!(
                protract_clavicle(hash, q_def_clav, q_def_arm, q_def_clav, q_def_arm),
                q_def_clav
            );

            // A retracted/depressed animated clavicle must move forward and up relative to itself.
            let q_anim = mr1_depressed_clavicle(
                side,
                mr1_retracted_clavicle(side, q_def_clav, 15.0),
                12.0,
            );
            let q_corr = protract_clavicle(hash, q_anim, q_def_arm, q_def_clav, q_def_arm);
            let v_anim = q_anim.rotate_vec(x_axis);
            let v_corr = q_corr.rotate_vec(x_axis);
            assert!(v_corr.y > v_anim.y, "side {side} forward: {:?} -> {:?}", v_anim, v_corr);
            assert!(v_corr.x > v_anim.x, "side {side} up: {:?} -> {:?}", v_anim, v_corr);
            // Reference rotation still points laterally on its side.
            assert!(v_corr.z * side > 0.9);
            assert_eq!(arm_hash, joaat32(if side > 0.0 { "SKEL_L_UpperArm" } else { "SKEL_R_UpperArm" }));
            corrected[i] = (q_corr, v_corr);
        }
        let (ql, vl) = corrected[0];
        let (qr, vr) = corrected[1];
        assert!((vl.x - vr.x).abs() < 1e-5);
        assert!((vl.y - vr.y).abs() < 1e-5);
        assert!((vl.z + vr.z).abs() < 1e-5);
        let angle_l = 2.0 * (ql.w.abs().clamp(-1.0, 1.0)).acos();
        let angle_r = 2.0 * (qr.w.abs().clamp(-1.0, 1.0)).acos();
        assert!((angle_l - angle_r).abs() < 1e-5);
    }

    #[test]
    fn mr1_bind_pose_clavicles_need_no_correction() {
        for side in [1.0f32, -1.0] {
            let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(side);
            let angles =
                clavicle_correction_angles_deg(hash, q_def_clav, q_def_arm, q_def_clav, q_def_arm)
                    .unwrap();
            assert_eq!(angles, (0.0, 0.0));
            let q = protract_clavicle(hash, q_def_clav, q_def_arm, q_def_clav, q_def_arm);
            assert_eq!(q, q_def_clav);
            assert!((q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn clavicle_correction_is_symmetric_left_right() {
        for retract in [8.0f32, 15.0, 25.0, 45.0] {
            let mut angles = [(0.0f32, 0.0f32); 2];
            let mut dirs = [Vec3::ZERO; 2];
            for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
                let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(side);
                let q_anim = mr1_retracted_clavicle(side, q_def_clav, retract);
                angles[i] = clavicle_correction_angles_deg(
                    hash, q_anim, q_def_arm, q_def_clav, q_def_arm,
                )
                .unwrap();
                let q_corr = protract_clavicle(hash, q_anim, q_def_arm, q_def_clav, q_def_arm);
                dirs[i] = q_corr.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
            }
            assert!(
                (angles[0].0 - angles[1].0).abs() < 1e-4 && (angles[0].1 - angles[1].1).abs() < 1e-4,
                "retract {retract}: {angles:?}"
            );
            assert!((dirs[0].x - dirs[1].x).abs() < 1e-5);
            assert!((dirs[0].y - dirs[1].y).abs() < 1e-5);
            assert!((dirs[0].z + dirs[1].z).abs() < 1e-5);
        }
    }

    #[test]
    fn clavicle_correction_recovers_strong_retraction_and_depression() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let q_retracted = mr1_retracted_clavicle(1.0, q_def_clav, 20.0);
        let (prot, elev) =
            clavicle_correction_angles_deg(hash, q_retracted, q_def_arm, q_def_clav, q_def_arm)
                .unwrap();
        assert!((11.0..=13.0).contains(&prot), "protraction={prot}");
        assert!(elev.abs() < 1e-4, "elevation={elev}");

        let q_depressed = mr1_depressed_clavicle(1.0, q_def_clav, 15.0);
        let (_, elev_dep) =
            clavicle_correction_angles_deg(hash, q_depressed, q_def_arm, q_def_clav, q_def_arm)
                .unwrap();
        assert!(elev_dep > 1.5 && elev_dep <= CLAVICLE_MAX_ELEVATION_DEG, "elev={elev_dep}");
        let q_corr = protract_clavicle(hash, q_depressed, q_def_arm, q_def_clav, q_def_arm);
        let v_anim = q_depressed.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        let v_corr = q_corr.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        assert!(v_corr.x > v_anim.x, "corrected elevation should rise");
    }

    #[test]
    fn clavicle_correction_tracks_arm_advancement() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let q_clav = mr1_retracted_clavicle(1.0, q_def_clav, 15.0);
        let rest = clavicle_correction_angles_deg(
            hash, q_clav, q_def_arm, q_def_clav, q_def_arm,
        )
        .unwrap()
        .0;
        let q_arm_forward = arm_local_for_world_dir(q_clav, Vec3::new(0.0, 1.0, 0.0));
        let forward = clavicle_correction_angles_deg(
            hash,
            q_clav,
            q_arm_forward,
            q_def_clav,
            q_def_arm,
        )
        .unwrap()
        .0;
        assert!(forward > rest + 2.0, "forward={forward} rest={rest}");
        assert!(forward <= CLAVICLE_MAX_PROTRACTION_DEG);
        assert!((5.0..=9.0).contains(&rest), "rest={rest}");
    }

    #[test]
    fn clavicle_correction_handles_vertical_arm_without_singularity() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let q_clav = mr1_retracted_clavicle(1.0, q_def_clav, 15.0);
        let rest = clavicle_correction_angles_deg(
            hash, q_clav, q_def_arm, q_def_clav, q_def_arm,
        )
        .unwrap();
        let verticals = [
            Vec3::new(-1.0, 0.0, 0.0),     // straight down
            Vec3::new(1.0, 0.0, 0.0),      // straight up
            Vec3::new(-1.0, 1e-4, 0.0),    // near-vertical, tiny forward
            Vec3::new(-1.0, -1e-4, 0.0),   // near-vertical, tiny backward
        ];
        for dir in verticals {
            let q_arm = arm_local_for_world_dir(q_clav, dir);
            let angles = clavicle_correction_angles_deg(
                hash, q_clav, q_arm, q_def_clav, q_def_arm,
            )
            .unwrap();
            assert!(angles.0.is_finite() && angles.1.is_finite(), "dir={dir:?} angles={angles:?}");
            assert!(
                (angles.0 - rest.0).abs() < 1e-3 && (angles.1 - rest.1).abs() < 1e-3,
                "vertical dir must not add forward term: dir={dir:?} angles={angles:?} rest={rest:?}"
            );
        }
    }

    #[test]
    fn clavicle_correction_does_not_invert_protraction() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let q_protracted = mr1_retracted_clavicle(1.0, q_def_clav, -20.0);
        // Same arm direction as bind, only the clavicle is already protracted: no backward pull.
        let q_arm_same_dir = q_protracted
            .conj()
            .mul(q_def_clav.mul(q_def_arm))
            .normalize();
        let angles = clavicle_correction_angles_deg(
            hash,
            q_protracted,
            q_arm_same_dir,
            q_def_clav,
            q_def_arm,
        )
        .unwrap();
        assert_eq!(angles, (0.0, 0.0));
        assert_eq!(
            protract_clavicle(hash, q_protracted, q_arm_same_dir, q_def_clav, q_def_arm),
            q_protracted
        );

        // Even with a forward arm, an already-protracted clavicle must never be rotated backward.
        let q_arm_forward = arm_local_for_world_dir(q_protracted, Vec3::new(0.0, 1.0, 0.0));
        let (prot, elev) = clavicle_correction_angles_deg(
            hash,
            q_protracted,
            q_arm_forward,
            q_def_clav,
            q_def_arm,
        )
        .unwrap();
        assert!((0.0..=CLAVICLE_MAX_PROTRACTION_DEG).contains(&prot), "prot={prot}");
        assert!((0.0..=CLAVICLE_MAX_ELEVATION_DEG).contains(&elev), "elev={elev}");
        let q_corr = protract_clavicle(
            hash,
            q_protracted,
            q_arm_forward,
            q_def_clav,
            q_def_arm,
        );
        // Mirrored azimuth must move forward (increase), never backward.
        let side = 1.0f32;
        let v_anim = q_protracted.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        let v_corr = q_corr.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        assert!(
            wrap_clavicle_deg(
                clavicle_azimuth_deg(v_corr, side) - clavicle_azimuth_deg(v_anim, side)
            ) >= -1e-4
        );
    }

    #[test]
    fn clavicle_correction_respects_angular_limits_and_keeps_differences() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        let mut previous = -1.0f32;
        for retract in [15.0f32, 30.0, 60.0, 120.0] {
            let q_clav = mr1_depressed_clavicle(
                1.0,
                mr1_retracted_clavicle(1.0, q_def_clav, retract),
                80.0,
            );
            let q_arm = arm_local_for_world_dir(q_clav, Vec3::new(0.0, 1.0, 0.0));
            let (prot, elev) = clavicle_correction_angles_deg(
                hash, q_clav, q_arm, q_def_clav, q_def_arm,
            )
            .unwrap();
            assert!((0.0..=CLAVICLE_MAX_PROTRACTION_DEG).contains(&prot), "prot={prot}");
            assert!((0.0..=CLAVICLE_MAX_ELEVATION_DEG).contains(&elev), "elev={elev}");
            assert!(elev <= CLAVICLE_MAX_ELEVATION_DEG + 1e-6);
            assert!(prot > previous, "progressive saturation must preserve ordering: {previous} -> {prot}");
            previous = prot;
        }
    }

    #[test]
    fn clavicle_correction_is_finite_normalized_and_preserves_invalid_or_other_bones() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(1.0);
        for retract in [-60.0f32, 0.0, 10.0, 45.0, 179.0, 200.0] {
            let q_clav = mr1_retracted_clavicle(1.0, q_def_clav, retract);
            let q_corr = protract_clavicle(hash, q_clav, q_def_arm, q_def_clav, q_def_arm);
            assert!(q_corr.x.is_finite() && q_corr.y.is_finite() && q_corr.z.is_finite() && q_corr.w.is_finite());
            let n2 = q_corr.x * q_corr.x + q_corr.y * q_corr.y + q_corr.z * q_corr.z + q_corr.w * q_corr.w;
            assert!((n2 - 1.0).abs() < 1e-5, "norm^2={n2} retract={retract}");
        }
        // Invalid quaternion data: preserve original pose untouched.
        let q_orig = mr1_retracted_clavicle(1.0, q_def_clav, 15.0);
        let nan = Quat::new(f32::NAN, 0.0, 0.0, 1.0);
        assert_eq!(protract_clavicle(hash, q_orig, nan, q_def_clav, q_def_arm), q_orig);
        assert_eq!(protract_clavicle(hash, q_orig, q_def_arm, Quat::new(0.0, 0.0, 0.0, 0.0), q_def_arm), q_orig);
        assert!(clavicle_correction_delta(hash, q_orig, nan, q_def_clav, q_def_arm).is_none());

        // Other bones are never touched.
        for other in ["SKEL_Spine6", "SKEL_L_UpperArm", "SKEL_L_Scapula", "RB_L_Shoulder01"] {
            let h = joaat32(other);
            let q_corr = protract_clavicle(h, q_orig, q_def_arm, q_def_clav, q_def_arm);
            assert_eq!(q_corr, q_orig, "other bone {other} modified");
            assert!(clavicle_correction_delta(h, q_orig, q_def_arm, q_def_clav, q_def_arm).is_none());
        }
    }

    #[test]
    fn clavicle_correction_has_no_frame_accumulation() {
        let (hash, _, q_def_clav, q_def_arm) = mr1_clavicle_rig(-1.0);
        let q_orig = mr1_retracted_clavicle(-1.0, q_def_clav, 18.0);
        let first = protract_clavicle(hash, q_orig, q_def_arm, q_def_clav, q_def_arm);
        for _ in 0..5 {
            let again = protract_clavicle(hash, q_orig, q_def_arm, q_def_clav, q_def_arm);
            assert_eq!(first, again);
        }
        // A different pose in between must not leak state into the next call.
        let _ = protract_clavicle(hash, q_def_clav, q_def_arm, q_def_clav, q_def_arm);
        assert_eq!(
            protract_clavicle(hash, q_orig, q_def_arm, q_def_clav, q_def_arm),
            first
        );
        let v0 = q_orig.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        let v1 = first.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
        assert!(v1.y > v0.y);
    }

    #[test]
    fn breast_spring_bounces_and_settles_cleanly() {
        let mut side = BreastSpringSide::new();
        // Drive an upward/downward cyclic thrust at ~2 Hz for 1 s, verify measurable bounce within clamp.
        let mut peak_full_x = 0.0f32;
        let mut peak_mid_x = 0.0f32;
        for step in 0..60 {
            let t = (step as f32) / 60.0;
            let drive = Vec3::new((2.0 * std::f32::consts::PI * 2.0 * t).sin() * 8.0, 0.0, 0.0);
            side.step(drive, 1.0 / 60.0, 14.5, 0.23, 18.5, 0.20);
            peak_full_x = peak_full_x.max(side.full_x.x.abs());
            peak_mid_x = peak_mid_x.max(side.mid_x.x.abs());
        }
        assert!(peak_full_x > 0.008 && peak_full_x <= 0.024, "peak_full_x={peak_full_x}");
        assert!(peak_mid_x > 0.004 && peak_mid_x <= 0.014, "peak_mid_x={peak_mid_x}");

        // Release driving force and verify damped settling near zero.
        for _ in 0..180 {
            side.step(Vec3::ZERO, 1.0 / 60.0, 14.5, 0.23, 18.5, 0.20);
        }
        assert!(side.full_x.x.abs() < 1e-3, "settled full_x={:?}", side.full_x);
        assert!(side.mid_x.x.abs() < 1e-3, "settled mid_x={:?}", side.mid_x);
    }

    #[test]
    fn butt_spring_bounces_and_settles_cleanly() {
        let mut cheek = ButtSpringSide::new();
        let mut peak_y = 0.0f32;
        for step in 0..60 {
            let t = (step as f32) / 60.0;
            let drive = Vec3::new(0.0, (2.0 * std::f32::consts::PI * 2.0 * t).sin() * 9.0, 0.0);
            cheek.step(drive, 1.0 / 60.0, 13.4, 0.24);
            peak_y = peak_y.max(cheek.x.y.abs());
        }
        assert!(peak_y > 0.008 && peak_y <= 0.020, "peak_y={peak_y}");
        for _ in 0..180 {
            cheek.step(Vec3::ZERO, 1.0 / 60.0, 13.4, 0.24);
        }
        assert!(cheek.x.y.abs() < 1e-3, "settled butt x={:?}", cheek.x);
    }

    #[test]
    fn wrist_twist_x_decomposition_is_exact() {
        let ax_x = Vec3::new(1.0, 0.0, 0.0);
        let ax_z = Vec3::new(0.0, 0.0, 1.0);
        for deg in [-85.0f32, -45.0, 0.0, 35.0, 78.0] {
            let q_pure = Quat::from_axis_angle(ax_x, deg.to_radians());
            let got = extract_twist_x_rad(q_pure).to_degrees();
            assert!((got - deg).abs() < 1e-3, "pure twist {deg} != {got}");
            // Combined swing (around Z) * twist (around X)
            let q_combo = Quat::from_axis_angle(ax_z, 30.0f32.to_radians()).mul(q_pure).normalize();
            let got_combo = extract_twist_x_rad(q_combo).to_degrees();
            assert!((got_combo - deg).abs() < 0.25, "combo twist {deg} != {got_combo}");
        }
    }

    #[test]
    fn oral_mouth_lock_quat_aligns_shaft_to_target_within_tenth_mm() {
        let from = Vec3::new(0.16, 0.98, 0.0).normalize();
        let to = Vec3::new(-0.08, 0.97, 0.14).normalize();
        let dq = quat_from_to_clamped(from, to, 28.0f32.to_radians());
        let aimed = dq.rotate_vec(from);
        let err = aimed.sub(to).len_sq().sqrt();
        assert!(err < 1e-4, "aim err={err}");

        // Antiparallèle : axe perpendiculaire déterministe, rotation complète à PI.
        let back = quat_from_to_clamped(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0), std::f32::consts::PI);
        let err_back = back.rotate_vec(Vec3::new(0.0, 1.0, 0.0)).sub(Vec3::new(0.0, -1.0, 0.0)).len_sq().sqrt();
        assert!(err_back < 1e-4, "antiparallel aim err={err_back}");
    }

    #[test]
    fn aim_base_quat_preorients_shaft_with_weight() {
        let raw = Quat::IDENTITY;
        let target = Vec3::new(0.0978, 0.9771, 0.1890).normalize();
        let aimed = aim_base_quat(raw, target, 1.0);
        let err = aimed.rotate_vec(Vec3::new(1.0, 0.0, 0.0)).sub(target).len_sq().sqrt();
        assert!(err < 1e-4, "aimed shaft err={err}");
        // Poids nul : orientation squelette brute inchangée.
        let unchanged = aim_base_quat(raw, target, 0.0);
        assert!(unchanged.rotate_vec(Vec3::new(1.0, 0.0, 0.0)).sub(Vec3::new(1.0, 0.0, 0.0)).len_sq().sqrt() < 1e-6);
        // Cible dégénérée : aucune rotation.
        let tiny = aim_base_quat(raw, Vec3::ZERO, 1.0);
        assert!(tiny.rotate_vec(Vec3::new(1.0, 0.0, 0.0)).sub(Vec3::new(1.0, 0.0, 0.0)).len_sq().sqrt() < 1e-6);
    }

    #[derive(serde::Deserialize)]
    struct ReplayProbe {
        mouth: Vec<ReplayMouth>,
    }

    #[derive(serde::Deserialize)]
    struct ReplayMouth {
        time_s: f64,
        value: ReplayMouthValue,
    }

    #[derive(serde::Deserialize)]
    struct ReplayMouthValue {
        target_head: [f32; 3],
        jaw_head: [f32; 3],
        target_world: [f32; 3],
    }

    #[derive(serde::Deserialize)]
    struct ReplayConfig {
        chain_ik: ReplayChainIk,
    }

    #[derive(serde::Deserialize)]
    struct ReplayChainIk {
        mouth_offset_up_m: f32,
        mouth_offset_fwd_m: f32,
        mouth_pitch_deg: f32,
        channel_radius_m: f32,
        base_aim_weight: f32,
        solver: toml::Value,
        face: crate::oral_addon::chain_ik::FaceRanges,
    }

    struct ReplayStatics {
        head: i32,
        open_bits: u32,
        valid: bool,
    }

    impl ReplayStatics {
        fn arm() -> Self {
            let saved = Self {
                head: ACTOR_HEAD_IDX[1].swap(0, Ordering::AcqRel),
                open_bits: ORAL_MOUTH_OPEN_BITS.swap(0.5f32.to_bits(), Ordering::AcqRel),
                valid: ORAL_MOUTH_TARGET_VALID.swap(false, Ordering::AcqRel),
            };
            clear_oral_mouth_target();
            saved
        }
    }

    impl Drop for ReplayStatics {
        fn drop(&mut self) {
            ACTOR_HEAD_IDX[1].store(self.head, Ordering::Release);
            ORAL_MOUTH_OPEN_BITS.store(self.open_bits, Ordering::Release);
            clear_oral_mouth_target();
            ORAL_MOUTH_TARGET_VALID.store(self.valid, Ordering::Release);
        }
    }

    #[test]
    fn local_channel_tracks_rotated_head_and_positive_pitch() {
        let head = Quat::from_axis_angle(Vec3::new(0.,1.,0.), 1.2);
        let raw = Vec3::new(0.1, 0.2, 0.3);
        let (entry, channel) = calibrated_channel(raw, head, [0.012, 0.005, 10.]);
        let up = head.rotate_vec(Vec3::new(1.,0.,0.));
        let forward = head.rotate_vec(Vec3::new(0.,1.,0.));
        assert!((entry.sub(raw).dot(up) - 0.012).abs() < 1e-6);
        assert!((entry.sub(raw).dot(forward) - 0.005).abs() < 1e-6);
        let axis = channel.rotate_vec(Vec3::new(1.,0.,0.));
        assert!(axis.dot(up) > 0.17 && axis.dot(forward) < -0.98);
    }

    #[test]
    fn oral_probe_replay_keeps_target_and_tip_contained_through_withdrawal() {
        // Optional local capture fixture: game captures are not shipped with the source tree.
        // Set VISF_ORAL_PROBE_JSON to an `oral_probe.json` recorded with the telemetry capture
        // profile (enabled = true, probe_only = true) to replay the validated withdrawal cycle.
        let Some(probe_path) = std::env::var_os("VISF_ORAL_PROBE_JSON").map(std::path::PathBuf::from)
        else {
            eprintln!("oral_probe replay skipped: VISF_ORAL_PROBE_JSON is not set");
            return;
        };
        let raw = std::fs::read_to_string(&probe_path)
            .unwrap_or_else(|e| panic!("lecture {}: {e}", probe_path.display()));
        let probe: ReplayProbe = serde_json::from_str(&raw).expect("sonde JSON valide");

        let mut config: ReplayConfig =
            toml::from_str(include_str!("../../../config.toml")).expect("config.toml valide");
        assert_eq!(config.chain_ik.solver["curvature_smooth"].as_float(), Some(0.35));
        check_oral_replay(&probe, &config, 0.75, 0.022);
        config.chain_ik.solver["curvature_smooth"] = 0.50.into();
        check_oral_replay(&probe, &config, 0.55, 0.004);
    }

    fn check_oral_replay(probe: &ReplayProbe, config: &ReplayConfig, share_limit: f32, radial_limit: f32) {
        use crate::oral_addon::chain_ik;
        assert_eq!(config.chain_ik.base_aim_weight, 1.0);
        let mut solver = chain_ik_solver::Solver::default();
        solver
            .configure(&toml::to_string(&config.chain_ik.solver).unwrap())
            .unwrap();

        // Les 21 premières lignes sont la transition de démarrage/fondu ; le cycle oral stable
        // (insertion + retrait) commence ensuite.
        let start = 21usize;
        assert!(probe.mouth.len() > start + 32, "sonde trop courte");
        let stable = &probe.mouth[start..];
        assert_eq!(stable.len(), 245);
        // Repères dentaires SKEL_Head : incisives hautes -4.3 mm, basses -44 mm.
        for sample in &probe.mouth {
            let [x,y,z] = sample.value.target_head;
            let [jx,jy,_] = sample.value.jaw_head;
            assert!(jx > x && y > jy && (x + 0.022).abs() < 1e-5 && (y - 0.088).abs() < 1e-5);
            let up = config.chain_ik.mouth_offset_up_m;
            let (shift, q) = calibrated_channel(Vec3::new(x,y,z), Quat::IDENTITY, [up,0.,0.]);
            assert!(shift.x > x && shift.x < -0.0043 && shift.x > -0.044);
            assert!((shift.x - x - up).abs() < 1e-6 && shift.y == y && shift.z == z);
            assert!(q.rotate_vec(Vec3::new(1.,0.,0.)).y < -0.999);
        }

        let n = stable.len() as f64;
        let mut mean = [0.0f64; 3];
        for row in stable {
            for k in 0..3 {
                mean[k] += row.value.target_world[k] as f64 / n;
            }
        }
        let mut cov = [[0.0f64; 3]; 3];
        for row in stable {
            let d = std::array::from_fn::<f64, 3, _>(|k| row.value.target_world[k] as f64 - mean[k]);
            for i in 0..3 {
                for j in 0..3 {
                    cov[i][j] += d[i] * d[j] / n;
                }
            }
        }
        let mut axis64 = [1.0f64, 0.3, 0.1];
        for _ in 0..128 {
            let next = std::array::from_fn::<f64, 3, _>(|i| (0..3).map(|j| cov[i][j] * axis64[j]).sum());
            let len = next.iter().map(|v| v * v).sum::<f64>().sqrt();
            axis64 = next.map(|v| v / len);
        }
        if axis64[1] < 0.0 {
            axis64 = axis64.map(|v| -v);
        }
        let axis = Vec3::new(axis64[0] as f32, axis64[1] as f32, axis64[2] as f32).normalize();
        // Base déterministe synthétique : ~10.5 cm derrière la bouche moyenne stable.
        let d0 = 0.105f32;
        let base_w = Vec3::new(
            mean[0] as f32 - axis.x * d0,
            mean[1] as f32 - axis.y * d0,
            mean[2] as f32 - axis.z * d0,
        );

        // Squelette factice acteur 1 : 1 os (tête) au slot objet 0.
        let mut skel = vec![0u8; 0x200];
        let mut buf = vec![0u8; 0x100];
        skel[..8].copy_from_slice(&(buf.as_ptr() as usize).to_ne_bytes());
        skel[0x1d4..0x1d8].copy_from_slice(&1i32.to_ne_bytes());
        skel[0x1d8..0x1dc].copy_from_slice(&1i32.to_ne_bytes());
        // `buf + 1*0x60 + 0x30` = table de remap ; os 0 -> slot 0.
        buf[0x90..0x92].copy_from_slice(&0i16.to_ne_bytes());
        let skel_ptr = skel.as_ptr() as usize;

        let actor = ActorPoseSlot {
            upper: UpperRig::default(),
            ped: 0,
            skel: skel_ptr,
            clip: ActorClip {
                root_offset: Vec3::ZERO,
                root_yaw: 0.0,
                rig_kind: 0,
                tracks: Vec::new(),
            },
            resolved: Vec::new(),
            prev_clip: None,
            prev_resolved: Vec::new(),
            prev_root_offset: Vec3::ZERO,
            prev_root_yaw: 0.0,
            penis_bones: Vec::new(),
            breast_rig: [None, None],
            butt_rig: ButtRig::empty(),
            limb_helpers: LimbHelperRig {
                digits: DigitRig::default(),
                rolls: Vec::new(),
                contacts: ContactRig::resolve(0),
                wrists: [None, None],
                feet: [None, None],
                scapulae: [None, None],
                shoulders: [None, None],
                reset_helpers: Vec::new(),
            },
            oral_rig: OralMouthRig::empty(),
            nudge_xyz: Vec3::ZERO,
            nudge_yaw: 0.0,
        };
        let driver = DriverState {
            base_anchor: Vec3::ZERO,
            base_anchor_yaw: 0.0,
            scene_offset: Vec3::ZERO,
            scene_yaw_offset: 0.0,
            anchor: Vec3::ZERO,
            anchor_yaw: 0.0,
            prev_stage_lift_z: 0.0,
            stage_lift_z: 0.0,
            fps: 30.0,
            frame_count: 1,
            looping: true,
            time_secs: 0.0,
            prev_cursor: (0, 0, 0.0),
            blend: 1.0,
            blend_duration: 0.35,
            stage_penis_bend_deg: 0.0,
            penis_bend_deg: 0.0,
            prev_oral_mouth_open: 1.0,
            oral_mouth_open: 1.0,
            oral_role: OralRole::FemaleToMale,
            last_dt_secs: 1.0 / 30.0,
            sim_frame: 0,
            breast_phys: BreastPhysicsState::new(),
            butt_phys: ButtPhysicsState::new(),
            actors: [None, Some(actor)],
        };

        let head_local = Vec3::new(-0.022, 0.088, 0.0);
        let hq = quat_from_to_clamped(
            Vec3::new(0.0, -1.0, 0.0),
            axis,
            std::f32::consts::PI,
        );
        let _restore = ReplayStatics::arm();

        let mut min_tip = f32::INFINITY;
        let mut max_tip = f32::NEG_INFINITY;
        let mut min_jaw = f32::INFINITY;
        let mut max_jaw = f32::NEG_INFINITY;
        let mut min_open = f32::INFINITY;
        let mut max_open = f32::NEG_INFINITY;
        let mut min_depth = f32::INFINITY;
        let mut max_depth = f32::NEG_INFINITY;
        let mut peak = 0f32;
        let mut lip_error = 0f32;
        let mut share = 0f32;
        let mut min_engagement = 1f32;
        let mut withdrawal_frames = 0usize;
        let mut prev_ticks = 0u64;
        let mut prev_target = Vec3::new(
            probe.mouth[start - 1].value.target_world[0],
            probe.mouth[start - 1].value.target_world[1],
            probe.mouth[start - 1].value.target_world[2],
        );

        for (offset, row) in stable.iter().enumerate() {
            let frame_idx = start + offset;
            let target_world = Vec3::new(
                row.value.target_world[0],
                row.value.target_world[1],
                row.value.target_world[2],
            );
            let moving_out = target_world.sub(prev_target).dot(axis) > 0.0;
            // Retrait : force la porte d'ouverture stock à zéro ; l'ancien code effaçait la cible
            // et réinitialisait le solveur ici. Le nouveau doit rester valide et continu.
            let open: f32 = if moving_out { 0.0 } else { 1.0 };
            if moving_out {
                withdrawal_frames += 1;
            }
            ORAL_MOUTH_OPEN_BITS.store(open.to_bits(), Ordering::Release);
            prev_target = target_world;

            let ht = target_world.sub(hq.rotate_vec(head_local));
            for (k, v) in [hq.x, hq.y, hq.z, hq.w].into_iter().enumerate() {
                buf[0x60 + k * 4..0x60 + k * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            }
            for (k, v) in [ht.x, ht.y, ht.z].into_iter().enumerate() {
                buf[0x70 + k * 4..0x70 + k * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            }
            unsafe { publish_oral_mouth_target(skel_ptr, &driver) };
            assert!(
                ORAL_MOUTH_TARGET_VALID.load(Ordering::Acquire),
                "frame {frame_idx}: cible bouche invalidée pendant le cycle (open={open})"
            );

            let mouth_w = Vec3::new(
                f32::from_bits(ORAL_MOUTH_TARGET_W[0].load(Ordering::Relaxed)),
                f32::from_bits(ORAL_MOUTH_TARGET_W[1].load(Ordering::Relaxed)),
                f32::from_bits(ORAL_MOUTH_TARGET_W[2].load(Ordering::Relaxed)),
            );
            let mouth_q_w = Quat::new(
                f32::from_bits(ORAL_MOUTH_TARGET_Q[0].load(Ordering::Relaxed)),
                f32::from_bits(ORAL_MOUTH_TARGET_Q[1].load(Ordering::Relaxed)),
                f32::from_bits(ORAL_MOUTH_TARGET_Q[2].load(Ordering::Relaxed)),
                f32::from_bits(ORAL_MOUTH_TARGET_Q[3].load(Ordering::Relaxed)),
            )
            .normalize();
            assert!(
                mouth_w.dist(target_world) < 2e-4,
                "frame {frame_idx}: mouth_w publié {:?} != sonde {:?}",
                mouth_w,
                target_world
            );
            let (entrance, channel) = calibrated_channel(mouth_w.sub(base_w), mouth_q_w, [
                config.chain_ik.mouth_offset_up_m, config.chain_ik.mouth_offset_fwd_m,
                config.chain_ik.mouth_pitch_deg,
            ]);
            let aimed = aim_base_quat(
                Quat::IDENTITY,
                entrance,
                config.chain_ik.base_aim_weight,
            );
            let dt = if offset == 0 {
                1.0 / 30.0
            } else {
                (row.time_s - stable[offset - 1].time_s).max(1e-3) as f32
            };
            solver.step(
                dt,
                chain_ik_solver::Input {
                    base: chain_ik::vec3(Vec3::ZERO),
                    rotation: chain_ik::quat(aimed),
                    linear_accel: chain_ik::vec3(Vec3::ZERO),
                    angular_accel: chain_ik::vec3(Vec3::ZERO),
                    entrance: chain_ik::vec3(entrance),
                    channel_rotation: chain_ik::quat(channel),
                    channel_radius_m: config.chain_ik.channel_radius_m,
                    valid: [true; 6],
                },
            );
            let ticks = solver.ticks();
            assert!(
                ticks > prev_ticks,
                "frame {frame_idx}: solveur réinitialisé (ticks {ticks} <= {prev_ticks})"
            );
            prev_ticks = ticks;
            let solved = solver.transforms().copied().expect("pose résolue");
            let tip = Vec3::new(solved[5].pos[0], solved[5].pos[1], solved[5].pos[2]);
            let tip_mouth_m = tip.dist(entrance);
            let pts = solved.map(|t| chain_ik_solver::Vec3::from_array(t.pos));
            let axis_in = chain_ik::quat(channel) * chain_ik_solver::Vec3::X;
            let mut crossed = false;
            for pair in pts.windows(2) {
                let v = pair[0] - chain_ik::vec3(entrance);
                let seg = pair[1] - pair[0];
                let t = -v.dot(axis_in) / seg.dot(axis_in);
                if (0.0..=1.0).contains(&t) {
                    crossed = true;
                    let radial = (v + t * seg).length();
                    assert!(radial <= config.chain_ik.channel_radius_m, "frame {frame_idx}: {radial}");
                    lip_error = lip_error.max(radial);
                }
            }
            assert!(crossed, "frame {frame_idx}: aucune traversée du plan");
            let angles: [f32; 4] = std::array::from_fn(|i| {
                (pts[i+1]-pts[i]).angle_between(pts[i+2]-pts[i+1]).to_degrees()
            });
            let largest = angles.into_iter().fold(0f32, f32::max);
            let total = angles.iter().sum::<f32>();
            peak = peak.max(largest);
            if total > 2.0 {
                share = share.max(largest / total);
            }
            assert_eq!(solver.metrics().engagement, 1.0, "frame {frame_idx}");
            min_engagement = min_engagement.min(solver.metrics().engagement);
            assert!(tip_mouth_m.is_finite(), "frame {frame_idx}: tip_mouth non fini");
            let outputs = *solver.cached_outputs();
            let jaw_y = config.chain_ik.face.jaw_y(outputs.primary_open).clamp(-1.4, 0.0);
            let depth = solver.metrics().depth_m;
            min_tip = min_tip.min(tip_mouth_m);
            max_tip = max_tip.max(tip_mouth_m);
            min_jaw = min_jaw.min(jaw_y);
            max_jaw = max_jaw.max(jaw_y);
            min_open = min_open.min(outputs.primary_open);
            max_open = max_open.max(outputs.primary_open);
            min_depth = min_depth.min(depth);
            max_depth = max_depth.max(depth);
        }

        eprintln!(
            "ORAL_REPLAY frames={} withdrawal_frames={} tip_mouth_m={:.4}..{:.4} jaw_y={:.3}..{:.3} primary_open={:.3}..{:.3} depth_m={:.4}..{:.4} ticks={}",
            stable.len(),
            withdrawal_frames,
            min_tip,
            max_tip,
            min_jaw,
            max_jaw,
            min_open,
            max_open,
            min_depth,
            max_depth,
            prev_ticks,
        );

        eprintln!("BEND lip_error={lip_error} peak={peak} share={share} min_engagement={min_engagement}");
        let limit = config.chain_ik.solver["max_joint_bend_deg"].as_float().unwrap() as f32;
        assert!(peak > 1.0 && peak <= (limit + 0.01).min(18.5));
        assert!(share < share_limit, "share {share} >= {share_limit}");
        assert!(lip_error <= radial_limit, "écart au plan des lèvres {lip_error}");
        assert!(min_engagement == 1.0 && min_open >= 0.35);
        assert!(withdrawal_frames > 20, "le cycle doit inclure des frames de retrait");
        assert!(
            min_tip > 0.02 && max_tip < 0.13,
            "tip_mouth_m hors enveloppe : {min_tip:.4}..{max_tip:.4}"
        );
        assert!(
            max_jaw <= config.chain_ik.face.jaw_y_closed + 1e-4 && min_jaw >= config.chain_ik.face.jaw_y_open - 1e-4,
            "jaw_y hors plage configurée : {min_jaw:.3}..{max_jaw:.3}"
        );
        assert!(
            min_jaw < -0.80,
            "ouverture de mâchoire insuffisante : min jaw_y={min_jaw:.3}"
        );
    }

    #[test]
    fn groom_tracker_suppresses_while_active_and_resets_once_on_exit() {
        clear_groom_tables();
        // Jason has ~16 strand-hair grooms; verify actor 0 can never crowd out actor 1's 6 grooms!
        for i in 0..18usize {
            track_active_groom(0, 0x2796_E0000 + i * 0x100);
        }
        let g1 = 0x2796_E70C8usize;
        let g2 = 0x2796_E83A0usize;
        let other = 0x2796_FFFF0usize;

        track_active_groom(1, g1);
        track_active_groom(1, g1); // idempotent duplicate
        track_active_groom(1, g2);
        assert_eq!(active_groom_count(0), 18);
        assert_eq!(active_groom_count(1), 2);
        assert_eq!(find_active_groom_actor(0x2796_E0000), Some(0));
        assert_eq!(find_active_groom_actor(g1), Some(1));
        assert_eq!(find_active_groom_actor(g2), Some(1));
        assert_eq!(find_active_groom_actor(other), None);

        arm_post_exit_groom_resets();
        assert_eq!(find_active_groom_actor(g1), None);
        assert_eq!(find_active_groom_actor(g2), None);

        // Exactly one reset per previously active groom, zero for unrelated grooms.
        assert!(take_reset_groom(g1));
        assert!(!take_reset_groom(g1));
        assert!(take_reset_groom(g2));
        assert!(!take_reset_groom(g2));
        assert!(take_reset_groom(0x2796_E0000));
        assert!(!take_reset_groom(other));
    }

    #[test]
    fn stage_floor_lift_only_lifts_deep_lying_poses() {
        use crate::pack::{ActorClip, BoneTrack};
        let make_clip = |off_z: f32, root_z: f32| ActorClip {
            root_offset: Vec3::new(0.0, 0.0, off_z),
            root_yaw: 0.0,
            rig_kind: 0,
            tracks: vec![BoneTrack {
                bone_hash: joaat32("SKEL_ROOT"),
                rot: None,
                trans: Some(vec![Vec3::new(0.0, 0.0, root_z)]),
            }],
        };
        // Standing & kneeling poses stay at 0.0 lift so feet/knees stay planted on floor.
        assert_eq!(compute_stage_floor_lift_z(&[make_clip(0.128, -0.084), make_clip(0.088, -0.090)]), 0.0);
        assert_eq!(compute_stage_floor_lift_z(&[make_clip(0.100, -0.084), make_clip(0.058, -0.762)]), 0.0);
        assert_eq!(compute_stage_floor_lift_z(&[make_clip(0.061, -0.517), make_clip(0.005, -0.549)]), 0.0);

        // Deep lying poses (Missionary, Cowgirl, Prone) get exact anatomical floor-clearance lift.
        let miss = compute_stage_floor_lift_z(&[make_clip(0.101, -0.738), make_clip(-0.039, -0.824)]);
        assert!((miss - 0.103).abs() < 0.002, "missionary lift={miss}");
        let cowgirl = compute_stage_floor_lift_z(&[make_clip(-0.071, -0.837), make_clip(0.044, -0.670)]);
        assert!((cowgirl - 0.148).abs() < 0.002, "cowgirl lift={cowgirl}");
        let prone = compute_stage_floor_lift_z(&[make_clip(0.029, -0.743), make_clip(-0.013, -0.903)]);
        assert!((prone - 0.156).abs() < 0.002, "prone lift={prone}");
    }

    #[test]
    fn clavicle_axis_convention_is_valid_on_fr1() {
        let mut protractions = [0.0f32; 2];
        let mut elevations = [0.0f32; 2];
        let mut dirs = [Vec3::ZERO; 2];
        for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
            let s = if side > 0.0 { "L" } else { "R" };
            let hash = if side > 0.0 { 4217502645 } else { 2972730844 };
            let q_def_clav = fr1_bind_quat(&format!("SKEL_{s}_Clavicle"));
            let q_def_arm = fr1_bind_quat(&format!("SKEL_{s}_UpperArm"));
            // FR1 bind must also need zero correction.
            let bind_angles = clavicle_correction_angles_deg(
                hash,
                q_def_clav,
                q_def_arm,
                q_def_clav,
                q_def_arm,
            )
            .unwrap();
            assert!(bind_angles.0.abs() < 1e-4 && bind_angles.1.abs() < 1e-4);
            // Same Spine6 retraction/depression axes as MR1 must recover forward + up on FR1.
            let q_anim = Quat::from_axis_angle(Vec3::new(0.0, -side, 0.0), 12.0_f32.to_radians())
                .mul(Quat::from_axis_angle(
                    Vec3::new(side, 0.0, 0.0),
                    15.0_f32.to_radians(),
                ))
                .mul(q_def_clav)
                .normalize();
            let angles =
                clavicle_angles_deg(hash, q_anim, q_def_arm, q_def_clav, q_def_arm).unwrap();
            assert!(angles.retraction_deg > 10.0, "FR1 {s}: ret={}", angles.retraction_deg);
            assert!(angles.depression_deg > 8.0, "FR1 {s}: dep={}", angles.depression_deg);
            assert!(angles.protraction_deg > 1.0, "FR1 {s}: prot={}", angles.protraction_deg);
            assert!(angles.elevation_deg > 0.5, "FR1 {s}: elev={}", angles.elevation_deg);
            let q_corr =
                protract_clavicle(hash, q_anim, q_def_arm, q_def_clav, q_def_arm);
            let v_anim = q_anim.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
            let v_corr = q_corr.rotate_vec(Vec3::new(1.0, 0.0, 0.0));
            assert!(v_corr.y > v_anim.y, "FR1 {s}: protraction must move forward");
            assert!(v_corr.x > v_anim.x, "FR1 {s}: elevation must move up");
            assert_quat_unit(q_corr);
            protractions[i] = angles.protraction_deg;
            elevations[i] = angles.elevation_deg;
            dirs[i] = v_corr;
        }
        assert!((protractions[0] - protractions[1]).abs() < 1e-4);
        assert!((elevations[0] - elevations[1]).abs() < 1e-4);
        assert!((dirs[0].x - dirs[1].x).abs() < 1e-5);
        assert!((dirs[0].y - dirs[1].y).abs() < 1e-5);
        assert!((dirs[0].z + dirs[1].z).abs() < 1e-5);
    }

    #[test]
    fn scapula_and_shoulder_helpers_scale_and_reparent_clavicle_delta() {
        let (hash, q_def_clav, q_def_arm, sample) = mr1_arm_scenario(1.0, 16.0, 12.0);
        let comp = solve_arm_compensation(hash, sample, q_def_clav, q_def_arm).unwrap();
        let delta = comp.clavicle_delta;
        let full_deg = quat_angle_rad(delta).to_degrees();
        assert!(full_deg > 1.0, "full delta must be non-trivial: {full_deg}");

        let scap_scaled = scaled_quat_delta(delta, SCAPULA_PROTRACTION_FRACTION);
        assert_quat_unit(scap_scaled);
        assert!(
            (quat_angle_rad(scap_scaled).to_degrees() - full_deg * SCAPULA_PROTRACTION_FRACTION)
                .abs()
                < 1e-3
        );
        let shoulder_scaled = scaled_quat_delta(delta, SHOULDER_HELPER_PROTRACTION_FRACTION);
        assert_quat_unit(shoulder_scaled);
        assert!(
            (quat_angle_rad(shoulder_scaled).to_degrees()
                - full_deg * SHOULDER_HELPER_PROTRACTION_FRACTION)
                .abs()
                < 1e-3
        );

        let q_parent =
            Quat::from_axis_angle(Vec3::new(0.3, 0.5, -0.2).normalize(), 0.7).normalize();
        let d_local = scapula_local_delta(ScapulaMode::DriveSpine6, q_parent, delta);
        assert_quat_unit(d_local);
        // Conjugation into the parent frame preserves the rotation angle and yields
        // `Q_parent * D_local == D_spine6 * Q_parent`.
        assert!((quat_angle_rad(d_local) - quat_angle_rad(scap_scaled)).abs() < 1e-4);
        let lhs = q_parent.mul(d_local).normalize();
        let rhs = scap_scaled.mul(q_parent).normalize();
        assert!(
            quat_angle_rad(lhs.mul(rhs.conj()).normalize()) < 1e-4,
            "scapula parent-frame conversion mismatch"
        );
        for mode in [
            ScapulaMode::InheritClavicle,
            ScapulaMode::BindOther,
            ScapulaMode::Missing,
        ] {
            assert_eq!(scapula_local_delta(mode, q_parent, delta), Quat::IDENTITY);
        }

        let sh_local = shoulder_local_delta(ShoulderHelperMode::DriveSpine6, q_parent, delta);
        assert_quat_unit(sh_local);
        assert!(
            (quat_angle_rad(sh_local).to_degrees()
                - full_deg * SHOULDER_HELPER_PROTRACTION_FRACTION)
                .abs()
                < 1e-3
        );
        let sh_lhs = q_parent.mul(sh_local).normalize();
        let sh_rhs = shoulder_scaled.mul(q_parent).normalize();
        assert!(quat_angle_rad(sh_lhs.mul(sh_rhs.conj()).normalize()) < 1e-4);
        for mode in [
            ShoulderHelperMode::BindInherited,
            ShoulderHelperMode::BindSpineDescendant,
            ShoulderHelperMode::BindOther,
        ] {
            assert_eq!(shoulder_local_delta(mode, q_parent, delta), Quat::IDENTITY);
        }

        // Parent-branch classification: Clavicle chain wins, Spine6 is only driven when not a
        // descendant of another driven shoulder helper.
        assert_eq!(classify_scapula_mode(true, true), ScapulaMode::InheritClavicle);
        assert_eq!(classify_scapula_mode(false, true), ScapulaMode::DriveSpine6);
        assert_eq!(classify_scapula_mode(false, false), ScapulaMode::BindOther);
        assert_eq!(
            classify_shoulder_mode(true, false, true, false),
            ShoulderHelperMode::BindInherited
        );
        assert_eq!(
            classify_shoulder_mode(false, true, true, false),
            ShoulderHelperMode::BindInherited
        );
        assert_eq!(
            classify_shoulder_mode(false, false, true, true),
            ShoulderHelperMode::BindSpineDescendant
        );
        assert_eq!(
            classify_shoulder_mode(false, false, true, false),
            ShoulderHelperMode::DriveSpine6
        );
        assert_eq!(
            classify_shoulder_mode(false, false, false, false),
            ShoulderHelperMode::BindOther
        );
    }

    #[test]
    fn object_transform_round_trips_into_rage_local_slot() {
        // Parent objet : rotation, translation et échelle non uniformes (base du pénis).
        let pq = Quat::from_axis_angle(Vec3::new(0.2, -0.5, 0.84).normalize(), 0.7);
        let pt = Vec3::new(1.5, -2.25, 0.75);
        let ps = Vec3::new(1.45, 1.15, 1.15);
        // Slot local d'origine à retrouver après l'aller-retour.
        let lq = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.9);
        let lt = Vec3::new(0.21, 0.0, -0.05);
        // Composition RAGE (même loi que `rebuild_object_matrices_range`) :
        // `q_obj = q_parent * q_local`, `t_obj = t_parent + R(q_parent) * (s_parent ⊙ t_local)`.
        let oq = pq.mul(lq).normalize();
        let ot = pt.add(pq.rotate_vec(Vec3::new(
            ps.x * lt.x,
            ps.y * lt.y,
            ps.z * lt.z,
        )));
        let (rq, rt) = local_from_object((pq, pt, ps), oq, ot);
        assert!(
            (rq.x - lq.x).abs() < 1e-5
                && (rq.y - lq.y).abs() < 1e-5
                && (rq.z - lq.z).abs() < 1e-5
                && (rq.w - lq.w).abs() < 1e-5,
            "q_local={rq:?} != {lq:?}"
        );
        assert!(
            (rt.x - lt.x).abs() < 1e-5
                && (rt.y - lt.y).abs() < 1e-5
                && (rt.z - lt.z).abs() < 1e-5,
            "t_local={rt:?} != {lt:?}"
        );

        // Écriture dans un slot local 48 o : seuls q/t bougent, `t_w`, l'échelle et `s_w` restent.
        let mut slot = [0u8; 0x30];
        let put = |slot: &mut [u8; 0x30], off: usize, vals: [f32; 4]| {
            for (i, v) in vals.iter().enumerate() {
                slot[off + i * 4..off + i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            }
        };
        put(&mut slot, 0x00, [0.0, 0.0, 0.0, 1.0]);
        put(&mut slot, 0x10, [9.0, 9.0, 9.0, 0.37]);
        put(&mut slot, 0x20, [1.02, 0.98, 1.04, -1.0]);
        unsafe { write_local_qt(slot.as_mut_ptr() as usize, rq, rt) };
        let read = |slot: &[u8; 0x30], off: usize| -> [f32; 4] {
            std::array::from_fn(|i| {
                f32::from_ne_bytes(slot[off + i * 4..off + i * 4 + 4].try_into().unwrap())
            })
        };
        let q = read(&slot, 0x00);
        let t = read(&slot, 0x10);
        assert!((q[0] - rq.x).abs() < 1e-6 && (q[3] - rq.w).abs() < 1e-6);
        assert!((t[0] - rt.x).abs() < 1e-6 && (t[2] - rt.z).abs() < 1e-6);
        assert_eq!(t[3], 0.37, "t_w (+0x1C) doit être préservé");
        assert_eq!(read(&slot, 0x20), [1.02, 0.98, 1.04, -1.0], "échelle locale et s_w intacts");
    }
}

#[cfg(test)]
mod contact_tests {
    use super::*;
    #[test]
    fn complete_actor_frame_zero_stores_eleventh_capsule() {
        let mut body = Body::default();
        let spine = [0., 0.08, 0.16, 0.24, 0.32, 0.38, 0.55, 0.43]
            .map(|z| Some((Quat::IDENTITY, Vec3::new(0., 0., z))));
        body.add_torso(spine, 1.);
        assert_eq!(body.iter().count(), 7); // four spine, pelvis, neck, head
        for (side, x) in [-0.09, 0.09].into_iter().enumerate() {
            body.add_thigh(side, Vec3::new(x, 0., 0.), Vec3::new(x, 0., -0.4), 1.);
        }
        assert_eq!(body.frame, 0);
        assert_eq!(body.iter().count(), 11);
        assert_eq!(body.iter().nth(10).unwrap().r, 0.096);
        assert_eq!(body.thighs.iter().flatten().count(), 2);
        assert!(body.iter().any(|c| c.r == 0.066));
    }

    #[test]
    fn full_body_rejects_excess_capsules_and_bounds_reads() {
        let mut b = Body::default();
        for i in 0..MAX_BODY_CAPSULES + 3 {
            b.add(Vec3::ZERO, Vec3::ONE, i as f32);
        }
        assert_eq!(b.len, 16);
        assert_eq!(b.iter().last().unwrap().r, 15.);
        b.add_thigh(usize::MAX, Vec3::ZERO, Vec3::ONE, 1.);
        b.add_thigh(0, Vec3::ZERO, Vec3::ONE, 1.);
        assert_eq!(b.thighs[0].unwrap().r, 0.085);
        assert_eq!(b.iter().count(), 16);
        b.len = usize::MAX;
        b.add(Vec3::ZERO, Vec3::ONE, 99.);
        assert_eq!(b.iter().count(), 16);
        assert_eq!(b.iter().last().unwrap().r, 15.);
    }

    #[test]
    fn invalid_digit_indices_and_empty_channels_are_safe() {
        let q = Quat::IDENTITY;
        assert_eq!(finger_pose(q, 1, usize::MAX, 0, FingerContact::default(), 1.).w, q.w);
        let hash = joaat32("SKEL_L_Finger11");
        let rb = ResolvedBone {
            reference: None, bone_hash: hash, track_idx: 0, bone_idx: 1,
            q_def: q, t_def: Vec3::ZERO, s_def: Vec3::ONE,
        };
        let mut clip = ActorClip {
            root_offset: Vec3::ZERO, root_yaw: 0., rig_kind: 0, tracks: Vec::new(),
        };
        let cursor = (usize::MAX, usize::MAX, 0.5);
        assert!(rb.sample_checked(&clip, cursor, None).0.is_none());
        clip.tracks.push(crate::pack::BoneTrack {
            bone_hash: hash, rot: Some(vec![]), trans: Some(vec![]),
        });
        assert!(rb.sample_checked(&clip, cursor, None).0.is_none());
        clip.tracks[0].rot = Some(vec![q]);
        assert_eq!(rb.sample_checked(&clip, cursor, None).0.unwrap().w, q.w);
    }

    fn arm() -> ArmChainState {
        ArmChainState {
            shoulder: Vec3::ZERO,
            elbow: Vec3::new(0.24, 0.18, 0.),
            wrist: Vec3::new(0.46, 0., 0.),
            hand_orientation: Quat::IDENTITY,
        }
    }
    #[test]
    fn wrist_and_palm_clear_self_or_partner() {
        let a = arm();
        let palm = Vec3::new(0.062, 0., 0.);
        for i in 0..2 {
            let mut bodies = [Body::default(); 2];
            bodies[i].add(
                Vec3::new(0.50, -0.09, -0.2),
                Vec3::new(0.50, -0.09, 0.2),
                0.105,
            );
            let goal = contact_goal(a, palm, &bodies, HandHistory::default(), 0.016, -1.).unwrap();
            let c = bodies[i].capsules[0];
            for (p, r) in [(goal.wrist, 0.026), (goal.wrist.add(palm), 0.035)] {
                assert!(p.dist(Vec3::new(0.50, -0.09, p.z)) >= c.r + r - 1e-5);
            }
            assert!(goal.elbow.y > 0.);
            let du = quat_from_to_clamped(a.elbow, goal.elbow, std::f32::consts::PI);
            let df = quat_from_to_clamped(
                a.wrist.sub(a.elbow),
                goal.wrist.sub(goal.elbow),
                std::f32::consts::PI,
            );
            let actual = du
                .rotate_vec(a.elbow)
                .add(df.rotate_vec(a.wrist.sub(a.elbow)));
            assert!(actual.dist(goal.wrist) < 1e-5);
        }
    }

    #[test]
    fn release_is_continuous_and_reach_preserves_lengths() {
        let a = arm();
        let mut h = HandHistory {
            offset: Vec3::new(0., 0.035, 0.),
            ..Default::default()
        };
        for _ in 0..15 {
            let g = contact_goal(a, Vec3::ZERO, &[Body::default(); 2], h, 0.016, -1.).unwrap();
            let next = g.wrist.sub(a.wrist);
            assert!(next.dist(h.offset) < 0.010 && next.len_sq() < h.offset.len_sq());
            assert!(g.pole.y > 0.);
            h.offset = next;
            h.pole = g.pole;
        }
        for d in [0.001, 0.35, 2.] {
            let g = reach(a.shoulder, a.elbow, a.wrist, Vec3::new(d, 0., 0.), h.pole).unwrap();
            assert!((g.elbow.dist(a.shoulder) - 0.30).abs() < 1e-5);
            assert!((g.elbow.dist(g.wrist) - a.elbow.dist(a.wrist)).abs() < 1e-5);
            assert!(g.elbow.y > 0.);
        }
    }

    #[test]
    fn mirrored_roll_preserves_bind_and_accounts_for_parent() {
        let axis = Vec3::new(1., 0., 0.);
        for sign in [-1., 1.] {
            let bind = Quat::from_axis_angle(Vec3::new(0., 1., 0.), sign * 0.7);
            let driver = BreastBoneDef {
                bone_idx: 1,
                q_def: bind,
                t_def: Vec3::ZERO,
                s_def: Vec3::ONE,
            };
            let twist = |v: f32| Quat::from_axis_angle(axis, v * sign);
            let mut link = RollLink {
                bone: driver,
                driver,
                axis,
                parent_bind: bind,
                parent_weight: 1.,
                weight: 0.25,
                bend: false,
                parent_bend: false,
            };
            let check = |q: Quat, r: Quat| {
                assert!(
                    q.rotate_vec(Vec3::new(0., 1., 0.))
                        .dist(r.rotate_vec(Vec3::new(0., 1., 0.)))
                        < 1e-5
                )
            };
            check(link.local(bind).unwrap(), bind);
            check(
                link.local(bind.mul(twist(1.))).unwrap(),
                twist(-0.75).mul(bind),
            );
            link.parent_weight = -1.;
            link.parent_bind = Quat::IDENTITY;
            check(
                link.local(bind.mul(twist(1.))).unwrap(),
                bind.mul(twist(0.25)),
            );
        }
    }

    #[test]
    fn capsule_axis_and_straight_arm_have_stable_fallbacks() {
        let c = Capsule {
            a: Vec3::ZERO,
            b: Vec3::new(0., 0., 1.),
            r: 0.1,
        };
        let p = Vec3::new(0., 0., 0.5);
        let push = c.push(p, 0.026, c.b);
        assert!(finite_vec(push) && push.len_sq() > 0.126 * 0.126);
        let pole = Vec3::new(0., 1., 0.);
        let g = reach(
            Vec3::ZERO,
            Vec3::new(0.3, 0., 0.),
            Vec3::new(0.55, 0., 0.),
            Vec3::new(0.53, 0., 0.),
            pole,
        )
        .unwrap();
        assert!(g.pole.dot(pole) > 0.999);
        assert!(
            contact_goal(
                arm(),
                Vec3::ZERO,
                &[Body::default(); 2],
                HandHistory::default(),
                0.016,
                -1.
            )
            .is_none()
        );
    }
    #[test]
    fn floor_wins_over_filter_and_displacement_budget() {
        for palm in [Vec3::ZERO, Vec3::new(0.02, 0., -0.055)] {
            let a = ArmChainState {
                shoulder: Vec3::new(0., 0., 2.40),
                elbow: Vec3::new(0., 0., 2.10),
                wrist: Vec3::new(0., 0., 1.84),
                hand_orientation: Quat::IDENTITY,
            };
            let g = contact_goal(a, palm, &[Body::default(); 2], HandHistory::default(), 0.016, 2.).unwrap();
            assert!(g.wrist.z >= 2.030 && g.wrist.add(palm).z >= 2.035);
            assert!((g.elbow.dist(a.shoulder) - 0.30).abs() < 1e-5);
            assert!((g.elbow.dist(g.wrist) - 0.26).abs() < 1e-5);
            assert!(g.elbow.y.abs() > 0.01);
        }
    }

    #[test]
    fn floor_survives_reach_and_downward_history() {
        let a = ArmChainState {
            shoulder: Vec3::new(0., 0., 0.02),
            elbow: Vec3::new(0.30, 0., 0.02),
            wrist: Vec3::new(0.56, 0., 0.02),
            hand_orientation: Quat::IDENTITY,
        };
        let history = HandHistory {
            offset: Vec3::new(0.09, 0., -0.1),
            ..Default::default()
        };
        let g = contact_goal(a, Vec3::new(0., 0., -0.062), &[Body::default(); 2],
            history, 0.016, 0.).unwrap();
        assert!(g.wrist.z >= 0.097);
        assert!(g.wrist.dist(a.shoulder) < 0.56);
    }

    #[test]
    fn neck_capsule_clears_partner_jaw() {
        let mut partner = Body::default();
        partner.neck(Vec3::new(0.46, -0.04, -0.08), Vec3::new(0.46, -0.04, 0.08), 1.);
        let g = contact_goal(arm(), Vec3::ZERO, &[Body::default(), partner],
            HandHistory::default(), 0.016, -1.).unwrap();
        assert!(g.wrist.y >= 0.066 + 0.035 - 0.04 - 1e-5);
    }

    #[test]
    fn ankle_and_wrist_limits_are_bind_relative() {
        for (name, ankle, swing, twist) in [
            ("SKEL_L_Foot", true, 52., 24.), ("SKEL_R_Foot", true, 52., 24.),
            ("SKEL_L_Hand", false, 80., 68.), ("SKEL_R_Hand", false, 80., 68.),
        ] {
            let bind = reference_bind(1).unwrap()[&joaat32(name)].q();
            for (axis, cap) in [(Vec3::new(1., 0., 0.), twist), (Vec3::new(0., 0., 1.), swing)] {
                for angle in [-2.7_f32, -0.20, 0.20, 2.7] {
                    let local = bind.mul(Quat::from_axis_angle(axis, angle));
                    let q = bound_distal(bind, local, ankle, true);
                    let actual = quat_angle_rad(bind.conj().mul(q)).to_degrees();
                    assert!(actual <= cap + 0.01);
                    assert!((actual - angle.abs().to_degrees().min(cap)).abs() < 0.02);
                }
            }
        }
    }

    #[test]
    fn near_extension_only_changes_the_last_degrees() {
        for (a, b) in [(0.30, 0.26), (0.42, 0.41)] {
            let e = Vec3::new(a, 0., 0.);
            let w = Vec3::new(a + b, 0., 0.);
            let g = reach(Vec3::ZERO, e, w, w, Vec3::new(0., 1., 0.)).unwrap();
            let cos = g.elbow.normalize().dot(g.wrist.sub(g.elbow).normalize());
            assert!((cos.acos().to_degrees() - 6.).abs() < 0.01);
            assert!(g.wrist.dist(w) < 0.0015);
        }
        let a = arm();
        let g = reach(a.shoulder, a.elbow, a.wrist, a.wrist, Vec3::ZERO).unwrap();
        assert!(g.elbow.dist(a.elbow) < 1e-5 && g.wrist.dist(a.wrist) < 1e-5);
    }

    #[test]
    fn animated_offsets_cannot_stretch_target_chains() {
        let offset = Vec3::new(0.1, -0.2, 0.3);
        for b in reference_bind(0).unwrap().values() {
            let dst = &reference_bind(1).unwrap()[&b.hash];
            let mut rb = ResolvedBone {
                reference: None, bone_hash: b.hash, track_idx: 0, bone_idx: 1,
                q_def: dst.q(), t_def: dst.t(), s_def: Vec3::ONE,
            };
            for known in [false, true] {
                if known && b.hash != joaat32("SKEL_ROOT") {
                    rb.reference = Some((dst.q().mul(b.q().conj()), b.t()));
                }
                let t = rb.rebase((None, Some(b.t().add(offset)))).1.unwrap();
                if [joaat32("SKEL_ROOT"), joaat32("SKEL_Pelvis")].contains(&b.hash) {
                    assert!(t.dist(dst.t()) > 0.3);
                } else {
                    assert_eq!(t.dist(dst.t()), 0.);
                }
            }
        }
    }

    #[test]
    fn different_rig_rest_maps_to_runtime_bind() {
        for kind in [0, 1] {
            let map = reference_bind(kind).unwrap();
            assert_eq!(map.len(), 78);
            let b = &map[&joaat32("SKEL_L_Thigh")];
            let dst = &reference_bind(1 - kind).unwrap()[&b.hash];
            let rb = ResolvedBone {
                reference: Some((dst.q().mul(b.q().conj()), b.t())),
                bone_hash: b.hash,
                track_idx: 0,
                bone_idx: 1,
                q_def: dst.q(),
                t_def: dst.t(),
                s_def: Vec3::ONE,
            };
            let (q, t) = rb.rebase((Some(b.q()), Some(b.t())));
            assert!(quat_angle_rad(q.unwrap().mul(dst.q().conj())) < 0.001);
            assert!(t.unwrap().dist(dst.t()) < 1e-6);
        }
    }
}
