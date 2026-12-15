//! Completely standalone per-ped clothing strip, Mandy nude-piece injection, re-dress guard,
//! and clean exit restoration for `bbc-mods/mods/intimacy` (zero dependency on `larp-mods/src/undress.rs`).
//!
//! Runs directly on the game's script thread by detouring `RVA_UNLOCK` (`0x04D9_DAB0`) when the
//! mutex argument equals `base + RVA_NATIVES_LOCK` (`0x0AAD_44E0`) — meaning the script thread
//! STILL holds `RVA_NATIVES_LOCK` at that exact instant, with zero conflict against `undress_log`
//! (which hooks `RVA_LOCK`).
//!
//! Verified nude piece IDs (`council/undress/helper-B.md` & `packs.rpf@3a60010`):
//! - Jason (`mr1`, `0xb2dbf11f`): already carries male genitals (`0x7d49e472`) underneath his clothes.
//! - Mandy (`fr1`, `0xde172cc1`): carries NO nude pieces in her actor file — we explicitly add:
//!   - Mandy-tone-matched nipples: `0x768f_20fb` (slot `0x560b_fb65`, `BODYNIPPLES`)
//!   - Shared `fr1` female genitals: `0x5ba5_864b` (slot `0xc8bc_4e01`)
//!   - Shared `fr1` pubic hair: `0x1058_a252` (slot `0xa228_cc57`)
//!   and remove those added pieces + re-add every stripped clothing piece cleanly on scene exit.

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::math::{Vec3, unpack_world_pos};
use crate::pack::StripLevel;
use crate::rva::{
    RVA_COMP_MUL, RVA_COMP_POOL, RVA_COMP_TABLE, RVA_LOCK, RVA_NATIVES_LOCK, RVA_PED_COMP_IS_REQ_MODE, RVA_PED_POOL,
    RVA_UNLOCK, base, clear_ped_tasks_immediately_locked, dismiss_modal_dialog_locked, entity_world_pos,
    for_each_live_object, freeze_entity_locked, freeze_vehicle_locked, is_jason_ped, is_mandy_ped, is_object_live,
    is_ped_live, is_valid_ptr, item_def_exists, ped_model_number, post_feed_toast_locked, post_modal_dialog_locked,
    preload_male_nude_files, preload_mandy_nude_files, rd, set_entity_collision_locked, set_entity_coords_locked,
    set_object_visible_locked,
};

// Verified atomic clothing-request RVAs (1.0.2.1, exact sequence of `0x143850c10`:
// `req_alloc -> req_init -> req_attach -> req_remove* -> req_add* -> req_submit`).
const RVA_GET_PED_COMP: usize = 0x00FE_83B0;
const RVA_GET_PED_FLAGS: usize = 0x04EF_6280;
const RVA_GET_REQ_INFO: usize = 0x04E5_9150;
const RVA_REQ_ALLOC: usize = 0x01AD_8D40;
const RVA_REQ_INIT: usize = 0x01AA_B2B0;
const RVA_REQ_ATTACH: usize = 0x01AD_8A60;
const RVA_REQ_REMOVE: usize = 0x0277_7040;
const RVA_REQ_ADD: usize = 0x01D8_E120;
const RVA_REQ_SUBMIT: usize = 0x0279_93D0;
const RVA_ITEM_DEF: usize = 0x0006_5FB0;
const RVA_CLOTH_LOCK: usize = 0x0789_5AB8;
const RVA_GET_NUDE_TOKEN: usize = 0x03E4_9960;
const RVA_WHITELIST_ADD: usize = 0x0277_6A40;
const GET_NUDE_TOKEN_ENTRY: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xD6, 0x89, 0xCA, 0x44];
const WHITELIST_ADD_ENTRY: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48];
const RVA_CB1_INVOKE: usize = 0x0279_9230;
const RVA_CB1_COPY: usize = 0x0236_C450;
const RVA_CB2_INVOKE: usize = 0x0279_9220;
const RVA_CB2_COPY: usize = 0x013B_41F0;
const RVA_CB_NOOP: usize = 0x0000_4380;

pub static ORIG_UNLOCK: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_EVERY_FRAME_STREAM: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_PED_SET_MATRIX: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ENTITY_SET_POSITION: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_CAN_PED_BE_DELETED: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_QUEUE_DESTROY_ENTITY: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_DESTROY_PED: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_DESTROY_VEHICLE: AtomicUsize = AtomicUsize::new(0);
static HAS_WORK: AtomicBool = AtomicBool::new(false);
static PRELOAD_PED: AtomicUsize = AtomicUsize::new(0);
static PRELOAD_MALE_PED: AtomicUsize = AtomicUsize::new(0);
/// Tracks the last `(model_number << 32) | genitals_item` signature whose nude packs were preloaded,
/// so both `CPedPool` slot reuse across different escorts AND shared-model Pester dates with different
/// skin tones (e.g. `a_m_x_aa_activewear_sport_mixed_mid_00` Black vs Latino) NEVER skip preloading.
static LAST_PRELOADED_FEMALE_SIG: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST_PRELOADED_MALE_SIG: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST_PRELOADED_MALE_MS: AtomicU64 = AtomicU64::new(0);
static PRELOAD_LOOK_PENDING: AtomicBool = AtomicBool::new(false);
static PRELOAD_LOOK: Mutex<Option<(u32, [u8; 12])>> = Mutex::new(None);
/// Completed result `(model_idx, resolved_look12, has_loaded)` written by `hook_every_frame_stream`
/// right after `RVA_LOAD_LOOK(..., 0x22)` finishes synchronously on the main thread.
static PRELOAD_LOOK_DONE: Mutex<Option<(u32, [u8; 12], bool)>> = Mutex::new(None);
static LAST_STEP_MS: AtomicU64 = AtomicU64::new(0);
static LAST_KEEP_MS: AtomicU64 = AtomicU64::new(0);
static LAST_LOCK_KEEP_MS: AtomicU64 = AtomicU64::new(0);

/// Active locked scene actor `CPed*` pointers whose external `CPed::SetMatrix` (`0x14506E300`) and
/// `CEntity::SetPosition` (`0x1452AE150`) overwrites are blocked unless `ALLOW_LOCKED_MOVE` is set.
static LOCKED_POS_PEDS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static BLOCKED_POS_WRITES: AtomicU64 = AtomicU64::new(0);
/// Active non-player VISF scene/modal partner `CPed*` pointers protected from ambient
/// `CPedPopulation` / scenario recycling (`CanPedBeDeleted` `0x1450C1070` and
/// `CEntity::QueueDestroy` `0x1409EA7E0`) so nudist-beach & street scenario NPCs never despawn
/// mid-scene without leaking permanent mission-entity slots.
static PROTECTED_SCENE_PEDS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static PROTECTED_ESCORT_PED: AtomicUsize = AtomicUsize::new(0);
static PROTECTED_ESCORT_VEH: AtomicUsize = AtomicUsize::new(0);
static BLOCKED_CAN_DELETE: AtomicU64 = AtomicU64::new(0);
static BLOCKED_QUEUE_DESTROY: AtomicU64 = AtomicU64::new(0);
static BLOCKED_DESTROY_PED: AtomicU64 = AtomicU64::new(0);
static BLOCKED_DESTROY_VEHICLE: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static IN_HOOK: Cell<bool> = const { Cell::new(false) };
    static IN_STREAM_HOOK: Cell<bool> = const { Cell::new(false) };
    static ALLOW_LOCKED_MOVE: Cell<bool> = const { Cell::new(false) };
}

/// Post-resume warp watch (diagnostics only): logs any single-call jump > 1.5m on Mandy within 3s of resume.
static POST_RESUME_WATCH_PED: AtomicUsize = AtomicUsize::new(0);
static POST_RESUME_WATCH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

/// Arms a temporary post-resume position-jump diagnostic watch on `ped` (no blocking; read-only log).
pub fn arm_post_resume_warp_watch(ped: usize, duration_ms: u64) {
    if ped == 0 {
        return;
    }
    POST_RESUME_WATCH_PED.store(ped, Ordering::Release);
    POST_RESUME_WATCH_UNTIL_MS.store(crate::now_ms().saturating_add(duration_ms), Ordering::Release);
}

fn add_locked_pos_ped(ped: usize) {
    if ped == 0 {
        return;
    }
    if LOCKED_POS_PEDS[0].load(Ordering::Acquire) == ped || LOCKED_POS_PEDS[1].load(Ordering::Acquire) == ped {
        return;
    }
    if LOCKED_POS_PEDS[0]
        .compare_exchange(0, ped, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        let _ = LOCKED_POS_PEDS[1].compare_exchange(0, ped, Ordering::AcqRel, Ordering::Acquire);
    }
}

pub fn clear_locked_pos_ped(ped: usize) {
    if ped == 0 {
        return;
    }
    let _ = LOCKED_POS_PEDS[0].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
    let _ = LOCKED_POS_PEDS[1].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
}

pub fn clear_all_locked_pos_peds() {
    LOCKED_POS_PEDS[0].store(0, Ordering::Release);
    LOCKED_POS_PEDS[1].store(0, Ordering::Release);
}

fn set_protected_scene_peds(a0: usize, a1: usize) {
    let player = crate::rva::local_player_ped().unwrap_or(0);
    let p0 = if a0 != 0 && a0 != player { a0 } else { 0 };
    let p1 = if a1 != 0 && a1 != player && a1 != p0 { a1 } else { 0 };
    PROTECTED_SCENE_PEDS[0].store(p0, Ordering::Release);
    PROTECTED_SCENE_PEDS[1].store(p1, Ordering::Release);
    BLOCKED_CAN_DELETE.store(0, Ordering::Relaxed);
    BLOCKED_QUEUE_DESTROY.store(0, Ordering::Relaxed);
    BLOCKED_DESTROY_PED.store(0, Ordering::Relaxed);
    BLOCKED_DESTROY_VEHICLE.store(0, Ordering::Relaxed);
}

fn clear_protected_scene_ped(ped: usize) {
    if ped == 0 {
        return;
    }
    let _ = PROTECTED_SCENE_PEDS[0].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
    let _ = PROTECTED_SCENE_PEDS[1].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
}

pub fn clear_all_protected_scene_peds() {
    PROTECTED_SCENE_PEDS[0].store(0, Ordering::Release);
    PROTECTED_SCENE_PEDS[1].store(0, Ordering::Release);
}

pub fn set_protected_escort_entities(ped: usize, veh: usize) {
    let player = crate::rva::local_player_ped().unwrap_or(0);
    PROTECTED_ESCORT_PED.store(if ped != 0 && ped != player { ped } else { 0 }, Ordering::Release);
    PROTECTED_ESCORT_VEH.store(veh, Ordering::Release);
}

pub fn clear_protected_escort_entities() {
    PROTECTED_ESCORT_PED.store(0, Ordering::Release);
    PROTECTED_ESCORT_VEH.store(0, Ordering::Release);
}

#[inline]
fn is_protected_scene_ped(ped: usize) -> bool {
    ped != 0
        && (PROTECTED_SCENE_PEDS[0].load(Ordering::Acquire) == ped
            || PROTECTED_SCENE_PEDS[1].load(Ordering::Acquire) == ped
            || PROTECTED_ESCORT_PED.load(Ordering::Acquire) == ped
            || PROTECTED_ESCORT_VEH.load(Ordering::Acquire) == ped)
}

pub fn despawn_block_counts() -> (u64, u64, u64, u64) {
    (
        BLOCKED_CAN_DELETE.load(Ordering::Relaxed),
        BLOCKED_QUEUE_DESTROY.load(Ordering::Relaxed),
        BLOCKED_DESTROY_PED.load(Ordering::Relaxed),
        BLOCKED_DESTROY_VEHICLE.load(Ordering::Relaxed),
    )
}

pub fn reset_pos_block_count() {
    BLOCKED_POS_WRITES.store(0, Ordering::Relaxed);
}

pub fn pos_block_count() -> u64 {
    BLOCKED_POS_WRITES.load(Ordering::Relaxed)
}

#[inline]
fn is_locked_pos_ped(ped: usize) -> bool {
    if ped == 0 {
        return false;
    }
    LOCKED_POS_PEDS[0].load(Ordering::Acquire) == ped || LOCKED_POS_PEDS[1].load(Ordering::Acquire) == ped
}

/// Public check for whether `ped` is currently position-locked (`EntityCmd::Lock` executed at `tid == 0`).
pub fn is_ped_pos_locked(ped: usize) -> bool {
    is_locked_pos_ped(ped)
}

fn with_allowed_locked_move<R>(f: impl FnOnce() -> R) -> R {
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            ALLOW_LOCKED_MOVE.with(|c| c.set(self.0));
        }
    }
    let prev = ALLOW_LOCKED_MOVE.with(|c| c.replace(true));
    let _g = Guard(prev);
    f()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub item: u32,
    pub variant: u32,
    pub slot: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FemaleNudeProfile {
    pub nipples: u32,
    pub areolas: u32,
    pub stage_skin: u32,
    pub genitals: u32,
    pub genitals_variant: u32,
    pub pubic_hair: u32,
    pub is_mandy: bool,
}

impl FemaleNudeProfile {
    pub const fn mandy() -> Self {
        Self {
            nipples: ITEM_MANDY_NIPPLES,
            areolas: 0,
            stage_skin: 0,
            genitals: ITEM_MANDY_GENITALS,
            genitals_variant: BASE_VARIANT,
            pubic_hair: 0,
            is_mandy: true,
        }
    }

    pub const fn lucia_default() -> Self {
        Self {
            nipples: ITEM_FR1_NIPPLES,
            areolas: 0,
            stage_skin: 0,
            genitals: ITEM_FR1_GENITALS,
            genitals_variant: BASE_VARIANT,
            pubic_hair: ITEM_FR1_PUBIC_HAIR,
            is_mandy: false,
        }
    }

    pub const fn stripper(nipples: u32, areolas: u32, stage_skin: u32, genitals: u32) -> Self {
        // Verified against `packs.rpf@123e010`, `@42a1010`, and `@63b7010`:
        // - `@123e010` nude looks wear `v2` (`0x9D90_363B`) for Light Cau (`0x1ee1_efb2`), Deep Brown
        //   (`0xcda1_a082`), and Fair Asian (`0xf4e0_c036`), and `v4` (`0xC152_FDC0`) for Olive Latina
        //   (`0x2b55_a578`, whose `Base` variant is empty/wrong skin tone in `@123e010`).
        // - `@42a1010` (`0x0d0f_4c0d`) and `@63b7010` (`0x5ba5_864b`) wear `Base` (`0x44E2_1C90`).
        let genitals_variant = match genitals {
            ITEM_GENITALS_OLIVE_LATINA => GENITAL_VARIANT_V4,
            ITEM_GENITALS_LIGHT_CAU | ITEM_GENITALS_DEEP_BROWN | ITEM_GENITALS_FAIR_ASIAN => GENITAL_VARIANT_V2,
            _ => BASE_VARIANT,
        };
        Self {
            nipples,
            areolas,
            stage_skin,
            genitals,
            genitals_variant,
            pubic_hair: 0,
            is_mandy: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaleNudeProfile {
    pub genitals: u32,
    pub genitals_variant: u32,
    pub is_jason: bool,
}

impl MaleNudeProfile {
    pub const fn jason_native() -> Self {
        Self { genitals: ITEM_JASON_GENITALS, genitals_variant: BASE_VARIANT, is_jason: true }
    }

    pub const fn caucasian() -> Self {
        Self { genitals: ITEM_MALE_GENITALS_CAU, genitals_variant: BASE_VARIANT, is_jason: false }
    }

    pub const fn deep_brown() -> Self {
        Self { genitals: ITEM_MALE_GENITALS_BLK, genitals_variant: BASE_VARIANT, is_jason: false }
    }

    pub const fn tan_latino() -> Self {
        Self { genitals: ITEM_MALE_GENITALS_TAN, genitals_variant: BASE_VARIANT, is_jason: false }
    }

    pub const fn fair_asian() -> Self {
        Self { genitals: ITEM_MALE_GENITALS_FAIR, genitals_variant: BASE_VARIANT, is_jason: false }
    }
}

static PED_NUDE_PROFILES: Mutex<Vec<(usize, FemaleNudeProfile)>> = Mutex::new(Vec::new());
static PED_MALE_NUDE_PROFILES: Mutex<Vec<(usize, MaleNudeProfile)>> = Mutex::new(Vec::new());

/// Registers an explicit skin-tone-matched `FemaleNudeProfile` for a spawned companion ped.
pub fn register_ped_nude_profile(ped: usize, profile: FemaleNudeProfile) {
    if ped == 0 {
        return;
    }
    if let Ok(mut list) = PED_NUDE_PROFILES.lock() {
        if let Some(entry) = list.iter_mut().find(|(p, _)| *p == ped) {
            entry.1 = profile;
        } else {
            if list.len() >= 16 {
                list.remove(0);
            }
            list.push((ped, profile));
        }
    }
}

/// Registers an explicit skin-tone-matched `MaleNudeProfile` for a spawned male companion ped.
pub fn register_ped_male_nude_profile(ped: usize, profile: MaleNudeProfile) {
    if ped == 0 {
        return;
    }
    if let Ok(mut list) = PED_MALE_NUDE_PROFILES.lock() {
        if let Some(entry) = list.iter_mut().find(|(p, _)| *p == ped) {
            entry.1 = profile;
        } else {
            if list.len() >= 16 {
                list.remove(0);
            }
            list.push((ped, profile));
        }
    }
}

/// Removes any registered female/male nude profile when a companion ped is cleaned up.
pub fn clear_ped_nude_profile(ped: usize) {
    if ped == 0 {
        return;
    }
    if let Ok(mut list) = PED_NUDE_PROFILES.lock() {
        list.retain(|(p, _)| *p != ped);
    }
    if let Ok(mut list) = PED_MALE_NUDE_PROFILES.lock() {
        list.retain(|(p, _)| *p != ped);
    }
}

fn detect_swapped_female_profile(worn: &[Piece]) -> Option<FemaleNudeProfile> {
    if worn.iter().any(|p| p.item == ITEM_MANDY_BODYLOWERS || p.item == ITEM_MANDY_BODYUPPERS) {
        return Some(FemaleNudeProfile::mandy());
    }
    if worn.iter().any(|p| p.item == ITEM_VICKI_BODYLOWERS || p.item == ITEM_VICKI_BODYUPPERS) {
        return Some(FemaleNudeProfile::stripper(
            ITEM_VICKI_NIPPLES,
            ITEM_VICKI_AREOLAS,
            ITEM_VICKI_STAGE_SKIN,
            ITEM_GENITALS_VICKI_TAN,
        ));
    }
    None
}

fn resolve_female_profile(ped: usize) -> FemaleNudeProfile {
    if let Ok(list) = PED_NUDE_PROFILES.lock() {
        if let Some(&(_, prof)) = list.iter().find(|(p, _)| *p == ped) {
            return prof;
        }
    }
    if is_mandy_ped(ped) {
        return FemaleNudeProfile::mandy();
    }
    // Support Character-Swapped Lucia wearing Mandy's (`bodylowers 0x2d33_8191` / `bodyuppers 0x806b_7d17`)
    // or Vicki's (`bodylowers 0x322b_75c7`) body so VISF applies their exact skin-tone-matched genitals
    // and nipples instead of falling back to Lucia's darker `0x5ba5_864b`.
    let worn = worn_pieces(ped);
    if let Some(swapped) = detect_swapped_female_profile(&worn) {
        tracing::info!(
            "intimacy: detected character-swapped female body on ped={ped:#x} (worn={}) -> genitals={:#x} nipples={:#x} is_mandy={}",
            worn.len(),
            swapped.genitals,
            swapped.nipples,
            swapped.is_mandy,
        );
        return swapped;
    }
    FemaleNudeProfile::lucia_default()
}

fn resolve_male_profile(ped: usize) -> MaleNudeProfile {
    if is_jason_ped(ped) {
        return MaleNudeProfile::jason_native();
    }
    if let Ok(list) = PED_MALE_NUDE_PROFILES.lock() {
        if let Some(&(_, prof)) = list.iter().find(|(p, _)| *p == ped) {
            return prof;
        }
    }
    MaleNudeProfile::caucasian()
}

#[derive(Clone, Copy, Debug)]
struct ActiveTarget {
    ped: usize,
    is_female: bool,
    profile: FemaleNudeProfile,
    male_profile: MaleNudeProfile,
    level: StripLevel,
    nude_retries: u8,
}

#[derive(Clone, Debug)]
struct AtomicClothBatch {
    ped: usize,
    steps: Vec<(u32, u32, bool)>,
    retries: u8,
    label: &'static str,
}

/// Top-layer clothing slot hashes (complete 42-slot VICBBE `FULL_NAKED_STRIP` upper/fullbody coverage;
/// never touches body, head, hair, eyes, skin, nails, piercings, tattoos, or body-shape slots).
const TOP_SLOTS: &[u32] = &[
    0xB717_4333, 0x3F50_F104, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0x690F_FEE0, 0x96B7_9275,
    0xE067_789F, 0xAC82_AD6B, 0xA292_6F9B, 0x8024_7D56, 0xA90A_E93C, 0xBCFE_AD6C, 0xF2A8_5059, 0xE06D_30CE,
    0x485E_E834, 0x1F46_FAEE, 0x1B2A_E76C, // tops / shirts / jackets / dresses / jumpsuits / rompers / coats / vests / sweaters
    0xA997_270C, 0x3459_6CE1, 0xB26E_035D, 0x1FA3_2872, 0xB448_9362, // bras / basetops / lingerie / swimsuit / pasties
    0x284F_1925, // necklaces (prevents stretched necklace chain across neck/chest in kneeling/lying poses)
];

/// Pants/shorts/skirts + underwear only (used for keeping tops on while exposing lower anatomy).
const BOTTOMS_ONLY_SLOTS: &[u32] = &[
    0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F, // pants / shorts / skirts
    0x768B_C00A, 0x4E34_7DC1, // undies / basebottoms
];

/// Full-strip additional slot hashes (bottoms, underwear, footwear, and detached/clipping accessories —
/// completes all 42 verified VICBBE `FULL_NAKED_STRIP` slots including hats, scarves, belts, and gloves).
const FULL_EXTRA_SLOTS: &[u32] = &[
    0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F, // pants / shorts / skirts
    0x768B_C00A, 0x4E34_7DC1, // undies / basebottoms
    0xD7C6_BADD, 0x777E_C6EF, 0x7B42_0F92, // shoes / boots / socks
    0x7FE8_4E9E, // watches (Watch_Root is parented to SKEL_ROOT and otherwise floats at entity origin)
    0xE42F_A6F7, 0xD49A_5421, 0xB8F8_D0AE, 0x7939_AA29, // bracelets / shades / bandanas / rings
    0x9925_C067, 0x2A22_B906, 0xA6D1_34C6, 0xEABE_0032, // hats / scarves / belts / gloves
];

/// Verified body-nude slots, item hashes, and default variant (`wardrobe.rs`, `undress.rs`, `helper-B.md`).
/// Passing variant `0` causes `0x143E47940` inside `RVA_PUT_PIECE` to silently fail — must be `joaat("Base")`.
/// Mandy uses her own tone-matched nipple mesh (`ITEM_MANDY_NIPPLES = 0x768F_20FB`, from `packs.rpf@3a60010`,
/// diffuse `27d85c83d55837f1`) so the 3D nipple tip matches Mandy's `bodyuppers` skin and the patched
/// areola texture seamlessly (avoiding Vicki's pale `0xC4F3_ABEA` nipple cap mismatch).
const BASE_VARIANT: u32 = 0x44E2_1C90;
/// Verified `@123e010` nude look genital variants (`joaat("v2")` / `joaat("v4")`,
/// drawables `bodygenitalsgen_fr1_008_regular_ws00_full_alt_00` / `_alt_02`, normal `h3=0x5091e86de6196bc3`).
const GENITAL_VARIANT_V2: u32 = 0x9D90_363B;
const GENITAL_VARIANT_V4: u32 = 0xC152_FDC0;
const SLOT_BODYNIPPLES: u32 = 0x560B_FB65;
const SLOT_AREOLAS: u32 = 0x0458_B227;
const SLOT_VICKI_STAGE_SKIN: u32 = 0x8F42_DC14;
const SLOT_FEMALE_GENITALS: u32 = 0xC8BC_4E01;
const SLOT_BODYHAIR_GENITALS: u32 = 0xA228_CC57;
const SLOT_MALE_GENITALS: u32 = 0x2A7A_13A4;

/// Mandy-tone-group `fr1` nipples (`packs.rpf@3a60010`, parent = shared fr1 nipples `0x74e793f4`,
/// diffuse `27d85c83d55837f1`, exact match to Mandy's own `bodyuppers` & `Mandy-Areola-Patcher`).
const ITEM_MANDY_NIPPLES: u32 = 0x768F_20FB;
const ITEM_VICKI_NIPPLES: u32 = 0xC4F3_ABEA;
const ITEM_VICKI_AREOLAS: u32 = 0xB6EB_5CA8;
const ITEM_VICKI_STAGE_SKIN: u32 = 0xCE4D_EE0E;
const ITEM_FR1_NIPPLES: u32 = 0xC4A5_0FF5;
/// Verified Character-Swap body pieces (`mods/undress-wardrobe/src/undress.rs`) used to detect
/// Lucia playing as Mandy or Vicki even though `ped` still uses Lucia's model key (`4653`).
const ITEM_MANDY_BODYUPPERS: u32 = 0x806B_7D17;
const ITEM_MANDY_BODYLOWERS: u32 = 0x2D33_8191;
const ITEM_VICKI_BODYUPPERS: u32 = 0x0E90_6361;
const ITEM_VICKI_BODYLOWERS: u32 = 0x322B_75C7;
/// Lucia's `fr1` female genitals (`packs.rpf@63b7010`, lower diffuse `0x684784bdaaf9dd3c`, exact match to Lucia's `bodylowers`).
const ITEM_FR1_GENITALS: u32 = 0x5BA5_864B;
/// Mandy-tone-group `fr1` female genitals (`packs.rpf@3a60010`, parent `0x7f6c_d8ad` -> `bodygenitalsgen_fr1_008_regular_ws00_full`,
/// lower diffuse `0x02c1b0930d8c1f3f`, byte-for-byte identical to Mandy's own `bodylowers` `0x2d33_8191`).
const ITEM_MANDY_GENITALS: u32 = 0x1EE1_EFB2;
/// Additional verified `fr1` skin-tone-matched `FEM_GENITALS` pieces from `packs.rpf@123e010` & `@42a1010`:
pub const ITEM_GENITALS_LIGHT_CAU: u32 = 0x1EE1_EFB2;
pub const ITEM_GENITALS_VICKI_TAN: u32 = 0x0D0F_4C0D;
pub const ITEM_GENITALS_DEEP_BROWN: u32 = 0xCDA1_A082;
pub const ITEM_GENITALS_OLIVE_LATINA: u32 = 0x2B55_A578;
pub const ITEM_GENITALS_FAIR_ASIAN: u32 = 0xF4E0_C036;
const ITEM_FR1_PUBIC_HAIR: u32 = 0x1058_A252;

/// Verified `mr1` `SLOT_MALE_GENITALS` (`0x2A7A_13A4`) leaf item hashes from `packs.rpf`:
/// - Jason native (`packs.rpf@63fe010`, parent `0x8D68_149D`): `0x7D49_E472`
/// - Non-protag `mr1` shared template `0xDC0F_0754` (`bodygenitalsgen_mr1_000_regular_ws00_full`, `Base`):
///   - Caucasian / Light-Tan (`cs_naked_john` `@3947010`): `0xF0B4_20A0`
///   - Deep Brown / Black (`cs_boobie_ike` `@3231010`): `0x557E_EA34`
///   - Olive / Latino / Middle Eastern (`cs_omar_dawoud` `@39b3010`): `0x1D30_F999`
///   - Fair / Pale / Asian (`cs_bert` `@31e0010`): `0x0E67_5C06`
pub const ITEM_JASON_GENITALS: u32 = 0x7D49_E472;
pub const ITEM_MALE_GENITALS_CAU: u32 = 0xF0B4_20A0;
pub const ITEM_MALE_GENITALS_BLK: u32 = 0x557E_EA34;
pub const ITEM_MALE_GENITALS_TAN: u32 = 0x1D30_F999;
pub const ITEM_MALE_GENITALS_FAIR: u32 = 0x0E67_5C06;

#[inline]
fn is_non_protag_genitals_item(item: u32) -> bool {
    matches!(
        item,
        ITEM_GENITALS_LIGHT_CAU
            | ITEM_GENITALS_VICKI_TAN
            | ITEM_GENITALS_DEEP_BROWN
            | ITEM_GENITALS_OLIVE_LATINA
            | ITEM_GENITALS_FAIR_ASIAN
            | 0xD292_A2E0
            | ITEM_MALE_GENITALS_CAU
            | ITEM_MALE_GENITALS_BLK
            | ITEM_MALE_GENITALS_TAN
            | ITEM_MALE_GENITALS_FAIR
    )
}

/// Mandy's exact bikini pieces (`wardrobe.rs` / `packs.rpf@387e010`, variant `BASE_VARIANT`):
/// Bikini Top (`0x662d_9bf7`, `SLOT_BRAS`) + Bikini Bottom (`0x191c_995c`, `SLOT_UNDIES`).
const SLOT_BRAS: u32 = 0xA997_270C;
const SLOT_UNDIES: u32 = 0x768B_C00A;
const ITEM_MANDY_BIKINI_TOP: u32 = 0x662D_9BF7;
const ITEM_MANDY_BIKINI_BOTTOM: u32 = 0x191C_995C;

#[derive(Clone, Copy, Debug)]
enum ModalCmd {
    Open {
        title: u32,
        body: u32,
        accept: u32,
        option: u32,
        back: u32,
    },
    Dismiss {
        handle: u32,
    },
}

#[derive(Clone, Copy, Debug)]
enum EntityCmd {
    FreezeInPlace { ped: usize },
    Lock { ped: usize, pos: Vec3, yaw: f32, clear_tasks: bool },
    Move { ped: usize, pos: Vec3, yaw: f32 },
    Unlock { ped: usize, restore_pos: Option<(Vec3, f32)>, clear_tasks: bool, not_before_ms: u64 },
    LockVehicle { veh: usize },
    UnlockVehicle { veh: usize },
}

#[derive(Clone, Copy, Debug)]
enum PropCmd {
    HideNearby { mandy_pos: Vec3 },
    RestoreAll,
}

#[derive(Clone, Copy, Debug)]
struct LockedActor {
    ped: usize,
    pos: Vec3,
    yaw: f32,
    teleport_on_drift: bool,
    needs_post_blend_sync: bool,
    pre_scene: Option<(Vec3, f32)>,
    clear_tasks: bool,
}

struct ToastMsg {
    title: CString,
    body: CString,
    duration: f32,
}

struct DressState {
    atomic_batches: VecDeque<AtomicClothBatch>,
    saved: Vec<(usize, Vec<Piece>)>,
    added_nude: Vec<(usize, Vec<Piece>)>,
    targets: Vec<ActiveTarget>,
    entity_cmds: VecDeque<EntityCmd>,
    locked: Vec<LockedActor>,
    locked_vehicle: Option<usize>,
    prop_cmds: VecDeque<PropCmd>,
    hidden_objects: Vec<usize>,
    toasts: VecDeque<ToastMsg>,
    modal_cmds: VecDeque<ModalCmd>,
}

static STATE: Mutex<DressState> = Mutex::new(DressState {
    atomic_batches: VecDeque::new(),
    saved: Vec::new(),
    added_nude: Vec::new(),
    targets: Vec::new(),
    entity_cmds: VecDeque::new(),
    locked: Vec::new(),
    locked_vehicle: None,
    prop_cmds: VecDeque::new(),
    hidden_objects: Vec::new(),
    toasts: VecDeque::new(),
    modal_cmds: VecDeque::new(),
});

/// Reads all worn clothing/body pieces on `ped` (works for both player and NPC peds).
pub fn worn_pieces(ped: usize) -> Vec<Piece> {
    let b = base();
    let mut out = Vec::new();
    if b == 0 || !is_ped_live(ped) {
        return out;
    }
    unsafe {
        let Some(handle) = rd::<u32>(ped + 0x9C) else { return out };
        if handle & 0x3E_0000 != 0x6_0000 {
            return out;
        }
        let (Some(mul), Some(table), Some(pool)) =
            (rd::<u32>(b + RVA_COMP_MUL), rd::<usize>(b + RVA_COMP_TABLE), rd::<usize>(b + RVA_COMP_POOL))
        else {
            return out;
        };
        let idx = ((handle & 0x1_FFFF).wrapping_mul(mul)).wrapping_add(7) as usize;
        let Some(e) = rd::<u16>(table + idx * 2).filter(|&e| e != 0xFFFF) else { return out };
        let (Some(stride), Some(first)) = (rd::<u64>(pool + 0x78), rd::<u64>(pool + 0x70)) else { return out };
        let v = (e as u64).wrapping_mul(stride).wrapping_add(first) as usize;
        let count = rd::<u32>(v + 0x160).unwrap_or(0).min(400) as usize;
        for i in 0..count {
            let Some(page) = rd::<usize>(v + 0x168 + (i / 3) * 8) else { break };
            let Some(item) = rd::<usize>(page + (i % 3) * 0x28 + 8) else { continue };
            if let Some(w) = rd::<[u32; 4]>(item) {
                out.push(Piece { item: w[0], variant: w[1], slot: w[3] });
            }
        }
    }
    out
}

fn piece_should_strip_for(p: Piece, level: StripLevel, is_mandy: bool) -> bool {
    match level {
        StripLevel::None => false,
        StripLevel::BottomsOnly => BOTTOMS_ONLY_SLOTS.contains(&p.slot),
        StripLevel::Bikini => {
            if !is_mandy {
                // Non-Mandy escorts/strippers already wear their own stage lingerie/bikini/heels:
                // keep their outfit intact while Jason strips completely.
                false
            } else if p.item == ITEM_MANDY_BIKINI_TOP || p.item == ITEM_MANDY_BIKINI_BOTTOM {
                // Keep Mandy's exact bikini top & bikini bottom; strip outerwear, shorts, shoes, accessories.
                false
            } else {
                TOP_SLOTS.contains(&p.slot) || FULL_EXTRA_SLOTS.contains(&p.slot)
            }
        }
        StripLevel::Top => TOP_SLOTS.contains(&p.slot),
        StripLevel::Full => TOP_SLOTS.contains(&p.slot) || FULL_EXTRA_SLOTS.contains(&p.slot),
    }
}

fn piece_should_strip(p: Piece, level: StripLevel) -> bool {
    piece_should_strip_for(p, level, true)
}

fn required_female_pieces(profile: FemaleNudeProfile, cur_worn: &[Piece], level: StripLevel) -> Vec<Piece> {
    let mut need = Vec::new();
    let add_chest = |out: &mut Vec<Piece>| {
        if profile.is_mandy {
            if profile.nipples != 0 {
                out.push(Piece { item: profile.nipples, variant: BASE_VARIANT, slot: SLOT_BODYNIPPLES });
            }
            if profile.areolas != 0 {
                out.push(Piece { item: profile.areolas, variant: BASE_VARIANT, slot: SLOT_AREOLAS });
            }
            if profile.stage_skin != 0 {
                out.push(Piece { item: profile.stage_skin, variant: BASE_VARIANT, slot: SLOT_VICKI_STAGE_SKIN });
            }
        } else {
            // Preserve built-in stage nipples/areolas if the stripper ped already wears them;
            // otherwise add her exact skin-tone-matched pieces.
            if profile.nipples != 0 && !cur_worn.iter().any(|w| w.slot == SLOT_BODYNIPPLES) {
                out.push(Piece { item: profile.nipples, variant: BASE_VARIANT, slot: SLOT_BODYNIPPLES });
            }
            if profile.areolas != 0 && !cur_worn.iter().any(|w| w.slot == SLOT_AREOLAS) {
                out.push(Piece { item: profile.areolas, variant: BASE_VARIANT, slot: SLOT_AREOLAS });
            }
            if profile.stage_skin != 0 && !cur_worn.iter().any(|w| w.item == profile.stage_skin) {
                out.push(Piece { item: profile.stage_skin, variant: BASE_VARIANT, slot: SLOT_VICKI_STAGE_SKIN });
            }
        }
    };
    let add_genitals = |out: &mut Vec<Piece>| {
        // Mandy and swapped Vicki always enforce their exact tone-matched genitals (overriding any
        // stale Lucia `ITEM_FR1_GENITALS` on Lucia's ped). Ambient/nudist-beach women who already
        // wear their own native `SLOT_FEMALE_GENITALS` keep it intact instead of stacking a second mesh.
        let force_exact = profile.is_mandy || profile.genitals == ITEM_GENITALS_VICKI_TAN;
        let already_has_genitals = if force_exact {
            cur_worn.iter().any(|w| w.slot == SLOT_FEMALE_GENITALS && w.item == profile.genitals)
        } else {
            cur_worn.iter().any(|w| w.slot == SLOT_FEMALE_GENITALS)
        };
        if profile.genitals != 0 && !already_has_genitals {
            let var = if profile.genitals_variant != 0 { profile.genitals_variant } else { BASE_VARIANT };
            out.push(Piece { item: profile.genitals, variant: var, slot: SLOT_FEMALE_GENITALS });
        }
        if profile.pubic_hair != 0 {
            out.push(Piece { item: profile.pubic_hair, variant: BASE_VARIANT, slot: SLOT_BODYHAIR_GENITALS });
        }
    };
    match level {
        StripLevel::None => {}
        StripLevel::Bikini => {
            if profile.is_mandy {
                need.push(Piece { item: ITEM_MANDY_BIKINI_TOP, variant: BASE_VARIANT, slot: SLOT_BRAS });
                need.push(Piece { item: ITEM_MANDY_BIKINI_BOTTOM, variant: BASE_VARIANT, slot: SLOT_UNDIES });
            }
        }
        StripLevel::BottomsOnly => {
            add_genitals(&mut need);
        }
        StripLevel::Top => {
            add_chest(&mut need);
        }
        StripLevel::Full => {
            add_chest(&mut need);
            add_genitals(&mut need);
        }
    }
    need
}

fn required_male_pieces(profile: MaleNudeProfile, cur_worn: &[Piece], level: StripLevel) -> Vec<Piece> {
    let mut need = Vec::new();
    if profile.is_jason || profile.genitals == 0 {
        return need;
    }
    match level {
        StripLevel::Full | StripLevel::BottomsOnly => {
            if !cur_worn.iter().any(|w| w.slot == SLOT_MALE_GENITALS) {
                let var = if profile.genitals_variant != 0 { profile.genitals_variant } else { BASE_VARIANT };
                need.push(Piece { item: profile.genitals, variant: var, slot: SLOT_MALE_GENITALS });
            }
        }
        StripLevel::None | StripLevel::Bikini | StripLevel::Top => {}
    }
    need
}

/// Queues stripping `ped` down to `level`, recording every removed piece for clean exit restoration,
/// and adding skin-tone-matched nipples/areolas + `fr1` female genitals (for female NPCs) or
/// skin-tone-matched `mr1` male genitals (for non-Jason male NPCs) with `BASE_VARIANT`.
pub fn request_strip(ped: usize, level: StripLevel, is_female: bool) {
    if level == StripLevel::None || !is_ped_live(ped) {
        return;
    }
    let profile = if is_female {
        resolve_female_profile(ped)
    } else {
        FemaleNudeProfile::lucia_default()
    };
    let male_profile = if !is_female {
        resolve_male_profile(ped)
    } else {
        MaleNudeProfile::jason_native()
    };
    if is_female {
        let cur_model = ped_model_number(ped).unwrap_or(u32::MAX);
        let sig = ((cur_model as u64) << 32) | (profile.genitals as u64);
        if cur_model == u32::MAX || LAST_PRELOADED_FEMALE_SIG.load(Ordering::Relaxed) != sig {
            PRELOAD_PED.store(ped, Ordering::Release);
        }
    } else if !male_profile.is_jason {
        let cur_model = ped_model_number(ped).unwrap_or(u32::MAX);
        let sig = ((cur_model as u64) << 32) | (male_profile.genitals as u64);
        let age_ms = crate::now_ms().saturating_sub(LAST_PRELOADED_MALE_MS.load(Ordering::Relaxed));
        if cur_model == u32::MAX || LAST_PRELOADED_MALE_SIG.load(Ordering::Relaxed) != sig || age_ms >= 15_000 {
            PRELOAD_MALE_PED.store(ped, Ordering::Release);
        }
    }

    let pieces = worn_pieces(ped);
    let to_remove: Vec<Piece> = pieces
        .iter()
        .copied()
        .filter(|&p| piece_should_strip_for(p, level, is_female && profile.is_mandy))
        .collect();

    let mut to_add = Vec::new();
    if is_female {
        for np in required_female_pieces(profile, &pieces, level) {
            if !pieces.iter().any(|w| w.item == np.item) && item_def_exists(np.item) {
                to_add.push(np);
            }
        }
    } else {
        for np in required_male_pieces(male_profile, &pieces, level) {
            if !pieces.iter().any(|w| w.item == np.item) && item_def_exists(np.item) {
                to_add.push(np);
            }
        }
    }

    let Ok(mut st) = STATE.lock() else { return };
    let st = &mut *st;
    st.atomic_batches.retain(|b| b.ped != ped);
    if let Some(t) = st.targets.iter_mut().find(|t| t.ped == ped) {
        t.level = level;
        t.is_female = is_female;
        t.profile = profile;
        t.male_profile = male_profile;
        t.nude_retries = 0;
    } else {
        st.targets.push(ActiveTarget { ped, is_female, profile, male_profile, level, nude_retries: 0 });
    }

    let mut steps: Vec<(u32, u32, bool)> = Vec::new();
    if !to_remove.is_empty() {
        let added_snapshot: Vec<Piece> = st
            .added_nude
            .iter()
            .find(|(p, _)| *p == ped)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let entry = if let Some((_, list)) = st.saved.iter_mut().find(|(p, _)| *p == ped) {
            list
        } else {
            st.saved.push((ped, Vec::new()));
            &mut st.saved.last_mut().unwrap().1
        };
        for p in to_remove {
            // Never record mod-injected pieces (e.g. Mandy's Bikini when later cycling to Nude) into `saved`.
            if !added_snapshot.contains(&p) && !entry.contains(&p) {
                entry.push(p);
            }
            steps.push((p.item, p.variant, false));
        }
    }

    if !to_add.is_empty() {
        let entry = if let Some((_, list)) = st.added_nude.iter_mut().find(|(p, _)| *p == ped) {
            list
        } else {
            st.added_nude.push((ped, Vec::new()));
            &mut st.added_nude.last_mut().unwrap().1
        };
        for p in to_add {
            if !entry.contains(&p) {
                entry.push(p);
            }
            let var = if p.variant == 0 { BASE_VARIANT } else { p.variant };
            steps.push((p.item, var, true));
        }
    }

    if !steps.is_empty() {
        st.atomic_batches.push_back(AtomicClothBatch { ped, steps, retries: 0, label: "strip" });
    }

    HAS_WORK.store(true, Ordering::Release);
}

/// Queues preloading a specific 12-byte look descriptor on the streaming-safe main-thread tick (`0x140C4CE10`).
pub fn request_preload_look(model_idx: u32, look12: [u8; 12]) {
    if let Ok(mut done) = PRELOAD_LOOK_DONE.lock() {
        *done = None;
    }
    if let Ok(mut slot) = PRELOAD_LOOK.lock() {
        *slot = Some((model_idx, look12));
        PRELOAD_LOOK_PENDING.store(true, Ordering::Release);
    }
}

/// Consumes the completed `(resolved_look12, has_loaded)` result once `hook_every_frame_stream`
/// finishes streaming `model_idx`'s look on the main thread.
pub fn take_preloaded_look(model_idx: u32) -> Option<([u8; 12], bool)> {
    let mut done = PRELOAD_LOOK_DONE.lock().ok()?;
    if let Some((m, look, loaded)) = *done {
        if m == model_idx {
            *done = None;
            return Some((look, loaded));
        }
    }
    None
}

/// Queues preloading Mandy's chest/nude clothing packs on the streaming-safe main-thread tick (`0x140C4CE10`).
pub fn request_preload_mandy_files(ped: usize) {
    if ped != 0 {
        PRELOAD_PED.store(ped, Ordering::Release);
    }
}

/// Queues preloading a non-Jason male NPC's skin-tone-matched `mr1` genital pack on `0x140C4CE10`.
pub fn request_preload_male_files(ped: usize) {
    if ped != 0 && !is_jason_ped(ped) {
        PRELOAD_MALE_PED.store(ped, Ordering::Release);
    }
}

/// Returns true if any entity, prop, modal, toast, or clothing-restore command is pending.
pub(crate) fn has_work() -> bool {
    HAS_WORK.load(Ordering::Acquire)
}

/// Freezes both actors in place (without teleporting) while the native Pipework choice dialog is open
/// so Mandy does not walk away before the player chooses an option.
pub fn request_freeze_for_modal(a0: usize, a1: usize) {
    crate::mandy_sink::set_frozen_task_peds(a0, a1);
    set_protected_scene_peds(a0, a1);
    let Ok(mut st) = STATE.lock() else { return };
    st.locked.clear();
    for ped in [a0, a1] {
        if let Some(pos) = entity_world_pos(ped) {
            st.locked.push(LockedActor {
                ped,
                pos,
                yaw: 0.0,
                teleport_on_drift: false,
                needs_post_blend_sync: false,
                pre_scene: None,
                clear_tasks: false,
            });
            st.entity_cmds.push_back(EntityCmd::FreezeInPlace { ped });
        }
    }
    if !st.entity_cmds.is_empty() {
        HAS_WORK.store(true, Ordering::Release);
    }
}

/// Returns true while queued script-thread `EntityCmd`s (such as `Unlock` safe-exit teleports)
/// are still waiting to run on `scrThread::UpdateAll` (`tid == 0`).
pub fn has_pending_entity_cmds() -> bool {
    STATE.lock().is_ok_and(|st| !st.entity_cmds.is_empty())
}

/// Queues locking both scene actors on the script thread: freezes their C++ `aiTaskTree`, disables
/// collision, teleports both peds cleanly to their anchor transforms, and freezes physics solid.
/// `pre_a0` / `pre_a1` optionally record safe separated exit transforms to restore cleanly on exit
/// BEFORE collision is re-enabled (preventing wall/furniture/car capsule overlap & sky launches).
/// `clear_tasks` clears stale climb/vault/follow AI tasks at `tid == 0` for free-roam scenes
/// (`false` for Pipework's Mandy kitchen mission so her `CAnimScene` stays intact).
pub fn request_lock_actors(
    a0: usize,
    pos0: Vec3,
    yaw0: f32,
    a1: usize,
    pos1: Vec3,
    yaw1: f32,
    pre_a0: Option<(Vec3, f32)>,
    pre_a1: Option<(Vec3, f32)>,
    clear_tasks: bool,
) {
    crate::mandy_sink::set_frozen_task_peds(a0, a1);
    clear_all_locked_pos_peds();
    set_protected_scene_peds(a0, a1);
    let Ok(mut st) = STATE.lock() else { return };
    st.locked.clear();
    st.locked.push(LockedActor {
        ped: a0,
        pos: pos0,
        yaw: yaw0,
        teleport_on_drift: true,
        needs_post_blend_sync: false,
        pre_scene: pre_a0,
        clear_tasks,
    });
    st.locked.push(LockedActor {
        ped: a1,
        pos: pos1,
        yaw: yaw1,
        teleport_on_drift: true,
        needs_post_blend_sync: false,
        pre_scene: pre_a1,
        clear_tasks,
    });
    st.entity_cmds.push_back(EntityCmd::Lock { ped: a0, pos: pos0, yaw: yaw0, clear_tasks });
    st.entity_cmds.push_back(EntityCmd::Lock { ped: a1, pos: pos1, yaw: yaw1, clear_tasks });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues hiding Mandy's nearby handheld/counter `CObject` props (such as the wooden cigar box)
/// using GTA 6's real `CEntity::SetIsVisibleForModule` (`0x140B19CC0`, module bit 15, `update_attached = 1`)
/// without detaching or deleting mission props.
pub fn request_hide_nearby_props(mandy_pos: Vec3, _anchor_pos: Vec3) {
    let Ok(mut st) = STATE.lock() else { return };
    st.prop_cmds.push_back(PropCmd::HideNearby { mandy_pos });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues restoring stock visibility on all props hidden during the intimacy scene (`0x140B19CC0`).
pub fn request_restore_hidden_props() {
    let Ok(mut st) = STATE.lock() else { return };
    st.prop_cmds.push_back(PropCmd::RestoreAll);
    HAS_WORK.store(true, Ordering::Release);
}

/// Updates a locked actor's physics/world coordinates immediately (used when nudging alignment live).
pub fn request_move_actor(ped: usize, pos: Vec3, yaw: f32) {
    let Ok(mut st) = STATE.lock() else { return };
    if let Some(la) = st.locked.iter_mut().find(|x| x.ped == ped) {
        la.pos = pos;
        la.yaw = yaw;
    }
    st.entity_cmds.push_back(EntityCmd::Move { ped, pos, yaw });
    HAS_WORK.store(true, Ordering::Release);
}

/// Updates the stored lock coordinates without issuing a mid-crossfade `SET_ENTITY_COORDS` teleport
/// (safe for per-stage offset adjustments smoothly interpolated by `anchor_ped_matrix`; once the
/// stage cross-fade completes, `enforce_keep_locked` syncs `phInst` once cleanly).
pub fn update_locked_target(ped: usize, pos: Vec3, yaw: f32) {
    let Ok(mut st) = STATE.lock() else { return };
    if let Some(la) = st.locked.iter_mut().find(|x| x.ped == ped) {
        la.pos = pos;
        la.yaw = yaw;
        la.needs_post_blend_sync = true;
    }
}

/// Freezes a parked `CVehicle*` for the duration of a car scene so it never rolls away on a slope
/// or shifts when actors detach from the seats; automatically unfrozen by `request_unlock_all()`.
pub fn request_lock_vehicle(veh: usize) {
    if veh == 0 {
        return;
    }
    let Ok(mut st) = STATE.lock() else { return };
    if st.locked_vehicle == Some(veh) {
        return;
    }
    if let Some(prev) = st.locked_vehicle.replace(veh) {
        st.entity_cmds.push_back(EntityCmd::UnlockVehicle { veh: prev });
    }
    st.entity_cmds.push_back(EntityCmd::LockVehicle { veh });
    HAS_WORK.store(true, Ordering::Release);
}

/// Unfreezes all locked actors (and any locked car-scene vehicle), restores pre-scene/car-exit
/// transforms if recorded, and re-enables collision.
pub fn request_unlock_all() {
    let Ok(mut st) = STATE.lock() else { return };
    let prev = std::mem::take(&mut st.locked);
    if prev.is_empty() {
        crate::mandy_sink::clear_all_frozen_task_peds();
        clear_all_locked_pos_peds();
        clear_all_protected_scene_peds();
    }
    let restore_pending = st.atomic_batches.iter().any(|b| b.label == "restore");
    let unlock_not_before = if restore_pending {
        crate::now_ms().saturating_add(220)
    } else {
        0
    };
    for la in prev {
        st.entity_cmds.push_back(EntityCmd::Unlock {
            ped: la.ped,
            restore_pos: la.pre_scene,
            clear_tasks: la.clear_tasks,
            not_before_ms: unlock_not_before,
        });
    }
    if let Some(veh) = st.locked_vehicle.take() {
        st.entity_cmds.push_back(EntityCmd::UnlockVehicle { veh });
    }
    if !st.entity_cmds.is_empty() {
        HAS_WORK.store(true, Ordering::Release);
    }
}

/// Locks a single ped cleanly onto a stripper pole anchor at `tid == 0` (`scrThread::UpdateAll`):
/// disables Havok collision with the solid pole collider, snaps to `(pos, yaw)`, freezes root
/// physics so gravity cannot pull the dancer through the floor, and blocks position drift while
/// `TASK_SCRIPTED_ANIMATION` animates the skeleton freely.
pub fn request_pole_lock(ped: usize, pos: Vec3, yaw: f32) {
    if ped == 0 {
        return;
    }
    let Ok(mut st) = STATE.lock() else { return };
    st.entity_cmds.push_back(EntityCmd::Lock {
        ped,
        pos,
        yaw,
        clear_tasks: false,
    });
    HAS_WORK.store(true, Ordering::Release);
}

/// Repositions a pole-locked ped cleanly at `tid == 0` (`scrThread::UpdateAll`) when switching to a
/// pole move with a different local hand-grip offset relative to the metal pole cylinder.
pub fn request_pole_move(ped: usize, pos: Vec3, yaw: f32) {
    if ped == 0 {
        return;
    }
    let Ok(mut st) = STATE.lock() else { return };
    st.entity_cmds.push_back(EntityCmd::Move { ped, pos, yaw });
    HAS_WORK.store(true, Ordering::Release);
}

/// Unlocks a pole-dancing ped cleanly at `tid == 0` (`scrThread::UpdateAll`), teleporting her to a
/// safe grounded exit point clear of the pole BEFORE unfreezing and re-enabling collision.
pub fn request_pole_unlock(ped: usize, exit_pos: Vec3, exit_yaw: f32) {
    if ped == 0 {
        return;
    }
    clear_locked_pos_ped(ped);
    let Ok(mut st) = STATE.lock() else { return };
    st.entity_cmds.push_back(EntityCmd::Unlock {
        ped,
        restore_pos: Some((exit_pos, exit_yaw)),
        clear_tasks: false,
        not_before_ms: 0,
    });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues a native GTA 6 Type 1 on-screen feed notification to display on the next script tick.
pub fn request_toast(title: &str, body: &str, duration_secs: f32) {
    let Ok(t) = CString::new(title.replace('\0', "")) else { return };
    let Ok(b) = CString::new(body.replace('\0', "")) else { return };
    let Ok(mut st) = STATE.lock() else { return };
    if st.toasts.len() >= 4 {
        st.toasts.pop_front();
    }
    st.toasts.push_back(ToastMsg { title: t, body: b, duration: duration_secs });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues opening GTA 6's native Modal Choice Dialog (Channel 7) on the script thread.
pub fn request_open_modal(title: u32, body: u32, accept: u32, option: u32, back: u32) {
    let Ok(mut st) = STATE.lock() else { return };
    st.modal_cmds.push_back(ModalCmd::Open { title, body, accept, option, back });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues dismissing a live GTA 6 native Modal Dialog (Channel 7) on the script thread.
pub fn request_dismiss_modal(handle: u32) {
    if handle == 0 {
        return;
    }
    let Ok(mut st) = STATE.lock() else { return };
    st.modal_cmds.push_back(ModalCmd::Dismiss { handle });
    HAS_WORK.store(true, Ordering::Release);
}

/// Queues restoring only one actor's stripped pieces & removing any injected nude pieces on them
/// via ONE atomic clothing request (`put_pieces_atomic_locked`).
#[allow(dead_code)]
pub fn request_restore_ped(ped: usize) {
    let Ok(mut st) = STATE.lock() else { return };
    st.atomic_batches.retain(|b| b.ped != ped);
    st.targets.retain(|t| t.ped != ped);
    let mut steps: Vec<(u32, u32, bool)> = Vec::new();
    if let Some(pos) = st.added_nude.iter().position(|(p, _)| *p == ped) {
        let (_, pieces) = st.added_nude.remove(pos);
        for p in pieces {
            steps.push((p.item, p.variant, false));
        }
    }
    if let Some(pos) = st.saved.iter().position(|(p, _)| *p == ped) {
        let (_, pieces) = st.saved.remove(pos);
        for p in pieces {
            let var = if p.variant == 0 { BASE_VARIANT } else { p.variant };
            steps.push((p.item, var, true));
        }
    }
    if !steps.is_empty() {
        st.atomic_batches.push_back(AtomicClothBatch { ped, steps, retries: 0, label: "restore" });
        HAS_WORK.store(true, Ordering::Release);
    }
}

/// Queues removing any injected nude pieces and putting back every clothing piece removed during the scene
/// using ONE atomic game clothing request per ped (`put_pieces_atomic_locked`), retrying cleanly if `flags_busy`.
pub fn request_restore_all() {
    // Allow subsequent scenes to re-pin the male skin-tone genital pack in VRAM after removal.
    LAST_PRELOADED_MALE_SIG.store(u64::MAX, Ordering::Relaxed);
    let Ok(mut st) = STATE.lock() else { return };
    st.atomic_batches.clear();
    st.targets.clear();
    let added = std::mem::take(&mut st.added_nude);
    let saved = std::mem::take(&mut st.saved);

    // Collect distinct peds in order (Jason + Mandy) and build one atomic batch per ped:
    // all injected-nude removals first, then all saved original clothing additions.
    let mut peds: Vec<usize> = Vec::new();
    for (ped, _) in &saved {
        if !peds.contains(ped) {
            peds.push(*ped);
        }
    }
    for (ped, _) in &added {
        if !peds.contains(ped) {
            peds.push(*ped);
        }
    }
    for ped in peds {
        let mut steps: Vec<(u32, u32, bool)> = Vec::new();
        if let Some((_, list)) = added.iter().find(|(p, _)| *p == ped) {
            for pc in list {
                steps.push((pc.item, pc.variant, false));
            }
        }
        if let Some((_, list)) = saved.iter().find(|(p, _)| *p == ped) {
            let desc: Vec<String> = list
                .iter()
                .map(|p| format!("{:#x}:{:#x}(var={:#x})", p.slot, p.item, p.variant))
                .collect();
            tracing::info!(
                "intimacy: atomic restore queued for ped={ped:#x}: {} saved piece(s) [{}]",
                list.len(),
                desc.join(", ")
            );
            for pc in list {
                let var = if pc.variant == 0 { BASE_VARIANT } else { pc.variant };
                steps.push((pc.item, var, true));
            }
        }
        if !steps.is_empty() {
            st.atomic_batches.push_back(AtomicClothBatch { ped, steps, retries: 0, label: "restore" });
        }
    }

    if !st.atomic_batches.is_empty()
        || !st.entity_cmds.is_empty()
        || !st.prop_cmds.is_empty()
        || !st.hidden_objects.is_empty()
        || !st.toasts.is_empty()
        || !st.modal_cmds.is_empty()
    {
        LAST_STEP_MS.store(0, Ordering::Relaxed);
        HAS_WORK.store(true, Ordering::Release);
    } else {
        HAS_WORK.store(false, Ordering::Release);
    }
}

/// Reads `(layer_count_at_154, ped_comp_is_req_mode)` from `CPedComponent*` (`0x140FE83B0` & `0x1405C79A0`).
/// `APPLY_OUTFIT` (`0x1427785DF`) hard-rejects any `add` when `[comp + 0x154] > 0x17` (23).
fn ped_comp_diag(ped: usize) -> Option<(u32, u8)> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let ped_handle = unsafe { rd::<u32>(ped + 0x9C)? };
    unsafe {
        let get_comp: extern "win64" fn(u32) -> usize = std::mem::transmute(b + RVA_GET_PED_COMP);
        let comp = get_comp(ped_handle);
        if comp < 0x1_0000 {
            return None;
        }
        let layers = rd::<u32>(comp + 0x154).unwrap_or(0);
        let is_req_mode: extern "win64" fn(usize) -> u8 = std::mem::transmute(b + RVA_PED_COMP_IS_REQ_MODE);
        Some((layers, is_req_mode(comp)))
    }
}

/// Applies all removals and additions for `ped` in ONE atomic game clothing request
/// (exact verified sequence of `0x143850c10` / `wardrobe.rs:1169-1286`):
/// `req_alloc -> req_init -> req_attach -> req_remove* -> req_add* -> req_submit`.
/// Works natively on BOTH player peds (`kind == 3`) AND preset NPCs like Mandy (`kind == 4`):
/// `ReqAttachInner` (`0x141AD8E10`) clones `worn_pieces` (`[comp + 0x160]`) and `ReqApply`
/// (`0x1427782F0`) passes `r8b = 2` (replace all layers) to `0x1419E4E60`, converting Mandy
/// cleanly to a single composed `kind == 3` layer (`[comp + 0x154] == 1`) instead of stacking
/// `kind == 1` layers past `APPLY_OUTFIT`'s 24-layer limit (`0x1427785DF`).
///
/// Returns `Err(3)` when the ped's clothing state machine is busy (`b94 & 0x80` or `b120 & 0x80`).
unsafe fn put_pieces_atomic_locked(ped: usize, steps: &[(u32, u32, bool)]) -> Result<(), u8> {
    if steps.is_empty() {
        return Ok(());
    }
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return Err(1);
    }
    let Some(ped_handle) = (unsafe { rd::<u32>(ped + 0x9C) }) else { return Err(1) };
    unsafe {
        let get_comp: extern "win64" fn(u32) -> usize = std::mem::transmute(b + RVA_GET_PED_COMP);
        let comp = get_comp(ped_handle);
        if comp < 0x1_0000 {
            return Err(2);
        }
        let get_flags: extern "win64" fn(u32) -> usize = std::mem::transmute(b + RVA_GET_PED_FLAGS);
        let fl = get_flags(ped_handle);
        if fl >= 0x1_0000 {
            let b94 = rd::<u8>(fl + 0x94).unwrap_or(0);
            let b120 = rd::<u8>(fl + 0x120).unwrap_or(0);
            if (b94 & 0x80) != 0 || (b120 & 0x80) != 0 {
                return Err(3);
            }
        }
        let get_info: extern "win64" fn(u32) -> usize = std::mem::transmute(b + RVA_GET_REQ_INFO);
        let info = get_info(ped_handle);
        if info < 0x1_0000 {
            return Err(5);
        }
        let req_flags = rd::<u8>(info + 0x2A).unwrap_or(0);

        let pool = rd::<usize>(b + RVA_PED_POOL).unwrap_or(0);
        if pool < 0x1_0000 {
            return Err(6);
        }
        let (Some(pool_base), Some(pool_stride), Some(pool_flags)) =
            (rd::<usize>(pool), rd::<u32>(pool + 0x08), rd::<usize>(pool + 0x28))
        else {
            return Err(6);
        };
        if pool_stride == 0 || ped < pool_base || pool_flags < 0x1_0000 {
            return Err(6);
        }
        let idx = (ped - pool_base) / (pool_stride as usize);
        let Some(slot_word) = rd::<u32>(pool_flags + idx * 4) else { return Err(6) };
        let guid = (slot_word & 0x07FE_0000) | ((idx as u32) & 0x1_FFFF);

        let req_alloc: extern "win64" fn(*mut u32, *mut [u8; 24], u8) = std::mem::transmute(b + RVA_REQ_ALLOC);
        let req_init: extern "win64" fn(u32) = std::mem::transmute(b + RVA_REQ_INIT);
        let req_attach: extern "win64" fn(usize, u32) = std::mem::transmute(b + RVA_REQ_ATTACH);
        let req_remove: extern "win64" fn(u32, u32) = std::mem::transmute(b + RVA_REQ_REMOVE);
        let req_add: extern "win64" fn(*const [u32; 2], u32, u32, u32) = std::mem::transmute(b + RVA_REQ_ADD);
        let req_submit: extern "win64" fn(u32, u8, *const [usize; 4], *const [usize; 4]) =
            std::mem::transmute(b + RVA_REQ_SUBMIT);

        let mut req_id = 0xFFFF_FFFFu32;
        let mut tmp = [0u8; 24];
        req_alloc(&mut req_id, &mut tmp, req_flags);
        if (req_id as u16) == 0xFFFF {
            return Err(7);
        }
        req_init(req_id);
        req_attach(ped, req_id);
        for &(item, _, add) in steps {
            if !add {
                req_remove(item, req_id);
            }
        }
        for &(item, variant, add) in steps {
            if add {
                if is_non_protag_genitals_item(item) {
                    whitelist_nude_token_locked(b, item, variant);
                }
                let pair = [item, variant];
                req_add(&pair, req_id, 0, 0);
            }
        }

        let ctx1: [u32; 2] = [guid, req_id];
        let ctx2: u32 = req_id;
        let cb1: [usize; 4] = [
            ctx1.as_ptr() as usize,
            b + RVA_CB1_INVOKE,
            b + RVA_CB1_COPY,
            b + RVA_CB_NOOP,
        ];
        let cb2: [usize; 4] = [
            (&ctx2 as *const u32) as usize,
            b + RVA_CB2_INVOKE,
            b + RVA_CB2_COPY,
            b + RVA_CB_NOOP,
        ];
        req_submit(req_id, 1, &cb1, &cb2);
        Ok(())
    }
}

/// Registers an item's `0x92f4b557` genitals token in GTA 6's global whitelist (`0x1478a94e0`,
/// checked by `req_add` at `0x141d8e224..0x141d8e25d`). Rockstar's `0x142773ff0` only whitelists
/// Jason (`0x7d49e472`/`0x76978833`) and Lucia (`0x5ba5864b`/`0x1058a252`/`0xc4a50ff5`), so
/// `req_add` silently rejects Mandy's `0x1ee1_efb2` unless its token is added via `0x142776a40`.
unsafe fn whitelist_nude_token_locked(b: usize, item: u32, variant: u32) {
    unsafe {
        if std::slice::from_raw_parts((b + RVA_GET_NUDE_TOKEN) as *const u8, GET_NUDE_TOKEN_ENTRY.len())
            != GET_NUDE_TOKEN_ENTRY
            || std::slice::from_raw_parts((b + RVA_WHITELIST_ADD) as *const u8, WHITELIST_ADD_ENTRY.len())
                != WHITELIST_ADD_ENTRY
        {
            return;
        }
        let item_def: extern "win64" fn(u32, u32) -> usize = std::mem::transmute(b + RVA_ITEM_DEF);
        let get_token: extern "win64" fn(u32, u32, u32) -> usize = std::mem::transmute(b + RVA_GET_NUDE_TOKEN);
        let whitelist_add: extern "win64" fn(u64) = std::mem::transmute(b + RVA_WHITELIST_ADD);
        let lock: extern "win64" fn(usize) = std::mem::transmute(b + RVA_LOCK);
        let unlock: extern "win64" fn(usize) = std::mem::transmute(b + RVA_UNLOCK);

        let def = item_def(0, item);
        if def < 0x1_0000 {
            return;
        }
        let id = rd::<u32>(def).unwrap_or(item);
        let tag = get_token(id, variant, 0);
        if tag < 0x1_0000 {
            return;
        }
        let token = rd::<u64>(tag + 8).unwrap_or(0);
        if token == 0 {
            return;
        }
        lock(b + RVA_CLOTH_LOCK);
        whitelist_add(token);
        unlock(b + RVA_CLOTH_LOCK);
        tracing::info!("intimacy: whitelisted nude token {token:#018x} for item {item:#010x}/{variant:#010x}");
    }
}

/// Diagnostic helper: logs worn piece count, `CPedComponent` layer count `[comp + 0x154]`,
/// `PedCompIsReqMode`, and whether body genital/nipple/areola slots are present.
pub fn log_worn_summary(label: &str, ped: usize) {
    let list = worn_pieces(ped);
    let has_nip = list.iter().any(|p| p.slot == SLOT_BODYNIPPLES);
    let nip_item = list.iter().find(|p| p.slot == SLOT_BODYNIPPLES).map(|p| p.item).unwrap_or(0);
    let has_areola = list.iter().any(|p| p.slot == SLOT_AREOLAS);
    let has_fgen = list.iter().any(|p| p.slot == SLOT_FEMALE_GENITALS);
    let (fgen_item, fgen_var) = list
        .iter()
        .find(|p| p.slot == SLOT_FEMALE_GENITALS)
        .map(|p| (p.item, p.variant))
        .unwrap_or((0, 0));
    let has_mgen = list.iter().any(|p| p.slot == SLOT_MALE_GENITALS);
    let (mgen_item, mgen_var) = list
        .iter()
        .find(|p| p.slot == SLOT_MALE_GENITALS)
        .map(|p| (p.item, p.variant))
        .unwrap_or((0, 0));
    let fgen_def = item_def_exists(ITEM_FR1_GENITALS);
    let mgen_f_def = item_def_exists(ITEM_MANDY_GENITALS);
    let mnip_def = item_def_exists(ITEM_MANDY_NIPPLES);
    let vare_def = item_def_exists(ITEM_VICKI_AREOLAS);
    let (layers, req_mode) = ped_comp_diag(ped).unwrap_or((u32::MAX, u8::MAX));
    let cloth: Vec<Piece> = list.iter().copied().filter(|&p| piece_should_strip(p, StripLevel::Full)).collect();
    if cloth.is_empty() {
        tracing::info!(
            "intimacy[diag] {label}: ped={ped:#x} worn={} layers={layers} req_mode={req_mode} clothing_pieces=0 male_gen={has_mgen}(item={mgen_item:#x},var={mgen_var:#x}) fem_gen={has_fgen}(item={fgen_item:#x},var={fgen_var:#x},lucia_def={fgen_def},mandy_def={mgen_f_def}) nipples={has_nip}(item={nip_item:#x},mandy_def={mnip_def}) areolas={has_areola}(def={vare_def})",
            list.len()
        );
    } else {
        let slots: Vec<String> = cloth.iter().map(|p| format!("{:#x}:{:#x}", p.slot, p.item)).collect();
        tracing::info!(
            "intimacy[diag] {label}: ped={ped:#x} worn={} layers={layers} req_mode={req_mode} clothing_pieces={} [{}] male_gen={has_mgen}(item={mgen_item:#x},var={mgen_var:#x}) fem_gen={has_fgen}(item={fgen_item:#x},var={fgen_var:#x},lucia_def={fgen_def},mandy_def={mgen_f_def}) nipples={has_nip}(item={nip_item:#x},mandy_def={mnip_def}) areolas={has_areola}(def={vare_def})",
            list.len(),
            cloth.len(),
            slots.join(", ")
        );
    }
}

/// Re-checks active targets every ~450 ms so streamed Vicki/Lucia nude pieces attach promptly
/// via ONE atomic composed batch (`put_pieces_atomic_locked`) and mission scripts cannot re-dress
/// Mandy mid-scene (capped at 6 retries; never stacks raw `RVA_PUT_PIECE` layers).
fn enforce_keep_stripped(now_ms: u64) {
    if now_ms.saturating_sub(LAST_KEEP_MS.load(Ordering::Relaxed)) < 450 {
        return;
    }
    LAST_KEEP_MS.store(now_ms, Ordering::Relaxed);
    let targets: Vec<ActiveTarget> = {
        let Ok(st) = STATE.lock() else { return };
        if st.targets.is_empty() || !st.atomic_batches.is_empty() {
            return;
        }
        st.targets.clone()
    };
    for t in targets {
        if !is_ped_live(t.ped) || t.level == StripLevel::None {
            continue;
        }
        let cur = worn_pieces(t.ped);
        let re_strip: Vec<Piece> = cur
            .iter()
            .copied()
            .filter(|&p| piece_should_strip_for(p, t.level, t.is_female && t.profile.is_mandy))
            .collect();
        let mut re_add = Vec::new();
        if t.is_female && t.nude_retries < 4 {
            for np in required_female_pieces(t.profile, &cur, t.level) {
                if !cur.iter().any(|w| w.item == np.item) && item_def_exists(np.item) {
                    re_add.push(np);
                }
            }
        } else if !t.is_female && !t.male_profile.is_jason && t.nude_retries < 6 {
            for np in required_male_pieces(t.male_profile, &cur, t.level) {
                if !cur.iter().any(|w| w.item == np.item) && item_def_exists(np.item) {
                    re_add.push(np);
                }
            }
        }
        if !re_strip.is_empty() || !re_add.is_empty() {
            if let Ok(mut st) = STATE.lock() {
                let st = &mut *st;
                let mut steps: Vec<(u32, u32, bool)> = Vec::new();
                for p in re_strip {
                    steps.push((p.item, p.variant, false));
                }
                if !re_add.is_empty() {
                    if let Some(at) = st.targets.iter_mut().find(|x| x.ped == t.ped) {
                        at.nude_retries = at.nude_retries.saturating_add(1);
                    }
                    let added_entry = if let Some((_, list)) = st.added_nude.iter_mut().find(|(p, _)| *p == t.ped) {
                        list
                    } else {
                        st.added_nude.push((t.ped, Vec::new()));
                        &mut st.added_nude.last_mut().unwrap().1
                    };
                    for p in re_add {
                        if !added_entry.contains(&p) {
                            added_entry.push(p);
                        }
                        let var = if p.variant == 0 { BASE_VARIANT } else { p.variant };
                        steps.push((p.item, var, true));
                    }
                }
                if !steps.is_empty() {
                    st.atomic_batches.push_back(AtomicClothBatch {
                        ped: t.ped,
                        steps,
                        retries: 0,
                        label: "keep_stripped",
                    });
                    HAS_WORK.store(true, Ordering::Release);
                }
            }
        }
    }
}

/// Periodically keeps locked actors frozen and hidden nearby props invisible mid-scene.
fn enforce_keep_locked(now_ms: u64) {
    if now_ms.saturating_sub(LAST_LOCK_KEEP_MS.load(Ordering::Relaxed)) < 150 {
        return;
    }
    LAST_LOCK_KEEP_MS.store(now_ms, Ordering::Relaxed);
    let blending = crate::skeleton::is_blending();
    let (locked, hidden_objs): (Vec<LockedActor>, Vec<usize>) = {
        let Ok(mut st) = STATE.lock() else { return };
        if st.locked.is_empty() && st.hidden_objects.is_empty() {
            return;
        }
        let snap = st.locked.clone();
        if !blending {
            for la in &mut st.locked {
                la.needs_post_blend_sync = false;
            }
        }
        (snap, st.hidden_objects.clone())
    };
    for la in locked {
        if !is_ped_live(la.ped) {
            continue;
        }
        unsafe {
            if la.teleport_on_drift && !blending {
                if la.needs_post_blend_sync {
                    // Sync physics collider once cleanly after a stage cross-fade finishes.
                    set_entity_collision_locked(la.ped, false);
                    with_allowed_locked_move(|| set_entity_coords_locked(la.ped, la.pos, la.yaw));
                } else if let Some(cur_pos) = entity_world_pos(la.ped) {
                    let drift_dist = cur_pos.dist(la.pos);
                    if drift_dist > 0.08 {
                        tracing::info!(
                            "intimacy: actor ped={:#x} drifted {:.2}m from locked anchor cur=({:.2},{:.2},{:.2}) target=({:.2},{:.2},{:.2}) -> re-locking",
                            la.ped,
                            drift_dist,
                            cur_pos.x,
                            cur_pos.y,
                            cur_pos.z,
                            la.pos.x,
                            la.pos.y,
                            la.pos.z,
                        );
                        set_entity_collision_locked(la.ped, false);
                        with_allowed_locked_move(|| set_entity_coords_locked(la.ped, la.pos, la.yaw));
                    }
                }
            }
            freeze_entity_locked(la.ped, true);
        }
    }
    for obj in hidden_objs {
        if !is_object_live(obj) {
            continue;
        }
        let flags = unsafe { rd::<u32>(obj + 0x34) }.unwrap_or(0);
        if (flags & 1) != 0 {
            unsafe { set_object_visible_locked(obj, false) };
        }
    }
}

/// Executes queued entity commands, prop visibility commands, native feed toasts, and at most one
/// clothing step on the game's script thread (caller holds `RVA_NATIVES_LOCK`).
///
/// `allow_entity_cmds` MUST only be `true` when called from `scrThread::UpdateAll` (where TLS
/// `+0x1478` is NULL so `FREEZE_ENTITY_POSITION` always uses consistent `tid == 0` for both
/// `InsertOverride` and `RemoveOverride`). Inside `hook_unlock` (`allow_entity_cmds == false`),
/// an arbitrary `scrThread` owns TLS `+0x1478` (`tid != 0`), so entity freeze/unlock commands are
/// deferred to the immediately following `hook_scr_update_all` tick (`tid == 0`).
fn pump_one_locked(now_ms: u64, allow_entity_cmds: bool) {
    // 1) Drain immediate entity freeze / collision / teleport, prop visibility, toast, and native modal commands.
    let (cmds, prop_cmds, toasts, modal_cmds) = {
        let Ok(mut st) = STATE.lock() else { return };
        let cmds: Vec<EntityCmd> = if allow_entity_cmds {
            let pending_cmds: Vec<EntityCmd> = st.entity_cmds.drain(..).collect();
            let mut ready = Vec::new();
            let mut deferred = VecDeque::new();
            for cmd in pending_cmds {
                match cmd {
                    EntityCmd::Unlock { ped, not_before_ms, .. }
                        if not_before_ms > 0
                            && (now_ms < not_before_ms
                                || st.atomic_batches.iter().any(|b| b.ped == ped && b.label == "restore")) =>
                    {
                        deferred.push_back(cmd);
                    }
                    other => ready.push(other),
                }
            }
            st.entity_cmds = deferred;
            ready
        } else {
            Vec::new()
        };
        let prop_cmds: Vec<PropCmd> = if allow_entity_cmds { st.prop_cmds.drain(..).collect() } else { Vec::new() };
        let toasts: Vec<ToastMsg> = st.toasts.drain(..).collect();
        let modal_cmds: Vec<ModalCmd> = st.modal_cmds.drain(..).collect();
        (cmds, prop_cmds, toasts, modal_cmds)
    };
    // Run prop hide/restore commands BEFORE entity teleports so `HideNearby` scans while Mandy is
    // still standing right next to her wooden cigar box on the counter.
    for pcmd in prop_cmds {
        match pcmd {
            PropCmd::HideNearby { mandy_pos } => {
                // Note: ped `entity_world_pos.z` is already hip/waist height (~1.0 m above floor), NOT feet.
                // Scan `hm <= 0.85 m` and `z in [mandy_pos.z - 0.90, mandy_pos.z + 0.60]` around Mandy's
                // pre-scene counter mark so we hide the wooden cigar box (+ its attached hinged lid via
                // `update_attached = 1`) whether held in her hands (`0.12 m`) or resting on the counter
                // (`0.45..0.80 m`); every hidden prop is restored cleanly via `SetIsVisibleForModule` on exit.
                let z_min = mandy_pos.z - 0.90;
                let z_max = mandy_pos.z + 0.60;
                let mut candidates: Vec<(f32, usize, Vec3)> = Vec::new();
                let mut nearest_any: Option<(f32, usize, Vec3)> = None;
                let stats = for_each_live_object(|obj, pos| {
                    if pos.z < z_min || pos.z > z_max {
                        return;
                    }
                    let hm = ((pos.x - mandy_pos.x).powi(2) + (pos.y - mandy_pos.y).powi(2)).sqrt();
                    if nearest_any.map_or(true, |n| hm < n.0) {
                        nearest_any = Some((hm, obj, pos));
                    }
                    if hm <= 0.85 {
                        candidates.push((hm, obj, pos));
                    }
                });
                candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
                candidates.truncate(16);
                let mut newly_hidden = 0usize;
                if let Ok(mut st) = STATE.lock() {
                    for (d, obj, pos) in candidates {
                        unsafe { set_object_visible_locked(obj, false) };
                        let post_vis = unsafe { rd::<u32>(obj + 0x34) }.unwrap_or(0) & 1;
                        if !st.hidden_objects.contains(&obj) {
                            st.hidden_objects.push(obj);
                            newly_hidden += 1;
                            tracing::info!(
                                "intimacy: hid nearby prop CObject={obj:#x} at ({:.2}, {:.2}, {:.2}) hdist={:.2}m vis_bit={post_vis} mandy=({:.2},{:.2},{:.2}) (pool_count={} live={})",
                                pos.x,
                                pos.y,
                                pos.z,
                                d,
                                mandy_pos.x,
                                mandy_pos.y,
                                mandy_pos.z,
                                stats.count,
                                stats.live
                            );
                        }
                    }
                }
                if newly_hidden == 0 {
                    if let Some((nd, nobj, npos)) = nearest_any {
                        tracing::info!(
                            "intimacy: HideNearby scanned CObjectPool(ptr={:#x} stride={:#x} count={} live={}) z=[{:.2}..{:.2}] around mandy=({:.2},{:.2},{:.2}) -> 0 within 0.85m; nearest CObject={nobj:#x} at ({:.2},{:.2},{:.2}) hdist={:.2}m",
                            stats.pool,
                            stats.stride,
                            stats.count,
                            stats.live,
                            z_min,
                            z_max,
                            mandy_pos.x,
                            mandy_pos.y,
                            mandy_pos.z,
                            npos.x,
                            npos.y,
                            npos.z,
                            nd
                        );
                    } else {
                        tracing::info!(
                            "intimacy: HideNearby scanned CObjectPool(ptr={:#x} stride={:#x} count={} live={}) z=[{:.2}..{:.2}] -> 0 matching live objects",
                            stats.pool,
                            stats.stride,
                            stats.count,
                            stats.live,
                            z_min,
                            z_max
                        );
                    }
                }
            }
            PropCmd::RestoreAll => {
                let objs: Vec<usize> = {
                    let Ok(mut st) = STATE.lock() else { continue };
                    std::mem::take(&mut st.hidden_objects)
                };
                let mut restored = 0usize;
                for obj in objs {
                    if is_object_live(obj) {
                        unsafe { set_object_visible_locked(obj, true) };
                        restored += 1;
                    }
                }
                if restored > 0 {
                    tracing::info!("intimacy: restored visibility on {restored} hidden prop(s)");
                }
            }
        }
    }

    for cmd in cmds {
        match cmd {
            EntityCmd::FreezeInPlace { ped } => {
                if is_ped_live(ped) {
                    unsafe { freeze_entity_locked(ped, true) };
                    add_locked_pos_ped(ped);
                    tracing::info!("intimacy: froze ped={ped:#x} in place while native choice modal is open");
                }
            }
            EntityCmd::Lock { ped, pos, yaw, clear_tasks } => {
                if is_ped_live(ped) {
                    unsafe {
                        // Safe ONLY here (`allow_entity_cmds == true` inside `scrThread::UpdateAll`, `tid == 0`,
                        // zero parallel ped-task workers running): clear stale free-roam climb/vault/follow tasks
                        // so physics velocity never keeps integrating during the scene. Pipework mission keeps tasks.
                        if clear_tasks {
                            clear_ped_tasks_immediately_locked(ped);
                        }
                        set_entity_collision_locked(ped, false);
                        with_allowed_locked_move(|| set_entity_coords_locked(ped, pos, yaw));
                        freeze_entity_locked(ped, true);
                    }
                    add_locked_pos_ped(ped);
                    tracing::info!(
                        "intimacy: locked ped={ped:#x} at ({:.2}, {:.2}, {:.2}) yaw={:.2} (collision off, frozen, pos_lock on, clear_tasks={clear_tasks})",
                        pos.x,
                        pos.y,
                        pos.z,
                        yaw
                    );
                }
            }
            EntityCmd::Move { ped, pos, yaw } => {
                if is_ped_live(ped) {
                    unsafe {
                        with_allowed_locked_move(|| set_entity_coords_locked(ped, pos, yaw));
                        freeze_entity_locked(ped, true);
                    }
                }
            }
            EntityCmd::Unlock { ped, restore_pos, clear_tasks, .. } => {
                clear_locked_pos_ped(ped);
                clear_protected_scene_ped(ped);
                crate::mandy_sink::clear_frozen_task_ped(ped);
                if is_ped_live(ped) {
                    unsafe {
                        if clear_tasks {
                            clear_ped_tasks_immediately_locked(ped);
                        }
                        if let Some((pos, yaw)) = restore_pos {
                            with_allowed_locked_move(|| set_entity_coords_locked(ped, pos, yaw));
                        }
                        freeze_entity_locked(ped, false);
                        set_entity_collision_locked(ped, true);
                    }
                    let after = entity_world_pos(ped).unwrap_or(Vec3::ZERO);
                    tracing::info!(
                        "intimacy: unlocked ped={ped:#x} (unfrozen tid=0, collision on, clear_tasks={clear_tasks}, restored_pos={}, pos=({:.2},{:.2},{:.2}))",
                        restore_pos.is_some(),
                        after.x,
                        after.y,
                        after.z
                    );
                }
            }
            EntityCmd::LockVehicle { veh } => {
                unsafe { freeze_vehicle_locked(veh, true) };
                tracing::info!("intimacy: froze parked car CVehicle={veh:#x} for car scene");
            }
            EntityCmd::UnlockVehicle { veh } => {
                unsafe { freeze_vehicle_locked(veh, false) };
                tracing::info!("intimacy: unfroze parked car CVehicle={veh:#x} on scene exit");
            }
        }
    }

    // 2) Drain queued GTA 6 native Type 1 feed toasts and Channel 7 native modal choice dialogs.
    for msg in toasts {
        let ok = unsafe { post_feed_toast_locked(&msg.title, &msg.body, msg.duration) };
        if !ok {
            tracing::debug!("intimacy: feed toast skipped (feed system not initialized yet)");
        }
    }
    for mc in modal_cmds {
        match mc {
            ModalCmd::Open { title, body, accept, option, back } => {
                let handle = unsafe { post_modal_dialog_locked(title, body, accept, option, back) };
                crate::native_ui::on_modal_posted(handle);
            }
            ModalCmd::Dismiss { handle } => unsafe {
                dismiss_modal_dialog_locked(handle);
            },
        }
    }

    // 3) Keep locked actors frozen & prevent mission scripts from walking Mandy away (ONLY at tid == 0).
    if allow_entity_cmds {
        enforce_keep_locked(now_ms);
    }

    enforce_keep_stripped(now_ms);

    // 4) Drain atomic clothing batches (strip, keep_stripped, and post-exit restore — 1 atomic
    //    `req_alloc -> req_submit` per ped, retrying cleanly on `Err(3)` flags_busy; ZERO raw `PutPiece`
    //    fallback so `APPLY_OUTFIT`'s 24-layer limit `[comp + 0x154] <= 23` is never overflowed).
    //    Distinct peds (Jason + Mandy) can submit in the same pump so both strip/restore immediately.
    if now_ms.saturating_sub(LAST_STEP_MS.load(Ordering::Relaxed)) >= 40 {
        let mut submitted_peds: [usize; 2] = [0; 2];
        let mut submitted_count = 0usize;
        for _ in 0..2 {
            let batch_opt = {
                let Ok(mut st) = STATE.lock() else { return };
                let idx = st
                    .atomic_batches
                    .iter()
                    .position(|b| !submitted_peds[..submitted_count].contains(&b.ped));
                idx.and_then(|i| st.atomic_batches.remove(i))
            };
            let Some(mut batch) = batch_opt else { break };
            LAST_STEP_MS.store(now_ms, Ordering::Relaxed);
            submitted_peds[submitted_count] = batch.ped;
            submitted_count += 1;
            if is_ped_live(batch.ped) {
                let (layers_before, req_mode_before) = ped_comp_diag(batch.ped).unwrap_or((u32::MAX, u8::MAX));
                let res = unsafe { put_pieces_atomic_locked(batch.ped, &batch.steps) };
                match res {
                    Ok(()) => {
                        tracing::info!(
                            "intimacy: atomic outfit '{}' submitted for ped={:#x} ({} step(s), retries={}, layers={layers_before}, req_mode={req_mode_before})",
                            batch.label,
                            batch.ped,
                            batch.steps.len(),
                            batch.retries
                        );
                    }
                    Err(3) if batch.retries < 60 => {
                        batch.retries = batch.retries.saturating_add(1);
                        if let Ok(mut st) = STATE.lock() {
                            st.atomic_batches.push_back(batch);
                        }
                    }
                    Err(code) => {
                        tracing::warn!(
                            "intimacy: atomic outfit '{}' FAILED for ped={:#x} with Err({code}) after {} retries (layers={layers_before}, req_mode={req_mode_before})",
                            batch.label,
                            batch.ped,
                            batch.retries
                        );
                    }
                }
            }
        }
    }

    let still_busy = {
        let Ok(st) = STATE.lock() else { return };
        !st.atomic_batches.is_empty()
            || !st.targets.is_empty()
            || !st.locked.is_empty()
            || !st.entity_cmds.is_empty()
            || !st.prop_cmds.is_empty()
            || !st.hidden_objects.is_empty()
            || !st.toasts.is_empty()
            || !st.modal_cmds.is_empty()
    };
    HAS_WORK.store(still_busy, Ordering::Release);
}

/// Runs `f` on the main script thread (`tid == 0`) while holding `RVA_NATIVES_LOCK` safely
/// (re-entrancy guarded via `IN_HOOK` and releasing via `ORIG_UNLOCK`).
pub(crate) fn with_natives_lock(f: impl FnOnce()) {
    let b = base();
    if b == 0 {
        return;
    }
    let entered = IN_HOOK.with(|flag| {
        if flag.get() {
            false
        } else {
            flag.set(true);
            true
        }
    });
    if !entered {
        return;
    }
    let lock_ptr = b + RVA_NATIVES_LOCK;
    let lock_fn: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(b + RVA_LOCK) };
    let unlock_addr = ORIG_UNLOCK.load(Ordering::Acquire);
    let unlock_fn: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(if unlock_addr != 0 { unlock_addr } else { b + RVA_UNLOCK }) };
    unsafe {
        lock_fn(lock_ptr);
        f();
        unlock_fn(lock_ptr);
    }
    IN_HOOK.with(|flag| flag.set(false));
}

/// Pumps the intimacy script-thread command queue directly from `scrThread::UpdateAll` while
/// all Rockstar `scrThread`s are paused (so no game script is calling `RVA_UNLOCK(RVA_NATIVES_LOCK)`).
/// Acquires `RVA_NATIVES_LOCK` via `RVA_LOCK`, runs `pump_one_locked`, and releases via `ORIG_UNLOCK`.
pub(crate) fn pump_under_natives_lock() {
    if !HAS_WORK.load(Ordering::Acquire) {
        return;
    }
    with_natives_lock(|| pump_one_locked(crate::now_ms(), true));
}

/// Detour of the every-frame main-thread streaming-safe tick (`0x140C4CE10`, same frame site
/// proven by `swap/wears.rs` `EVERY_FRAME_TARGET`). Requests Vicki's chest pack, Lucia's `fr1`
/// nude pieces, and Mandy's bikini pack via `RVA_LOAD_LOOK` within 1 frame (<33ms) of scene start
/// without racing the streaming scratch buffer `[0x14764B400 + 0x0C]`.
pub extern "win64" fn hook_every_frame_stream() {
    let preload_ped = PRELOAD_PED.load(Ordering::Acquire);
    let preload_male_ped = PRELOAD_MALE_PED.load(Ordering::Acquire);
    let preload_look = PRELOAD_LOOK_PENDING.load(Ordering::Acquire);
    if preload_ped != 0 || preload_male_ped != 0 || preload_look {
        let entered = IN_STREAM_HOOK.with(|f| {
            if f.get() {
                false
            } else {
                f.set(true);
                true
            }
        });
        if entered {
            if preload_look && PRELOAD_LOOK_PENDING.swap(false, Ordering::AcqRel) {
                let job = PRELOAD_LOOK.lock().ok().and_then(|mut g| g.take());
                if let Some((model_idx, look12)) = job {
                    let (resolved, loaded) = crate::rva::request_load_look_on_stream_thread(model_idx, look12);
                    if let Ok(mut done) = PRELOAD_LOOK_DONE.lock() {
                        *done = Some((model_idx, resolved, loaded));
                    }
                }
            }
            if preload_ped != 0 {
                let ped = PRELOAD_PED.swap(0, Ordering::AcqRel);
                if ped != 0 && is_ped_live(ped) {
                    let prof = resolve_female_profile(ped);
                    let model_num = ped_model_number(ped).unwrap_or(u32::MAX);
                    let sig = ((model_num as u64) << 32) | (prof.genitals as u64);
                    let prev_sig = if model_num != u32::MAX {
                        LAST_PRELOADED_FEMALE_SIG.swap(sig, Ordering::AcqRel)
                    } else {
                        u64::MAX
                    };
                    if model_num == u32::MAX || prev_sig != sig {
                        preload_mandy_nude_files(ped, prof.is_mandy, prof.genitals);
                    }
                }
            }
            if preload_male_ped != 0 {
                let ped = PRELOAD_MALE_PED.swap(0, Ordering::AcqRel);
                if ped != 0 && is_ped_live(ped) && !is_jason_ped(ped) {
                    let prof = resolve_male_profile(ped);
                    let model_num = ped_model_number(ped).unwrap_or(u32::MAX);
                    let sig = ((model_num as u64) << 32) | (prof.genitals as u64);
                    let now = crate::now_ms();
                    let prev_sig = LAST_PRELOADED_MALE_SIG.load(Ordering::Acquire);
                    let age_ms = now.saturating_sub(LAST_PRELOADED_MALE_MS.load(Ordering::Acquire));
                    if model_num == u32::MAX || prev_sig != sig || age_ms >= 15_000 {
                        if model_num != u32::MAX {
                            LAST_PRELOADED_MALE_SIG.store(sig, Ordering::Release);
                        }
                        LAST_PRELOADED_MALE_MS.store(now, Ordering::Release);
                        preload_male_nude_files(ped, prof.genitals);
                    }
                }
            }
            IN_STREAM_HOOK.with(|f| f.set(false));
        }
    }

    let orig_addr = ORIG_EVERY_FRAME_STREAM.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn() = unsafe { std::mem::transmute(orig_addr) };
        orig();
    }
}

/// Detour of `CPed::SetMatrix(CPed*, const Mat34V*, u8 updPhys, u8 updBounds, u8 warp)` (`0x14506E300`).
/// Blocks unauthorized engine snap-backs to locked scene actors (preventing 0.84m counter snaps and
/// `smhGroom` hair thrashing) while allowing our own `set_entity_coords_locked` calls through cleanly.
pub extern "win64" fn hook_ped_set_matrix(this: usize, mat: usize, upd_phys: u8, upd_bounds: u8, warp: u8) {
    if is_locked_pos_ped(this) && !ALLOW_LOCKED_MOVE.with(|c| c.get()) {
        let n = BLOCKED_POS_WRITES.fetch_add(1, Ordering::Relaxed);
        if n < 6 {
            let pos = if is_valid_ptr(mat) {
                unsafe { rd::<[u32; 4]>(mat + 0x30) }.map(unpack_world_pos)
            } else {
                None
            };
            tracing::info!(
                "intimacy: blocked unauthorized CPed::SetMatrix #{n} on locked ped={this:#x} (upd_phys={upd_phys} warp={warp} raw_pos={pos:?})"
            );
        }
        return;
    }
    if POST_RESUME_WATCH_PED.load(Ordering::Acquire) == this && !ALLOW_LOCKED_MOVE.with(|c| c.get()) {
        let now = crate::now_ms();
        let until = POST_RESUME_WATCH_UNTIL_MS.load(Ordering::Acquire);
        if now <= until {
            if let (Some(cur), Some(new_raw)) = (
                entity_world_pos(this),
                if is_valid_ptr(mat) { unsafe { rd::<[u32; 4]>(mat + 0x30) } } else { None },
            ) {
                let new_pos = unpack_world_pos(new_raw);
                let dist = cur.dist(new_pos);
                if dist > 1.5 {
                    tracing::warn!(
                        "intimacy[diag] post-resume CPed::SetMatrix jump on ped={this:#x}: ({:.2},{:.2},{:.2}) -> ({:.2},{:.2},{:.2}) dist={:.2}m (upd_phys={upd_phys} warp={warp})",
                        cur.x, cur.y, cur.z, new_pos.x, new_pos.y, new_pos.z, dist
                    );
                }
            }
        } else {
            POST_RESUME_WATCH_PED.store(0, Ordering::Release);
        }
    }
    let orig_addr = ORIG_PED_SET_MATRIX.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, usize, u8, u8, u8) = unsafe { std::mem::transmute(orig_addr) };
        orig(this, mat, upd_phys, upd_bounds, warp);
    }
}

/// Detour of `CEntity::SetPosition(CEntity*, const Vec3V*, u8 updPhys, u8 updBounds, u8 warp)` (`0x1452AE150`).
/// Blocks unauthorized engine position overwrites to locked scene actors while allowing our own
/// `set_entity_coords_locked` calls through cleanly.
pub extern "win64" fn hook_entity_set_position(this: usize, pos_ptr: usize, upd_phys: u8, upd_bounds: u8, warp: u8) {
    if is_locked_pos_ped(this) && !ALLOW_LOCKED_MOVE.with(|c| c.get()) {
        let n = BLOCKED_POS_WRITES.fetch_add(1, Ordering::Relaxed);
        if n < 6 {
            let v = if is_valid_ptr(pos_ptr) {
                unsafe { rd::<[f32; 3]>(pos_ptr) }
            } else {
                None
            };
            tracing::info!(
                "intimacy: blocked unauthorized CEntity::SetPosition #{n} on locked ped={this:#x} (upd_phys={upd_phys} warp={warp} attempted={v:?})"
            );
        }
        return;
    }
    if POST_RESUME_WATCH_PED.load(Ordering::Acquire) == this && !ALLOW_LOCKED_MOVE.with(|c| c.get()) {
        let now = crate::now_ms();
        let until = POST_RESUME_WATCH_UNTIL_MS.load(Ordering::Acquire);
        if now <= until {
            if let (Some(cur), Some(v)) = (
                entity_world_pos(this),
                if is_valid_ptr(pos_ptr) { unsafe { rd::<[f32; 3]>(pos_ptr) } } else { None },
            ) {
                let new_pos = Vec3::new(v[0], v[1], v[2]);
                let dist = cur.dist(new_pos);
                if dist > 1.5 {
                    tracing::warn!(
                        "intimacy[diag] post-resume CEntity::SetPosition jump on ped={this:#x}: ({:.2},{:.2},{:.2}) -> ({:.2},{:.2},{:.2}) dist={:.2}m (upd_phys={upd_phys} warp={warp})",
                        cur.x, cur.y, cur.z, new_pos.x, new_pos.y, new_pos.z, dist
                    );
                }
            }
        } else {
            POST_RESUME_WATCH_PED.store(0, Ordering::Release);
        }
    }
    let orig_addr = ORIG_ENTITY_SET_POSITION.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, usize, u8, u8, u8) = unsafe { std::mem::transmute(orig_addr) };
        orig(this, pos_ptr, upd_phys, upd_bounds, warp);
    }
}

/// Detour of `CanPedBeDeleted(CPed*, u8 allow_flag) -> u8` (`0x1450C1070`).
/// Prevents `CPedPopulation` and scenario cleanup (`0x144A7xxxx`) from selecting an active
/// VISF ambient/nudist-beach partner for recycling while the scene or choice modal is running.
pub extern "win64" fn hook_can_ped_be_deleted(ped: usize, allow_flag: u8) -> u8 {
    if is_protected_scene_ped(ped) {
        let n = BLOCKED_CAN_DELETE.fetch_add(1, Ordering::Relaxed);
        if n < 4 {
            tracing::info!(
                "intimacy: blocked CanPedBeDeleted #{n} on protected scene ped={ped:#x} (allow_flag={allow_flag})"
            );
        }
        return 0;
    }
    let orig_addr = ORIG_CAN_PED_BE_DELETED.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, u8) -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig(ped, allow_flag)
    } else {
        1
    }
}

/// Detour of `CEntity::QueueDestroy(CEntity*) -> u8` (`0x1409EA7E0`).
/// Backstop guard across all 86 entity-despawn callers so a protected VISF ambient/nudist-beach
/// partner can never be queued for destruction mid-scene. Returns `0` (same native return value
/// as the function's built-in already-queued guard).
pub extern "win64" fn hook_queue_destroy_entity(entity: usize) -> u8 {
    if is_protected_scene_ped(entity) {
        let n = BLOCKED_QUEUE_DESTROY.fetch_add(1, Ordering::Relaxed);
        if n < 4 {
            tracing::info!(
                "intimacy: blocked CEntity::QueueDestroy #{n} on protected scene ped={entity:#x}"
            );
        }
        return 0;
    }
    let orig_addr = ORIG_QUEUE_DESTROY_ENTITY.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize) -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig(entity)
    } else {
        0
    }
}

/// Detour of `CPed::Destroy(CPed* ped, u8 flag) -> u8` (`0x14124D700`).
/// Single engine funnel for ALL 10 ped destruction sites — including GTA 6's population/area
/// cleanup sweep (`0x141AA60E0`) which bypasses `CEntity::QueueDestroy` (`0x1409EA7E0`) for
/// `kind == 3` peds and previously deleted locked ambient car-sex clients 52ms into a scene.
/// Returns `0` (native no-op/failed return handled cleanly by both `0x14138BBC5` and `0x141AA60E0`).
pub extern "win64" fn hook_destroy_ped(ped: usize, flag: u8) -> u8 {
    if is_protected_scene_ped(ped) {
        let n = BLOCKED_DESTROY_PED.fetch_add(1, Ordering::Relaxed);
        if n < 4 {
            tracing::info!(
                "intimacy: blocked CPed::Destroy #{n} on protected scene ped={ped:#x} (flag={flag})"
            );
        }
        return 0;
    }
    let orig_addr = ORIG_DESTROY_PED.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, u8) -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig(ped, flag)
    } else {
        0
    }
}

/// Detour of `CVehicle::Destroy(CVehicle* veh, u8 flag) -> u8` (`0x142363D20`).
/// Closes all 8 direct vehicle-destruction paths for protected escort/car-sex vehicles.
pub extern "win64" fn hook_destroy_vehicle(veh: usize, flag: u8) -> u8 {
    if is_protected_scene_ped(veh) {
        let n = BLOCKED_DESTROY_VEHICLE.fetch_add(1, Ordering::Relaxed);
        if n < 4 {
            tracing::info!(
                "intimacy: blocked CVehicle::Destroy #{n} on protected scene veh={veh:#x} (flag={flag})"
            );
        }
        return 0;
    }
    let orig_addr = ORIG_DESTROY_VEHICLE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, u8) -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig(veh, flag)
    } else {
        0
    }
}

/// Standalone detour of `RVA_UNLOCK` (`0x04D9_DAB0`).
/// Runs our clothing/nude-piece queue on the game's script thread right before `RVA_NATIVES_LOCK` is released.
/// Zero cost (single pointer compare + atomic load) when idle, and zero edits to `larp-mods/src/undress.rs`.
pub extern "win64" fn hook_unlock(mtx: usize) {
    let b = base();
    if b != 0 && mtx == b + RVA_NATIVES_LOCK {
        let undress_work = HAS_WORK.load(Ordering::Acquire);
        let bootycall_work = crate::bootycall::has_script_work();
        let fappages_prompt_work = crate::fappages::has_prompt_work();
        let pester_prompt_work = crate::pester::has_prompt_work();
        let escort_work = crate::escort::has_script_work();
        if undress_work || bootycall_work || fappages_prompt_work || pester_prompt_work || escort_work {
            let entered = IN_HOOK.with(|f| {
                if f.get() {
                    false
                } else {
                    f.set(true);
                    true
                }
            });
            if entered {
                if undress_work {
                    pump_one_locked(crate::now_ms(), false);
                }
                if bootycall_work {
                    unsafe { crate::bootycall::pump_script_thread_locked(crate::now_ms()) };
                }
                if fappages_prompt_work {
                    crate::fappages::pump_prompt_script_thread_locked();
                }
                if pester_prompt_work {
                    crate::pester::pump_prompt_script_thread_locked();
                }
                if escort_work {
                    unsafe { crate::escort::pump_script_thread_locked(crate::now_ms()) };
                }
                IN_HOOK.with(|f| f.set(false));
            }
        }
    }

    let orig_addr = ORIG_UNLOCK.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(mtx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn female_nude_profiles_select_exact_streamed_genital_variants() {
        let mandy = FemaleNudeProfile::mandy();
        assert_eq!(mandy.genitals, ITEM_MANDY_GENITALS);
        assert_eq!(mandy.genitals_variant, BASE_VARIANT);

        let pricilla = FemaleNudeProfile::stripper(0x768F_20FB, 0x5B0D_65BE, 0, ITEM_GENITALS_LIGHT_CAU);
        assert_eq!(pricilla.genitals_variant, GENITAL_VARIANT_V2);

        let mona = FemaleNudeProfile::stripper(0x42D6_759A, 0xB3AC_D627, 0, ITEM_GENITALS_DEEP_BROWN);
        assert_eq!(mona.genitals_variant, GENITAL_VARIANT_V2);

        let malena = FemaleNudeProfile::stripper(0x1E03_60B1, 0x7998_A2D4, 0, ITEM_GENITALS_FAIR_ASIAN);
        assert_eq!(malena.genitals_variant, GENITAL_VARIANT_V2);

        let vanessa = FemaleNudeProfile::stripper(0xC132_81A0, 0x7998_A2D4, 0, ITEM_GENITALS_OLIVE_LATINA);
        assert_eq!(vanessa.genitals_variant, GENITAL_VARIANT_V4);

        let vicki = FemaleNudeProfile::stripper(0xC4F3_ABEA, 0xB6EB_5CA8, 0xCE4D_EE0E, ITEM_GENITALS_VICKI_TAN);
        assert_eq!(vicki.genitals_variant, BASE_VARIANT);
    }

    #[test]
    fn swapped_female_body_selects_matched_mandy_or_vicki_profile() {
        let mandy_worn = [
            Piece { item: ITEM_MANDY_BODYUPPERS, variant: BASE_VARIANT, slot: 0 },
            Piece { item: ITEM_MANDY_BODYLOWERS, variant: BASE_VARIANT, slot: 0 },
        ];
        let mandy_prof = detect_swapped_female_profile(&mandy_worn).expect("Mandy body should be detected");
        assert_eq!(mandy_prof, FemaleNudeProfile::mandy());
        assert_eq!(mandy_prof.genitals, ITEM_MANDY_GENITALS);
        assert_eq!(mandy_prof.nipples, ITEM_MANDY_NIPPLES);

        // Even if Lucia's default genitals were left in SLOT_FEMALE_GENITALS, Mandy's profile overrides them.
        let stale_lucia_gen = [
            Piece { item: ITEM_MANDY_BODYLOWERS, variant: BASE_VARIANT, slot: 0 },
            Piece { item: ITEM_FR1_GENITALS, variant: BASE_VARIANT, slot: SLOT_FEMALE_GENITALS },
        ];
        let req = required_female_pieces(mandy_prof, &stale_lucia_gen, StripLevel::Full);
        assert!(req.iter().any(|p| p.item == ITEM_MANDY_GENITALS && p.variant == BASE_VARIANT));

        let vicki_worn = [Piece { item: ITEM_VICKI_BODYLOWERS, variant: BASE_VARIANT, slot: 0 }];
        let vicki_prof = detect_swapped_female_profile(&vicki_worn).expect("Vicki body should be detected");
        assert_eq!(vicki_prof.genitals, ITEM_GENITALS_VICKI_TAN);
        assert_eq!(vicki_prof.genitals_variant, BASE_VARIANT);
        assert_eq!(vicki_prof.nipples, ITEM_VICKI_NIPPLES);
        assert_eq!(vicki_prof.areolas, ITEM_VICKI_AREOLAS);
        assert_eq!(vicki_prof.stage_skin, ITEM_VICKI_STAGE_SKIN);

        // Vanilla Lucia pieces return None -> caller falls back to FemaleNudeProfile::lucia_default().
        let vanilla_lucia = [Piece { item: 0xC370_5DC9, variant: BASE_VARIANT, slot: 0 }];
        assert_eq!(detect_swapped_female_profile(&vanilla_lucia), None);

        // Already-nude ambient beach woman keeps her native SLOT_FEMALE_GENITALS instead of stacking a second one.
        let beach_prof = FemaleNudeProfile::stripper(0x768F_20FB, 0x5B0D_65BE, 0, ITEM_GENITALS_LIGHT_CAU);
        let native_beach_worn = [
            Piece { item: 0x2DD2_4E78, variant: BASE_VARIANT, slot: SLOT_FEMALE_GENITALS },
            Piece { item: 0xABCD_1234, variant: BASE_VARIANT, slot: SLOT_BODYNIPPLES },
            Piece { item: 0xABCD_5678, variant: BASE_VARIANT, slot: SLOT_AREOLAS },
        ];
        let beach_req = required_female_pieces(beach_prof, &native_beach_worn, StripLevel::Full);
        assert!(
            !beach_req.iter().any(|p| p.slot == SLOT_FEMALE_GENITALS),
            "already-nude ambient beach ped should keep her native genitals"
        );
    }

    #[test]
    fn male_nude_profiles_and_42_slot_strip_cover_all_non_jason_males() {
        // 42-slot VICBBE FULL_NAKED_STRIP coverage (25 top/fullbody + 17 bottoms/accessories = 42)
        assert_eq!(TOP_SLOTS.len() + FULL_EXTRA_SLOTS.len(), 42);
        // Jason uses native genitals -> no synthetic add required
        assert!(required_male_pieces(MaleNudeProfile::jason_native(), &[], StripLevel::Full).is_empty());
        // All 4 non-Jason male genital profiles are whitelisted and required on Full / BottomsOnly
        for prof in [
            MaleNudeProfile::caucasian(),
            MaleNudeProfile::deep_brown(),
            MaleNudeProfile::tan_latino(),
            MaleNudeProfile::fair_asian(),
        ] {
            assert!(is_non_protag_genitals_item(prof.genitals));
            let full = required_male_pieces(prof, &[], StripLevel::Full);
            assert_eq!(full.len(), 1);
            assert_eq!(full[0].item, prof.genitals);
            assert_eq!(full[0].slot, SLOT_MALE_GENITALS);
            assert_eq!(full[0].variant, BASE_VARIANT);
            assert_eq!(required_male_pieces(prof, &[], StripLevel::BottomsOnly).len(), 1);
            assert!(required_male_pieces(prof, &[], StripLevel::Top).is_empty());
        }
    }
}
