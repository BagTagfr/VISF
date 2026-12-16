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
/// reset cleanly to bind defaults every frame so public NPCs who were walking, holding items,
/// or wearing high heels never retain stale vanilla expression deformations on bare hands/feet.
const HELPER_RESET_BONES: &[&str] = &[
    // Feet, heels & toes (clears high-heel/footwear/locomotion expressions on stripped public NPCs)
    "EO_L_Foot", "EO_R_Foot", "EO_L_Toe", "EO_R_Toe",
    "BM_L_Foot", "BM_R_Foot", "BM_L_Metatarsals", "BM_R_Metatarsals",
    "BM_L_Sole", "BM_R_Sole", "BM_L_ToeCrease", "BM_R_ToeCrease",
    "MH_L_HeelFoot", "MH_R_HeelFoot",
    "SKEL_L_Toe10", "SKEL_L_Toe20", "SKEL_R_Toe10", "SKEL_R_Toe20",
    "MH_L_Toe", "MH_R_Toe",
    // Wrist volume & finger crease/bulge helpers (clears phone/bag/idle hand expressions)
    "MH_L_WristVolumeTop", "MH_L_WristVolumeSide", "MH_L_WristVolumeLow",
    "MH_L_WristVolumeIn", "MH_L_WristVolumeOut",
    "MH_R_WristVolumeTop", "MH_R_WristVolumeSide", "MH_R_WristVolumeLow",
    "MH_R_WristVolumeIn", "MH_R_WristVolumeOut",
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

struct LimbHelperRig {
    wrists: [Option<WristRollRig>; 2],
    feet: [Option<FootHelperRig>; 2],
    reset_helpers: Vec<BreastBoneDef>,
}

struct ActorPoseSlot {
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
    prev_time_secs: f32,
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
    prev_time_secs: 0.0,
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

fn resolve_limb_helpers(skel: usize) -> LimbHelperRig {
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
    for &name in HELPER_RESET_BONES {
        if let Some(def) = resolve_bone_def_by_name(skel, name) {
            reset_helpers.push(def);
        }
    }
    LimbHelperRig {
        wrists: [resolve_wrist("L"), resolve_wrist("R")],
        feet: [resolve_foot("L"), resolve_foot("R")],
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
        out.push(ResolvedBone { bone_hash: tr.bone_hash, track_idx: ti, bone_idx, q_def, t_def, s_def });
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
    let prev_t = st.time_secs;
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
    st.fps = fps;
    st.frame_count = frame_count.max(1);
    st.looping = looping;
    st.prev_time_secs = prev_t;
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
        let clip = actor_clips[i].clone();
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
        let limb_helpers = resolve_limb_helpers(skels[i]);
        let oral_rig = resolve_oral_mouth_rig(skels[i]);
        st.actors[i] = Some(ActorPoseSlot {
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
        st.time_secs += dt_secs * speed;
        st.last_dt_secs = dt_secs.clamp(0.004, 0.05);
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
    if fc == 1 || fps <= 0.0 {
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
unsafe fn rebuild_skeleton_with_physics(skel: usize, idx: usize, from_pose_tick: bool) {
    let part0 = unsafe { rd::<i32>(skel + 0x1D0) }.unwrap_or(0);
    let total = unsafe { rd::<i32>(skel + 0x1D4) }.unwrap_or(0);
    let split = part0.clamp(0, total);
    let u0 = unsafe { rebuild_object_matrices_range(skel, 0, split) };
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

/// Samples one resolved bone track with optional cross-fade from `prev_clip`.
fn sample_resolved_bone(
    actor: &ActorPoseSlot,
    rb: &ResolvedBone,
    f0: usize,
    f1: usize,
    alpha: f32,
    blend: f32,
    prev_time_secs: f32,
    fps: f32,
) -> (Option<Quat>, Option<Vec3>) {
    let tr = &actor.clip.tracks[rb.track_idx];
    let (mut q_tgt, mut t_tgt) = tr.sample(f0, f1, alpha);

    if blend < 0.999 {
        if let Some(prev) = actor.prev_clip.as_ref() {
            if let Some(prb) = actor.prev_resolved.iter().find(|p| p.bone_idx == rb.bone_idx) {
                let pfc = prev.tracks[prb.track_idx].rot.as_ref().map_or(1, |v| v.len() as u32);
                let (pf0, pf1, palpha) = frame_cursor(prev_time_secs, fps, pfc, true);
                let (pq, pt) = prev.tracks[prb.track_idx].sample(pf0, pf1, palpha);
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
unsafe fn apply_pose_to_skeleton(skel: usize, st: &DriverState, actor_idx: usize, from_fresh_pose: bool) {
    let Some(actor) = st.actors[actor_idx].as_ref() else { return };
    if actor.skel != skel || !is_ped_live(actor.ped) {
        return;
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
        return;
    };
    if !is_valid_ptr(pose_buf) || total_bones <= 0 || active_slots <= 0 {
        return;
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
        let (rq, rt) = sample_resolved_bone(actor, root_rb, f0, f1, alpha, blend, st.prev_time_secs, st.fps);
        let q_anim = rq.unwrap_or(root_rb.q_def).normalize();
        let t_anim = rt.unwrap_or(root_rb.t_def);
        root_q_def = root_rb.q_def.normalize();
        root_t_def = root_rb.t_def;
        let q_def_inv = root_q_def.conj();
        root_q_rel = q_def_inv.mul(q_anim).normalize();
        root_t_rel = q_def_inv.rotate_vec(t_anim.sub(root_t_def));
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
            let (q_tgt, t_tgt) = sample_resolved_bone(actor, rb, f0, f1, alpha, blend, st.prev_time_secs, st.fps);
            let q_base = q_tgt.unwrap_or(rb.q_def).normalize();
            let t_base = t_tgt.unwrap_or(rb.t_def);
            if rb.bone_hash == h_pelvis || rb.bone_hash == h_spine_root {
                (root_q_rel.mul(q_base).normalize(), root_t_rel.add(root_q_rel.rotate_vec(t_base)))
            } else {
                (q_base, t_base)
            }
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

    // Drive forearm/wrist twist roll bones (`RB_L/R_Wrist01..03`, `MH_L/R_Wrist`), toe/ankle
    // mesh helpers (`BM_L/R_Toe`, `BM_L/R_AnkleCounter`), and reset stale vanilla footwear/heel/
    // hand/limb helper bones to bind pose right before `rebuild_object_matrices_exact`.
    unsafe { apply_limb_helpers(actor, pose_buf, remap_base, total_bones, active_slots) };

    // Fallback jaw/chin pose ONLY for generic peds without FaceEngine `FacialTranslation` DOFs.
    // For Mandy & hero peds, `hook_expr_process_all` (`0x14011B580`) drives Rockstar's native
    // `FaceEngine` expressions (`FacialTranslation` -> lips, jaw, teeth, tongue, AND GPU MorphShapes)
    // directly so bones and morph blendshapes stay 100% synchronized.
    let actor_giving_oral = (actor_idx == 1 && st.oral_role.female_gives_oral())
        || (actor_idx == 0 && st.oral_role.male_gives_oral());
    if actor_giving_oral && EXPR_DOF_MATCHES[actor_idx].load(Ordering::Relaxed) == 0 {
        let mouth_open = st.prev_oral_mouth_open + (st.oral_mouth_open - st.prev_oral_mouth_open) * smoothstep(blend);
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
/// mesh helpers (`BM_L/R_Toe`, `BM_L/R_AnkleCounter`), and resets stale vanilla footwear/heel/
/// hand/limb helper bones to clean bind pose right before `rebuild_object_matrices_exact`.
unsafe fn apply_limb_helpers(
    actor: &ActorPoseSlot,
    pose_buf: usize,
    remap_base: usize,
    total_bones: i32,
    active_slots: i32,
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
        Some(Quat::new(raw[0], raw[1], raw[2], raw[3]).normalize())
    };

    // 1) Reset stale vanilla footwear/heel/phone/idle helper bones to clean bind pose.
    for &def in &actor.limb_helpers.reset_helpers {
        write_local(def, def.q_def);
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
            if let Ok(st) = DRIVER.lock() {
                unsafe { apply_pose_to_skeleton(skel, &st, idx, true) };
            }
            unsafe { rebuild_skeleton_with_physics(skel, idx, true) };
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
            if let Ok(st) = DRIVER.lock() {
                unsafe { apply_pose_to_skeleton(skel, &st, idx, false) };
            }
            unsafe { rebuild_skeleton_with_physics(skel, idx, false) };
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
                wrists: [None, None],
                feet: [None, None],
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
            prev_time_secs: 0.0,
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
