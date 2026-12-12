//! Mandy Bootycall Companion Spawner, Follower/Vehicle AI & Safehouse Hangout Controller
//! (Milestones 3 & 4 of `notes/mandy-bootycall-plan.md`).
//!
//! 100% native GTA 6 integration — zero fake stand-ins, zero savegame mutation:
//! - Consumes `phone::take_invite_accepted()` after Jason texts Mandy via native WhatUp!.
//! - Streams `cs_mandy` (`0x9546_0BFD_B390_7738`) via 2-stage TLS-free `CModelRequest` + `strModelRequest`.
//! - Spawns `cs_mandy` in her stock default outfit via `CPedFactory::CreatePedDirect` (`[params+8] = 0x22`).
//! - Attaches a live native `CBlipManager` companion blip (`"Mandy"`, `blip_ambient_partner`) + GPS road route.
//! - **Mode A (Jason > 80 m from Key Lento Safehouse):** Mandy waits outside her Key Lento house
//!   (`[-2207.06, -5453.07, 3.82]`) with a GPS route; when Jason arrives within 28 m she joins Jason's
//!   native `PLAYER_GROUP` (`CPedGroup` + `CPedGroupIntelligence` + `CTaskFollowLeaderInFormation`) so the
//!   engine natively handles her on-foot navmesh following and vehicle boarding/exiting.
//! - **Mode B (Jason <= 80 m from Key Lento Safehouse):** Mandy spawns at ground level right at the foot
//!   of Jason's crib stairs (`[-2356.7, -5524.9, 3.0]`, falling back to the south yard `[-2343.5, -5542.8, 2.9]`
//!   if Jason is already standing downstairs near the stairs) and immediately joins Jason's native
//!   `PLAYER_GROUP` so she walks right up the stairs to him in ~5 seconds via navmesh.
//! - Inside Jason's Key Lento Safehouse (or any Leonida safehouse zone), displays GTA 6's native
//!   bottom-right `CUiPrompt` prompts (`"Spend Time With Mandy"` `[Y/E]` and `"Send Mandy Home"` `[X/G]`).
//! - Launches the existing paired intimacy scene with `from_mandy_sink = false` (zero Pipework pause hooks),
//!   restores stock outfits atomically via `undress.rs`, and cleans up cleanly on dismissal or any abort.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::math::Vec3;
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, GroupId16, MANDY_MODEL_KEY, MANDY_PIPEWORK_OUTFIT_ID, MANDY_PROMPT_NAME_HASH,
    PinnedPedModelReq, TASK_ID_CONTROL_MOVEMENT, add_native_blip_modifier_locked, clear_native_blip_route_locked,
    clear_ped_tasks_immediately_locked, create_native_blip_at_coords_locked, entity_handle, entity_world_pos,
    find_model_look_by_outfit, get_ped_group_index_locked, has_look_loaded, is_jason_ped, is_mandy_ped, is_on_mission,
    is_ped_dead_or_dying, is_ped_in_group_of_locked, is_ped_live, is_ped_task_active, is_pipework_completed,
    local_player_ped, ped_current_vehicle, queue_destroy_entity_locked, remove_native_blip_locked, remove_ped_from_group_locked,
    set_group_formation_locked, set_group_separation_range_locked, set_native_blip_coords_locked,
    set_native_blip_route_locked, set_native_gps_blip_locked, set_ped_as_group_member_locked,
    set_ped_never_leaves_group_locked, set_ped_prompt_name_hash_locked, spawn_world_ped_stock_locked,
    task_follow_nav_mesh_to_coord_locked, task_leave_vehicle_locked, task_wander_standard_locked,
};

// ============================================================================
// Verified Landmarks & Player Safehouse Zones (`data.rpf/2e55b32423e42a7f.zmt`)
// ============================================================================

/// Mandy's Key Lento house exterior pickup spot (clear of porch walls).
pub const MANDY_HOUSE_PICKUP_POS: Vec3 = Vec3::new(-2207.06, -5453.07, 3.82);

/// Jason's Key Lento Safehouse primary interior center, safehouse east wing, and verified ground-level
/// navmesh walk-up / exit coordinates measured from live `CPedGroup` navmesh traversal around the crib.
pub const JASON_CRIB_CENTER: Vec3 = Vec3::new(-2350.60, -5530.50, 7.90);
pub const JASON_CRIB_EAST_DRIVEWAY: Vec3 = Vec3::new(-2325.00, -5529.00, 6.00);
pub const JASON_CRIB_STAIRS_FOOT: Vec3 = Vec3::new(-2356.70, -5524.90, 3.00);
pub const JASON_CRIB_SOUTH_YARD: Vec3 = Vec3::new(-2343.50, -5542.80, 2.90);
pub const JASON_CRIB_DISMISS_STREET: Vec3 = Vec3::new(-2324.80, -5517.50, 3.00);

/// Mode B threshold: if Jason is already within 80 m of his Key Lento Safehouse when texting Mandy,
/// she walks right up outside his crib instead of making him drive across Key Lento to pick her up.
pub const MODE_B_HOME_RADIUS_M: f32 = 80.0;

/// Distance at which Mandy switches from waiting at her house (Mode A) to actively following Jason.
const PICKUP_ENGAGE_DIST_M: f32 = 28.0;

/// Distance from Mandy's Key Lento house within which Mode A streams and spawns `cs_mandy` so
/// collision/population streaming around her house is guaranteed loaded first.
pub const PICKUP_SPAWN_RADIUS_M: f32 = 120.0;

/// Maximum time Jason has to arrive for a Mode A pickup before it expires cleanly (ms).
const PICKUP_TIMEOUT_MS: u64 = 20 * 60 * 1000;

/// Distance within which native crib `CUiPrompt`s appear when both Jason & Mandy are on foot in a safehouse.
const CRIB_PROMPT_DIST_M: f32 = 4.2;

/// Separation range set on Jason's `PLAYER_GROUP` (`CPedGroup + 0x101C`) before adding Mandy,
/// since `SET_PED_AS_GROUP_MEMBER` (`0x144BE21E0`) checks `IsWithinSeparationRange` (`0x144151920`).
const PLAYER_GROUP_SEPARATION_M: f32 = 250.0;

/// Abandon distance once Mandy is actively following Jason (meters).
const ABANDON_FOLLOW_DIST_M: f32 = 450.0;

/// Maximum wait for 2-stage model streaming before aborting cleanly (ms).
const MODEL_STREAM_TIMEOUT_MS: u64 = 15_000;

/// Maximum time Mandy walks away during dismissal before clean `QueueDestroy` (ms).
const DISMISS_MAX_MS: u64 = 25_000;

/// Distance Mandy walks away during dismissal before clean `QueueDestroy` (meters).
const DISMISS_DESPAWN_DIST_M: f32 = 38.0;

/// Verified player safehouses from `GTA 6\data.rpf/2e55b32423e42a7f.zmt` (`map_interiors_attr`).
pub const PLAYER_SAFEHOUSE_ZONES: &[(&str, [f32; 3], f32)] = &[
    ("Jason's Key Lento Safehouse (Main)", [-2350.60, -5530.50, 7.90], 24.0),
    ("Jason's Key Lento Safehouse (East)", [-2325.00, -5529.00, 6.00], 14.0),
    ("Keys / Vice Safehouse #1", [-371.54, -1855.43, 5.74], 36.0),
    ("Northern Safehouse #2", [1388.97, 7072.27, 16.90], 32.0),
    ("Bayside Safehouse #3", [503.48, 1290.02, 2.00], 38.0),
    ("Upscale Safehouse #4", [-2159.74, -166.06, 4.15], 42.0),
    ("Apartment Safehouse #5", [-163.35, 1523.78, 2.17], 32.0),
    ("Port Gellhorn Safehouse #6", [-2884.47, 639.32, 3.95], 38.0),
    ("Keys Trailer Safehouse #7", [1582.48, -7247.69, 8.98], 35.0),
    ("Motel Safehouse #8", [606.45, -1418.48, 3.48], 32.0),
];

/// Verified native GTA 6 blip style, sprite & modifier hashes (`mod-burglary/src/burglary.rs` & `6d1cc0f2d54799bb.ztd`).
const BLIP_STYLE_OBJECTIVE: u32 = joaat_ci("BLIP_STYLE_OBJECTIVE");
const BLIP_SPRITE_PARTNER: u32 = joaat_ci("blip_ambient_partner");
const BLIP_MODIFIER_GPS_WAYPOINT: u32 = 0x17A6_64B2;

const fn joaat_ci(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let mut b = bytes[i];
        if b >= b'A' && b <= b'Z' {
            b += 32;
        }
        h = h.wrapping_add(b as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

/// Returns true if `pos` is inside any verified Leonida player safehouse zone (including Jason's Key Lento Safehouse).
pub fn is_in_any_safehouse(pos: Vec3) -> bool {
    for &(_, c, rad) in PLAYER_SAFEHOUSE_ZONES {
        let dx = pos.x - c[0];
        let dy = pos.y - c[1];
        if dx * dx + dy * dy <= rad * rad && (pos.z - c[2]).abs() <= 16.0 {
            return true;
        }
    }
    false
}

/// Returns true if `pos` is specifically inside Jason's Key Lento Safehouse (main stilt house or east wing).
#[cfg(test)]
pub fn is_in_jasons_key_lento_safehouse(pos: Vec3) -> bool {
    for &(_, c, rad) in &PLAYER_SAFEHOUSE_ZONES[..2] {
        let dx = pos.x - c[0];
        let dy = pos.y - c[1];
        if dx * dx + dy * dy <= rad * rad && (pos.z - c[2]).abs() <= 16.0 {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnMode {
    /// Mode A: Jason is away from home (> 80 m) -> Mandy waits outside her Key Lento house for pickup.
    PickupAtMandyHouse,
    /// Mode B: Jason is already at/near his Key Lento Safehouse (<= 80 m) -> Mandy walks up outside his crib.
    WalkUpAtJasonsCrib,
}

/// Pure helper selecting Mode A vs Mode B from Jason's current world position.
pub fn select_spawn_mode(player_pos: Vec3) -> SpawnMode {
    let d_main = player_pos.dist_2d(JASON_CRIB_CENTER);
    let d_east = player_pos.dist_2d(JASON_CRIB_EAST_DRIVEWAY);
    if d_main.min(d_east) <= MODE_B_HOME_RADIUS_M {
        SpawnMode::WalkUpAtJasonsCrib
    } else {
        SpawnMode::PickupAtMandyHouse
    }
}

/// Pure helper picking a clean ground-level Mode B spawn point outside Jason's Key Lento crib.
///
/// When Jason is upstairs inside the stilt house or on the deck (`Z ~ 7.0..8.0`), spawning at
/// `JASON_CRIB_STAIRS_FOOT` (`Z = 3.0`, directly below the deck out of camera view) lets Mandy
/// walk right up the stairs in ~5 seconds. If Jason is already standing downstairs near the foot
/// of the stairs, fall back to `JASON_CRIB_SOUTH_YARD` (~19 m away at ground level) so she never
/// pops in on screen.
pub fn choose_mode_b_spawn(player_pos: Vec3) -> Vec3 {
    let at_ground_level = (player_pos.z - JASON_CRIB_STAIRS_FOOT.z).abs() < 2.2;
    if at_ground_level && player_pos.dist_2d(JASON_CRIB_STAIRS_FOOT) < 10.0 {
        JASON_CRIB_SOUTH_YARD
    } else {
        JASON_CRIB_STAIRS_FOOT
    }
}

/// Pure helper deciding whether Mode A (`PickupAtMandyHouse`) should defer streaming/spawning
/// `cs_mandy` until Jason approaches within `PICKUP_SPAWN_RADIUS_M` (120 m) of her house so
/// world collision and streaming are loaded around `MANDY_HOUSE_PICKUP_POS`.
pub fn should_defer_pickup_spawn(mode: SpawnMode, player_pos: Vec3) -> bool {
    mode == SpawnMode::PickupAtMandyHouse
        && player_pos.dist_2d(MANDY_HOUSE_PICKUP_POS) > PICKUP_SPAWN_RADIUS_M
}

/// Pure helper deciding whether native bottom-right crib interaction prompts should be visible.
pub fn should_show_crib_prompts(
    player_pos: Vec3,
    mandy_pos: Vec3,
    player_in_veh: bool,
    mandy_in_veh: bool,
    phone_open: bool,
    modal_open: bool,
    scene_active: bool,
) -> bool {
    !player_in_veh
        && !mandy_in_veh
        && !phone_open
        && !modal_open
        && !scene_active
        && is_in_any_safehouse(player_pos)
        && player_pos.dist(mandy_pos) <= CRIB_PROMPT_DIST_M
}

// ============================================================================
// Runtime State Machine (Synchronized Between Frame Tick & Script Thread)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    /// Mode A when Jason is > 120 m from Mandy's house: native blip + GPS route are active immediately,
    /// while `cs_mandy` streaming/spawning waits until Jason drives within `PICKUP_SPAWN_RADIUS_M`.
    ApproachingPickup {
        blip_id: i32,
        started_ms: u64,
    },
    StreamingModel {
        mode: SpawnMode,
        spawn_pos: Vec3,
        /// Existing pickup blip carried over from `ApproachingPickup`, or `0` to create on spawn.
        blip_id: i32,
        started_ms: u64,
        /// Resolved 12-byte Pipework look descriptor (`0x181B_1544`) once `cs_mandy` model_idx is ready.
        look_checked: bool,
        pipework_look: Option<[u8; 12]>,
        look_wait_start_ms: u64,
    },
    PickupWait {
        mandy: usize,
        mandy_handle: u32,
        blip_id: i32,
        started_ms: u64,
        last_blip_ms: u64,
    },
    Following {
        mandy: usize,
        mandy_handle: u32,
        blip_id: i32,
        crib_blip_id: i32,
        group: Option<GroupId16>,
        last_blip_ms: u64,
        last_log_ms: u64,
    },
    InScene {
        mandy: usize,
        mandy_handle: u32,
        blip_id: i32,
        crib_blip_id: i32,
        group: Option<GroupId16>,
    },
    Dismissing {
        mandy: usize,
        mandy_handle: u32,
        started_ms: u64,
        /// Optional navmesh waypoint (e.g. driveway road) before switching to `TASK_WANDER_STANDARD`.
        nav_target: Option<Vec3>,
        wandering: bool,
        last_task_ms: u64,
    },
}

impl Phase {
    fn tracked_mandy(&self) -> Option<(usize, u32)> {
        match *self {
            Phase::PickupWait { mandy, mandy_handle, .. }
            | Phase::Following { mandy, mandy_handle, .. }
            | Phase::InScene { mandy, mandy_handle, .. }
            | Phase::Dismissing { mandy, mandy_handle, .. } => Some((mandy, mandy_handle)),
            Phase::Idle | Phase::ApproachingPickup { .. } | Phase::StreamingModel { .. } => None,
        }
    }
}

struct BootycallState {
    phase: Phase,
    pending_start: bool,
    pending_dismiss: bool,
    pending_abort: bool,
    pending_enter_scene: bool,
    pending_exit_scene: bool,
    model_req: Option<Box<PinnedPedModelReq>>,
}

impl BootycallState {
    const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            pending_start: false,
            pending_dismiss: false,
            pending_abort: false,
            pending_enter_scene: false,
            pending_exit_scene: false,
            model_req: None,
        }
    }
}

static STATE: Mutex<BootycallState> = Mutex::new(BootycallState::new());
static HAS_SCRIPT_WORK: AtomicBool = AtomicBool::new(false);
static CRIB_PROMPTS_VISIBLE: AtomicBool = AtomicBool::new(false);
static ACTIVE_MANDY_PED: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_MANDY_HANDLE: AtomicU32 = AtomicU32::new(0);
static IN_BOOTYCALL_SCENE: AtomicBool = AtomicBool::new(false);
static LAST_PUMP_MS: AtomicU64 = AtomicU64::new(0);

/// Verifies that `mandy` is STILL the exact `cs_mandy` instance we spawned (same generation-stamped
/// entity handle `[ped + 0x9C]`, still `cs_mandy`, live in `CPedPool`, and NEVER `s_LocalPlayerPed`).
/// Prevents LIFO `CPedPool` slot reuse during save loads from ever mistaking the new `s_LocalPlayerPed`
/// for our old companion ped.
#[inline]
fn is_tracked_mandy(mandy: usize, handle: u32) -> bool {
    if mandy == 0 || handle == 0 || local_player_ped() == Some(mandy) {
        return false;
    }
    is_ped_live(mandy) && entity_handle(mandy) == Some(handle) && is_mandy_ped(mandy)
}

#[inline]
pub fn has_script_work() -> bool {
    HAS_SCRIPT_WORK.load(Ordering::Acquire)
}

#[inline]
pub fn crib_prompts_visible() -> bool {
    CRIB_PROMPTS_VISIBLE.load(Ordering::Acquire)
}

#[inline]
pub fn active_mandy_ped() -> Option<usize> {
    let p = ACTIVE_MANDY_PED.load(Ordering::Acquire);
    let h = ACTIVE_MANDY_HANDLE.load(Ordering::Acquire);
    is_tracked_mandy(p, h).then_some(p)
}

/// Called from `lib.rs::start_scene` when launching a crib hangout scene with Mandy.
pub fn on_scene_started() {
    IN_BOOTYCALL_SCENE.store(true, Ordering::Release);
    CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
    if let Ok(mut st) = STATE.lock() {
        st.pending_enter_scene = true;
    }
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
}

/// Called from `lib.rs::stop_scene` when a bootycall crib scene finishes.
pub fn on_scene_stopped(completed_normally: bool) {
    if !IN_BOOTYCALL_SCENE.swap(false, Ordering::AcqRel) {
        return;
    }
    if let Ok(mut st) = STATE.lock() {
        st.pending_exit_scene = true;
    }
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
    if completed_normally {
        crate::phone::on_hangout_completed();
    }
}

/// Called when the user disables the Intimacy mod or Mandy Bootycall toggle.
pub fn request_abort() {
    CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
    IN_BOOTYCALL_SCENE.store(false, Ordering::Release);
    if let Ok(mut st) = STATE.lock() {
        if !matches!(st.phase, Phase::Idle) || st.pending_start {
            st.pending_start = false;
            st.pending_abort = true;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
    }
}

/// Frame-tick entry (called from `lib.rs::tick_frame`).
/// Consumes `phone::take_invite_accepted()` and handles keyboard/controller activation of the
/// native bottom-right crib `CUiPrompt`s (`primary` = `E`/Controller `Y`, `secondary` = `G`/Controller `X`).
pub fn tick_frame(primary_pressed: bool, secondary_pressed: bool) {
    if !crate::is_enabled() || !crate::phone::is_bootycall_enabled() {
        if HAS_SCRIPT_WORK.load(Ordering::Acquire) {
            request_abort();
        }
        return;
    }

    // 1. Consume completed WhatUp! bootycall invite from `phone.rs`
    if crate::phone::take_invite_accepted() {
        if let Ok(mut st) = STATE.lock() {
            st.pending_start = true;
            st.pending_abort = false;
            st.pending_dismiss = false;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
            tracing::info!("intimacy/bootycall: accepted WhatUp! invite -> queued companion spawn");
        }
    }

    // 2. Handle native bottom-right crib prompts (`[Y / E]` Spend Time, `[X / G]` Send Home)
    if CRIB_PROMPTS_VISIBLE.load(Ordering::Acquire)
        && !crate::is_scene_active()
        && !crate::native_ui::is_modal_open()
        && !crate::rva::is_cellphone_active()
    {
        if primary_pressed {
            CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
            crate::native_ui::open_crib_choice_modal();
            tracing::info!("intimacy/bootycall: player selected 'Spend Time With Mandy' -> opening native modal");
        } else if secondary_pressed {
            CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
            if let Ok(mut st) = STATE.lock() {
                st.pending_dismiss = true;
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
            tracing::info!("intimacy/bootycall: player selected 'Send Mandy Home'");
        }
    }
}

// ============================================================================
// Script-Thread Pump (Runs Exclusively Inside `undress::hook_unlock` Under `RVA_NATIVES_LOCK`)
// ============================================================================

unsafe fn create_mandy_pickup_blip_locked(pos: Vec3) -> i32 {
    let blip_id = unsafe {
        create_native_blip_at_coords_locked(pos, BLIP_STYLE_OBJECTIVE, BLIP_SPRITE_PARTNER, "Mandy")
    };
    if blip_id != 0 {
        unsafe {
            add_native_blip_modifier_locked(blip_id, BLIP_MODIFIER_GPS_WAYPOINT);
            set_native_gps_blip_locked(blip_id);
            let _ = set_native_blip_route_locked(blip_id);
        }
    }
    blip_id
}

/// Adds `mandy` to `player`'s permanent native `PLAYER_GROUP` (`CPedGroup` + `CPedGroupIntelligence` +
/// `CTaskFollowLeaderInFormation`) so GTA 6 natively drives her on-foot navmesh following and vehicle boarding.
unsafe fn join_player_group_locked(player: usize, mandy: usize, context: &str) -> Option<GroupId16> {
    let Some(group) = (unsafe { get_ped_group_index_locked(player) }) else {
        tracing::warn!("intimacy/bootycall: {context}: GET_PED_GROUP_INDEX(player={player:#x}) returned null");
        return None;
    };
    unsafe {
        let _ = set_group_separation_range_locked(&group, PLAYER_GROUP_SEPARATION_M);
        let _ = set_group_formation_locked(&group, 0);
        let _ = set_ped_as_group_member_locked(mandy, &group);
        let _ = set_ped_never_leaves_group_locked(mandy, &group, true);
    }
    let in_group = unsafe { is_ped_in_group_of_locked(mandy, &group, false) };
    if in_group {
        tracing::info!(
            "intimacy/bootycall: {context}: Mandy joined Jason's native CPedGroup gid=({:#018x},{:#018x}) in_group=true",
            group.0[0],
            group.0[1],
        );
    } else {
        tracing::warn!(
            "intimacy/bootycall: {context}: SET_PED_AS_GROUP_MEMBER called on gid=({:#018x},{:#018x}) but IS_PED_IN_GROUP_OF returned false!",
            group.0[0],
            group.0[1],
        );
    }
    Some(group)
}

/// Removes `mandy` cleanly from `player`'s native `CPedGroup` so she stops following before scenes,
/// dismissal, or cleanup.
unsafe fn leave_player_group_locked(mandy: usize, mandy_handle: u32, group: Option<GroupId16>, context: &str) {
    if !is_tracked_mandy(mandy, mandy_handle) {
        return;
    }
    unsafe {
        if let Some(g) = group {
            let _ = set_ped_never_leaves_group_locked(mandy, &g, false);
        }
        let _ = remove_ped_from_group_locked(mandy);
    }
    if let Some(g) = group {
        let still_in = unsafe { is_ped_in_group_of_locked(mandy, &g, false) };
        tracing::info!("intimacy/bootycall: {context}: removed Mandy from CPedGroup (still_in={still_in})");
    }
}

unsafe fn cleanup_all_locked(st: &mut BootycallState, destroy_ped: bool, reason: &str) {
    crate::prompt::hide_all();
    CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
    IN_BOOTYCALL_SCENE.store(false, Ordering::Release);
    ACTIVE_MANDY_PED.store(0, Ordering::Release);
    ACTIVE_MANDY_HANDLE.store(0, Ordering::Release);

    unsafe {
        clear_native_blip_route_locked();
        set_native_gps_blip_locked(0);
    }

    match st.phase {
        Phase::PickupWait { mandy, mandy_handle, blip_id, .. } => {
            if blip_id != 0 {
                unsafe { remove_native_blip_locked(blip_id) };
            }
            if destroy_ped && is_tracked_mandy(mandy, mandy_handle) {
                unsafe {
                    clear_ped_tasks_immediately_locked(mandy);
                    queue_destroy_entity_locked(mandy);
                }
            }
        }
        Phase::Following { mandy, mandy_handle, blip_id, crib_blip_id, group, .. }
        | Phase::InScene { mandy, mandy_handle, blip_id, crib_blip_id, group } => {
            if blip_id != 0 {
                unsafe { remove_native_blip_locked(blip_id) };
            }
            if crib_blip_id != 0 {
                unsafe { remove_native_blip_locked(crib_blip_id) };
            }
            unsafe { leave_player_group_locked(mandy, mandy_handle, group, "cleanup") };
            if destroy_ped && is_tracked_mandy(mandy, mandy_handle) {
                unsafe {
                    clear_ped_tasks_immediately_locked(mandy);
                    queue_destroy_entity_locked(mandy);
                }
            }
        }
        Phase::Dismissing { mandy, mandy_handle, .. } => {
            if destroy_ped && is_tracked_mandy(mandy, mandy_handle) {
                unsafe {
                    clear_ped_tasks_immediately_locked(mandy);
                    queue_destroy_entity_locked(mandy);
                }
            }
        }
        Phase::ApproachingPickup { blip_id, .. } | Phase::StreamingModel { blip_id, .. } => {
            if blip_id != 0 {
                unsafe { remove_native_blip_locked(blip_id) };
            }
        }
        Phase::Idle => {}
    }

    if let Some(ref mut req) = st.model_req {
        unsafe { req.release_locked() };
    }
    st.model_req = None;
    st.phase = Phase::Idle;
    st.pending_start = false;
    st.pending_dismiss = false;
    st.pending_abort = false;
    st.pending_enter_scene = false;
    st.pending_exit_scene = false;
    HAS_SCRIPT_WORK.store(false, Ordering::Release);
    tracing::info!("intimacy/bootycall: cleaned up and returned to Idle ({reason})");
}

/// Resets mod-side companion state cleanly during save-load / world teardown without invoking
/// native blip, task, or ped-destroy calls on a half-torn-down world (while still unlinking any
/// active `CModelRequest` from `CStreaming` before dropping the pinned `Box`).
unsafe fn reset_state_for_world_teardown_locked(st: &mut BootycallState, reason: &str) {
    crate::prompt::hide_all();
    CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
    IN_BOOTYCALL_SCENE.store(false, Ordering::Release);
    ACTIVE_MANDY_PED.store(0, Ordering::Release);
    ACTIVE_MANDY_HANDLE.store(0, Ordering::Release);
    if let Some(ref mut req) = st.model_req {
        unsafe { req.release_locked() };
    }
    st.model_req = None;
    st.phase = Phase::Idle;
    st.pending_start = false;
    st.pending_dismiss = false;
    st.pending_abort = false;
    st.pending_enter_scene = false;
    st.pending_exit_scene = false;
    HAS_SCRIPT_WORK.store(false, Ordering::Release);
    tracing::info!("intimacy/bootycall: world teardown reset -> Idle ({reason})");
}

/// Runs safely on GTA 6's script thread right before `RVA_NATIVES_LOCK` is released.
/// Throttled to ~10 Hz (100 ms) unless an immediate command (`pending_*`) is queued.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let Ok(mut st) = STATE.try_lock() else { return };

    let immediate = st.pending_start
        || st.pending_dismiss
        || st.pending_abort
        || st.pending_enter_scene
        || st.pending_exit_scene;
    if !immediate {
        let last = LAST_PUMP_MS.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last) < 100 {
            return;
        }
    }
    LAST_PUMP_MS.store(now_ms, Ordering::Relaxed);

    // 0. Handle explicit abort or mod-disabled shutdown first.
    if st.pending_abort || !crate::is_enabled() || !crate::phone::is_bootycall_enabled() {
        unsafe { cleanup_all_locked(&mut st, true, "mod disabled or aborted") };
        return;
    }

    // 1. Handle a new bootycall invite starting!
    if st.pending_start {
        st.pending_start = false;
        // Clean up any previous companion session first so we never leak blips or duplicate Mandy.
        if !matches!(st.phase, Phase::Idle) {
            unsafe { cleanup_all_locked(&mut st, true, "restarting for new invite") };
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
        let Some(player) = local_player_ped() else {
            unsafe { cleanup_all_locked(&mut st, false, "no player ped on invite") };
            return;
        };
        if !is_ped_live(player)
            || !is_jason_ped(player)
            || !is_pipework_completed()
            || is_on_mission()
            || is_ped_dead_or_dying(player)
        {
            unsafe { reset_state_for_world_teardown_locked(&mut st, "ineligible state on invite") };
            return;
        }
        let Some(ppos) = entity_world_pos(player) else {
            unsafe { cleanup_all_locked(&mut st, false, "no player pos on invite") };
            return;
        };
        let mode = select_spawn_mode(ppos);
        if should_defer_pickup_spawn(mode, ppos) {
            let blip_id = unsafe { create_mandy_pickup_blip_locked(MANDY_HOUSE_PICKUP_POS) };
            crate::undress::request_toast(
                "MANDY",
                "Mandy is waiting outside her place in Key Lento — go pick her up.",
                5.0,
            );
            st.phase = Phase::ApproachingPickup {
                blip_id,
                started_ms: now_ms,
            };
            tracing::info!(
                "intimacy/bootycall: starting {mode:?} — Jason is {:.1}m away (> {:.0}m), placing pickup blip_id={blip_id} and deferring cs_mandy spawn until nearby",
                ppos.dist_2d(MANDY_HOUSE_PICKUP_POS),
                PICKUP_SPAWN_RADIUS_M
            );
        } else {
            let spawn_pos = match mode {
                SpawnMode::PickupAtMandyHouse => MANDY_HOUSE_PICKUP_POS,
                SpawnMode::WalkUpAtJasonsCrib => choose_mode_b_spawn(ppos),
            };
            st.model_req = Some(PinnedPedModelReq::new_boxed());
            st.phase = Phase::StreamingModel {
                mode,
                spawn_pos,
                blip_id: 0,
                started_ms: now_ms,
                look_checked: false,
                pipework_look: None,
                look_wait_start_ms: 0,
            };
            tracing::info!(
                "intimacy/bootycall: starting {mode:?} — streaming cs_mandy for spawn ({:.2}, {:.2}, {:.2})",
                spawn_pos.x,
                spawn_pos.y,
                spawn_pos.z
            );
        }
    }

    // 2. Global runtime abort guards while active (except Idle).
    if matches!(st.phase, Phase::Idle) {
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
        return;
    }

    let Some(player) = local_player_ped() else {
        unsafe { reset_state_for_world_teardown_locked(&mut st, "player ped gone (save load / world teardown)") };
        return;
    };
    if !is_ped_live(player) {
        unsafe { reset_state_for_world_teardown_locked(&mut st, "player ped not live (save load / world teardown)") };
        return;
    }
    if !is_pipework_completed() {
        unsafe { reset_state_for_world_teardown_locked(&mut st, "Pipework not completed (pre-Pipework save loaded)") };
        return;
    }
    if is_on_mission() {
        unsafe { cleanup_all_locked(&mut st, true, "story mission started") };
        return;
    }
    if !is_jason_ped(player) {
        if let Some((m, h)) = st.phase.tracked_mandy() {
            if !is_tracked_mandy(m, h) {
                unsafe {
                    reset_state_for_world_teardown_locked(
                        &mut st,
                        "save load wiped/reused Mandy slot while off Jason",
                    )
                };
                return;
            }
        }
        unsafe { cleanup_all_locked(&mut st, true, "switched off Jason") };
        return;
    }
    if is_ped_dead_or_dying(player) {
        unsafe { cleanup_all_locked(&mut st, true, "Jason dead or dying") };
        return;
    }
    let Some(ppos) = entity_world_pos(player) else {
        return;
    };

    // 3. Process scene transitions requested from `lib.rs`.
    if st.pending_enter_scene {
        st.pending_enter_scene = false;
        crate::prompt::hide_all();
        CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
        if let Phase::Following { mandy, mandy_handle, blip_id, crib_blip_id, group, .. } = st.phase {
            if crib_blip_id != 0 {
                unsafe {
                    clear_native_blip_route_locked();
                    set_native_gps_blip_locked(0);
                    remove_native_blip_locked(crib_blip_id);
                }
            }
            unsafe { leave_player_group_locked(mandy, mandy_handle, group, "enter_scene") };
            st.phase = Phase::InScene { mandy, mandy_handle, blip_id, crib_blip_id: 0, group };
        }
    }
    if st.pending_exit_scene {
        st.pending_exit_scene = false;
        if let Phase::InScene { mandy, mandy_handle, blip_id, crib_blip_id, .. } = st.phase {
            if !is_tracked_mandy(mandy, mandy_handle) {
                unsafe { reset_state_for_world_teardown_locked(&mut st, "Mandy gone on scene exit") };
                return;
            }
            let group = unsafe { join_player_group_locked(player, mandy, "exit_scene") };
            st.phase = Phase::Following {
                mandy,
                mandy_handle,
                blip_id,
                crib_blip_id,
                group,
                last_blip_ms: now_ms,
                last_log_ms: now_ms,
            };
        }
    }

    // 4. Process user's "Send Mandy Home" dismissal request.
    if st.pending_dismiss {
        st.pending_dismiss = false;
        crate::prompt::hide_all();
        CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
        match st.phase {
            Phase::PickupWait { mandy, mandy_handle, blip_id, .. } => {
                if blip_id != 0 {
                    unsafe {
                        clear_native_blip_route_locked();
                        set_native_gps_blip_locked(0);
                        remove_native_blip_locked(blip_id);
                    }
                }
                start_dismissal_locked(&mut st, mandy, mandy_handle, None, ppos, now_ms);
            }
            Phase::Following { mandy, mandy_handle, blip_id, crib_blip_id, group, .. } => {
                unsafe {
                    clear_native_blip_route_locked();
                    set_native_gps_blip_locked(0);
                    if blip_id != 0 {
                        remove_native_blip_locked(blip_id);
                    }
                    if crib_blip_id != 0 {
                        remove_native_blip_locked(crib_blip_id);
                    }
                }
                start_dismissal_locked(&mut st, mandy, mandy_handle, group, ppos, now_ms);
            }
            _ => {
                unsafe { cleanup_all_locked(&mut st, true, "dismissed before spawn") };
            }
        }
        return;
    }

    // 5. Advance current state machine phase.
    match st.phase {
        Phase::Idle => {
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
        }

        Phase::ApproachingPickup { blip_id, started_ms } => {
            if now_ms.saturating_sub(started_ms) > PICKUP_TIMEOUT_MS {
                unsafe { cleanup_all_locked(&mut st, false, "pickup approach expired") };
                return;
            }
            let dist_2d = ppos.dist_2d(MANDY_HOUSE_PICKUP_POS);
            if dist_2d <= PICKUP_SPAWN_RADIUS_M {
                st.model_req = Some(PinnedPedModelReq::new_boxed());
                st.phase = Phase::StreamingModel {
                    mode: SpawnMode::PickupAtMandyHouse,
                    spawn_pos: MANDY_HOUSE_PICKUP_POS,
                    blip_id,
                    started_ms: now_ms,
                    look_checked: false,
                    pipework_look: None,
                    look_wait_start_ms: 0,
                };
                tracing::info!(
                    "intimacy/bootycall: Jason approached Mandy's house (dist_2d={dist_2d:.1}m <= {:.0}m) -> streaming cs_mandy (reusing blip_id={blip_id})",
                    PICKUP_SPAWN_RADIUS_M
                );
            }
        }

        Phase::StreamingModel {
            mode,
            spawn_pos,
            blip_id: existing_blip_id,
            started_ms,
            mut look_checked,
            mut pipework_look,
            mut look_wait_start_ms,
        } => {
            if now_ms.saturating_sub(started_ms) > MODEL_STREAM_TIMEOUT_MS {
                tracing::warn!("intimacy/bootycall: cs_mandy streaming timed out after 15s");
                crate::undress::request_toast("MANDY", "Mandy couldn't make it right now — try texting again.", 4.5);
                unsafe { cleanup_all_locked(&mut st, false, "model stream timeout") };
                return;
            }
            let Some(ref mut req) = st.model_req else {
                unsafe { cleanup_all_locked(&mut st, false, "missing model_req") };
                return;
            };
            let Some(model_idx) = (unsafe { req.poll_ready_locked(MANDY_MODEL_KEY) }) else {
                return;
            };

            // Resolve & preload Mandy's authentic Pipework look (`0x181B_1544`, bikini + flip-flops + necklace + hair)
            // via the streaming-safe main-thread window (`0x140C4CE10`) before calling `CreatePedDirect`.
            if !look_checked {
                look_checked = true;
                pipework_look = find_model_look_by_outfit(model_idx, MANDY_PIPEWORK_OUTFIT_ID);
                if let Some(l) = pipework_look {
                    if !has_look_loaded(model_idx, &l) {
                        crate::undress::request_preload_look(model_idx, l);
                        look_wait_start_ms = now_ms;
                        st.phase = Phase::StreamingModel {
                            mode,
                            spawn_pos,
                            blip_id: existing_blip_id,
                            started_ms,
                            look_checked,
                            pipework_look,
                            look_wait_start_ms,
                        };
                        return;
                    }
                }
            } else if let Some(l) = pipework_look {
                if !has_look_loaded(model_idx, &l) && now_ms.saturating_sub(look_wait_start_ms) < 3000 {
                    return;
                }
            }

            let yaw = (-(ppos.x - spawn_pos.x)).atan2(ppos.y - spawn_pos.y);
            let Some(mandy) = (unsafe { spawn_world_ped_stock_locked(model_idx, spawn_pos, yaw, pipework_look) }) else {
                tracing::warn!("intimacy/bootycall: spawn_world_ped_stock_locked failed (model_idx={model_idx})");
                unsafe { cleanup_all_locked(&mut st, false, "ped spawn failed") };
                return;
            };
            let Some(mandy_handle) = entity_handle(mandy) else {
                tracing::warn!("intimacy/bootycall: spawned cs_mandy @ {mandy:#x} missing entity handle");
                unsafe { cleanup_all_locked(&mut st, false, "spawned ped missing handle") };
                return;
            };

            // Label Mandy natively as "MANDY" (`0x2CF6_1041`) instead of ambient "LOCAL" on lock-on,
            // and preload her nude/chest packs in VRAM so "Spend Time With Mandy" is instant.
            let named_ok = unsafe { set_ped_prompt_name_hash_locked(mandy, MANDY_PROMPT_NAME_HASH) };
            crate::undress::request_preload_mandy_files(mandy);
            crate::undress::log_worn_summary("bootycall spawn mandy", mandy);

            ACTIVE_MANDY_PED.store(mandy, Ordering::Release);
            ACTIVE_MANDY_HANDLE.store(mandy_handle, Ordering::Release);
            let blip_id = match mode {
                SpawnMode::PickupAtMandyHouse if existing_blip_id != 0 => existing_blip_id,
                SpawnMode::PickupAtMandyHouse => unsafe { create_mandy_pickup_blip_locked(spawn_pos) },
                SpawnMode::WalkUpAtJasonsCrib => unsafe {
                    create_native_blip_at_coords_locked(spawn_pos, BLIP_STYLE_OBJECTIVE, BLIP_SPRITE_PARTNER, "Mandy")
                },
            };
            tracing::info!(
                "intimacy/bootycall: spawned Pipework cs_mandy @ {mandy:#x} (handle={mandy_handle:#x}) pos=({:.2},{:.2},{:.2}) mode={mode:?} blip_id={blip_id} pipework_look={} named={named_ok}",
                spawn_pos.x,
                spawn_pos.y,
                spawn_pos.z,
                pipework_look.is_some(),
            );

            match mode {
                SpawnMode::PickupAtMandyHouse => {
                    if existing_blip_id == 0 {
                        crate::undress::request_toast(
                            "MANDY",
                            "Mandy is waiting outside her place in Key Lento — go pick her up.",
                            5.0,
                        );
                    }
                    st.phase = Phase::PickupWait {
                        mandy,
                        mandy_handle,
                        blip_id,
                        started_ms: now_ms,
                        last_blip_ms: now_ms,
                    };
                }
                SpawnMode::WalkUpAtJasonsCrib => {
                    let group = unsafe { join_player_group_locked(player, mandy, "WalkUpAtJasonsCrib") };
                    tracing::info!(
                        "intimacy/bootycall: WalkUpAtJasonsCrib ready (player=({:.1},{:.1},{:.1}), dist={:.1}m)",
                        ppos.x,
                        ppos.y,
                        ppos.z,
                        ppos.dist(spawn_pos),
                    );
                    crate::undress::request_toast(
                        "MANDY",
                        "Mandy just pulled up outside your place — she's heading over.",
                        5.0,
                    );
                    st.phase = Phase::Following {
                        mandy,
                        mandy_handle,
                        blip_id,
                        crib_blip_id: 0,
                        group,
                        last_blip_ms: now_ms,
                        last_log_ms: now_ms,
                    };
                }
            }
        }

        Phase::PickupWait { mandy, mandy_handle, blip_id, started_ms, mut last_blip_ms } => {
            if !is_tracked_mandy(mandy, mandy_handle) || is_ped_dead_or_dying(mandy) {
                unsafe { cleanup_all_locked(&mut st, false, "Mandy dead or despawned during pickup") };
                return;
            }
            let Some(mpos) = entity_world_pos(mandy) else { return };
            let dist = ppos.dist(mpos);
            if dist > 5000.0 || now_ms.saturating_sub(started_ms) > PICKUP_TIMEOUT_MS {
                unsafe { cleanup_all_locked(&mut st, true, "pickup abandoned or expired") };
                return;
            }
            if blip_id != 0 && now_ms.saturating_sub(last_blip_ms) >= 500 {
                unsafe { set_native_blip_coords_locked(blip_id, mpos) };
                last_blip_ms = now_ms;
            }
            if dist <= PICKUP_ENGAGE_DIST_M {
                unsafe {
                    clear_native_blip_route_locked();
                    set_native_gps_blip_locked(0);
                }
                let crib_blip_id = unsafe {
                    let id = create_native_blip_at_coords_locked(
                        JASON_CRIB_DISMISS_STREET,
                        BLIP_STYLE_OBJECTIVE,
                        0,
                        "Jason's Place",
                    );
                    if id != 0 {
                        add_native_blip_modifier_locked(id, BLIP_MODIFIER_GPS_WAYPOINT);
                        set_native_gps_blip_locked(id);
                        let _ = set_native_blip_route_locked(id);
                    }
                    id
                };
                let group = unsafe { join_player_group_locked(player, mandy, "PickupEngage") };
                crate::undress::request_toast(
                    "MANDY",
                    "Mandy is coming with you — take her back to your place.",
                    5.0,
                );
                tracing::info!("intimacy/bootycall: Jason arrived for pickup (dist={dist:.1}m) -> Following");
                st.phase = Phase::Following {
                    mandy,
                    mandy_handle,
                    blip_id,
                    crib_blip_id,
                    group,
                    last_blip_ms: now_ms,
                    last_log_ms: now_ms,
                };
            } else {
                st.phase = Phase::PickupWait { mandy, mandy_handle, blip_id, started_ms, last_blip_ms };
            }
        }

        Phase::Following {
            mandy,
            mandy_handle,
            blip_id,
            mut crib_blip_id,
            group,
            mut last_blip_ms,
            mut last_log_ms,
        } => {
            if !is_tracked_mandy(mandy, mandy_handle) {
                unsafe { cleanup_all_locked(&mut st, false, "Mandy despawned while following") };
                return;
            }
            if is_ped_dead_or_dying(mandy) {
                unsafe { cleanup_all_locked(&mut st, false, "Mandy died while following") };
                return;
            }
            let Some(mpos) = entity_world_pos(mandy) else { return };
            let dist = ppos.dist(mpos);
            if dist > ABANDON_FOLLOW_DIST_M {
                crate::undress::request_toast("MANDY", "You left Mandy behind.", 4.0);
                unsafe { cleanup_all_locked(&mut st, true, "left Mandy > 450m behind") };
                return;
            }

            let jason_veh = ped_current_vehicle(player);
            let mandy_veh = ped_current_vehicle(mandy);
            let phone_open = crate::rva::is_cellphone_active();
            let modal_open = crate::native_ui::is_modal_open();
            let scene_active = crate::is_scene_active();

            if now_ms.saturating_sub(last_log_ms) >= 5000 {
                last_log_ms = now_ms;
                let in_group = group.is_some_and(|g| unsafe { is_ped_in_group_of_locked(mandy, &g, false) });
                tracing::info!(
                    "intimacy/bootycall: Following pos mandy=({:.1},{:.1},{:.1}) jason=({:.1},{:.1},{:.1}) dist={:.1}m in_safe={} in_group={in_group} jveh={} mveh={} phone_open={phone_open} modal_open={modal_open}",
                    mpos.x,
                    mpos.y,
                    mpos.z,
                    ppos.x,
                    ppos.y,
                    ppos.z,
                    dist,
                    is_in_any_safehouse(ppos),
                    jason_veh.is_some(),
                    mandy_veh.is_some(),
                );
            }

            // Live-update Mandy's companion blip coordinates
            if blip_id != 0 && now_ms.saturating_sub(last_blip_ms) >= 250 {
                unsafe { set_native_blip_coords_locked(blip_id, mpos) };
                last_blip_ms = now_ms;
            }

            // Clear temporary "Jason's Place" GPS once back at any safehouse
            let at_safehouse = is_in_any_safehouse(ppos);
            if at_safehouse && crib_blip_id != 0 {
                unsafe {
                    clear_native_blip_route_locked();
                    set_native_gps_blip_locked(0);
                    remove_native_blip_locked(crib_blip_id);
                }
                crib_blip_id = 0;
            }

            // Native companion following & vehicle boarding are driven entirely by GTA 6's `CPedGroupIntelligence`
            // (`CTaskFollowLeaderInFormation` + group vehicle events) — zero mod polling loop or warping!

            // Milestone 4: Show native bottom-right `CUiPrompt`s when inside a safehouse & close to Mandy
            let show_prompts = should_show_crib_prompts(
                ppos,
                mpos,
                jason_veh.is_some(),
                mandy_veh.is_some(),
                phone_open,
                modal_open,
                scene_active,
            );
            CRIB_PROMPTS_VISIBLE.store(show_prompts, Ordering::Release);
            if show_prompts {
                crate::prompt::set_prompts(Some("Spend Time With Mandy"), Some("Send Mandy Home"));
            } else {
                crate::prompt::hide_all();
            }

            st.phase = Phase::Following {
                mandy,
                mandy_handle,
                blip_id,
                crib_blip_id,
                group,
                last_blip_ms,
                last_log_ms,
            };
        }

        Phase::InScene { mandy, mandy_handle, .. } => {
            crate::prompt::hide_all();
            CRIB_PROMPTS_VISIBLE.store(false, Ordering::Release);
            if !is_tracked_mandy(mandy, mandy_handle) {
                unsafe { cleanup_all_locked(&mut st, false, "Mandy despawned during scene") };
            }
        }

        Phase::Dismissing { mandy, mandy_handle, started_ms, nav_target, mut wandering, mut last_task_ms } => {
            if !is_tracked_mandy(mandy, mandy_handle) {
                unsafe { cleanup_all_locked(&mut st, false, "Mandy already despawned during dismissal") };
                return;
            }
            let Some(mpos) = entity_world_pos(mandy) else { return };
            let dist = ppos.dist(mpos);
            if dist >= DISMISS_DESPAWN_DIST_M || now_ms.saturating_sub(started_ms) >= DISMISS_MAX_MS {
                unsafe { cleanup_all_locked(&mut st, true, "dismissal walk complete") };
                return;
            }
            if !wandering {
                if ped_current_vehicle(mandy).is_some() {
                    st.phase = Phase::Dismissing { mandy, mandy_handle, started_ms, nav_target, wandering, last_task_ms };
                    return;
                }
                let reached_road = nav_target.map_or(true, |t| mpos.dist_2d(t) <= 4.5);
                let move_active = is_ped_task_active(mandy, TASK_ID_CONTROL_MOVEMENT);
                if reached_road || (!move_active && now_ms.saturating_sub(last_task_ms) >= 1500) {
                    unsafe {
                        let _ = task_wander_standard_locked(mandy, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                    }
                    wandering = true;
                    last_task_ms = now_ms;
                    tracing::info!(
                        "intimacy/bootycall: Mandy reached street / finished nav exit (dist={dist:.1}m) -> TASK_WANDER_STANDARD"
                    );
                }
            }
            st.phase = Phase::Dismissing { mandy, mandy_handle, started_ms, nav_target, wandering, last_task_ms };
        }
    }
}

fn start_dismissal_locked(
    st: &mut BootycallState,
    mandy: usize,
    mandy_handle: u32,
    group: Option<GroupId16>,
    ppos: Vec3,
    now_ms: u64,
) {
    if !is_tracked_mandy(mandy, mandy_handle) {
        unsafe { cleanup_all_locked(st, false, "dismissed dead/missing Mandy") };
        return;
    }
    ACTIVE_MANDY_PED.store(0, Ordering::Release);
    ACTIVE_MANDY_HANDLE.store(0, Ordering::Release);
    unsafe { leave_player_group_locked(mandy, mandy_handle, group, "dismiss") };

    // At Jason's Key Lento stilt house, route Mandy cleanly down the deck stairs & out to the open road
    // via full RAGE navmesh pathfinding (`TASK_FOLLOW_NAV_MESH_TO_COORD`) before switching to `TASK_WANDER_STANDARD`
    // (never `TASK_GO_STRAIGHT_TO_COORD`, which ignores walls, railings, and porch chairs!).
    let at_key_lento_crib = ppos.dist_2d(JASON_CRIB_CENTER) <= 45.0;
    let (nav_target, wandering) = unsafe {
        if let Some(mveh) = ped_current_vehicle(mandy) {
            let _ = task_leave_vehicle_locked(mandy, mveh, 0);
            (None, false)
        } else if at_key_lento_crib {
            clear_ped_tasks_immediately_locked(mandy);
            let _ = task_follow_nav_mesh_to_coord_locked(
                mandy,
                JASON_CRIB_DISMISS_STREET,
                1.15,
                -1,
                1.5,
                DEFAULT_NAVMESH_FINAL_HEADING,
            );
            (Some(JASON_CRIB_DISMISS_STREET), false)
        } else {
            clear_ped_tasks_immediately_locked(mandy);
            let _ = task_wander_standard_locked(mandy, DEFAULT_NAVMESH_FINAL_HEADING, 0);
            (None, true)
        }
    };
    crate::undress::request_toast("MANDY", "Mandy is heading home. Text her again anytime.", 4.0);
    st.phase = Phase::Dismissing {
        mandy,
        mandy_handle,
        started_ms: now_ms,
        nav_target,
        wandering,
        last_task_ms: now_ms,
    };
    tracing::info!(
        "intimacy/bootycall: dismissing Mandy @ {mandy:#x} (nav_target={nav_target:?}, wandering={wandering})"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safehouse_detection_covers_jasons_key_lento_crib_and_excludes_mandy_house() {
        assert!(is_in_jasons_key_lento_safehouse(JASON_CRIB_CENTER));
        assert!(is_in_any_safehouse(JASON_CRIB_CENTER));
        assert!(is_in_any_safehouse(JASON_CRIB_EAST_DRIVEWAY));
        assert!(!is_in_any_safehouse(MANDY_HOUSE_PICKUP_POS));
        assert!(!is_in_jasons_key_lento_safehouse(MANDY_HOUSE_PICKUP_POS));
    }

    #[test]
    fn mode_selection_switches_cleanly_at_80m() {
        assert_eq!(select_spawn_mode(JASON_CRIB_CENTER), SpawnMode::WalkUpAtJasonsCrib);
        assert_eq!(select_spawn_mode(JASON_CRIB_EAST_DRIVEWAY), SpawnMode::WalkUpAtJasonsCrib);
        assert_eq!(select_spawn_mode(MANDY_HOUSE_PICKUP_POS), SpawnMode::PickupAtMandyHouse);
        assert_eq!(select_spawn_mode(Vec3::new(0.0, 0.0, 5.0)), SpawnMode::PickupAtMandyHouse);
    }

    #[test]
    fn mode_b_spawn_avoids_popping_directly_on_player() {
        // Upstairs inside house or on the raised deck directly above the stairs -> ground-level stairs foot (~5s walk up)
        assert_eq!(choose_mode_b_spawn(JASON_CRIB_CENTER), JASON_CRIB_STAIRS_FOOT);
        assert_eq!(
            choose_mode_b_spawn(Vec3::new(-2355.00, -5521.70, 7.00)),
            JASON_CRIB_STAIRS_FOOT
        );
        // Downstairs right by the foot of the stairs -> fallback to ground-level south yard so she never pops in on screen
        assert_eq!(choose_mode_b_spawn(JASON_CRIB_STAIRS_FOOT), JASON_CRIB_SOUTH_YARD);
        assert_eq!(
            choose_mode_b_spawn(Vec3::new(-2353.00, -5526.00, 3.10)),
            JASON_CRIB_SOUTH_YARD
        );
        // Downstairs further away in the yard -> stairs foot is well clear
        assert_eq!(choose_mode_b_spawn(JASON_CRIB_SOUTH_YARD), JASON_CRIB_STAIRS_FOOT);
    }

    #[test]
    fn crib_prompts_require_safehouse_foot_proximity_and_idle_ui() {
        let near = Vec3::new(JASON_CRIB_CENTER.x + 1.5, JASON_CRIB_CENTER.y, JASON_CRIB_CENTER.z);
        assert!(should_show_crib_prompts(JASON_CRIB_CENTER, near, false, false, false, false, false));
        // Inside vehicle -> hidden
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, near, true, false, false, false, false));
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, near, false, true, false, false, false));
        // Phone / modal / scene active -> hidden
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, near, false, false, true, false, false));
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, near, false, false, false, true, false));
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, near, false, false, false, false, true));
        // Outside safehouse -> hidden
        assert!(!should_show_crib_prompts(
            MANDY_HOUSE_PICKUP_POS,
            Vec3::new(MANDY_HOUSE_PICKUP_POS.x + 1.0, MANDY_HOUSE_PICKUP_POS.y, MANDY_HOUSE_PICKUP_POS.z),
            false,
            false,
            false,
            false,
            false
        ));
        // Too far (> 4.2m) -> hidden
        let far = Vec3::new(JASON_CRIB_CENTER.x + 6.0, JASON_CRIB_CENTER.y, JASON_CRIB_CENTER.z);
        assert!(!should_show_crib_prompts(JASON_CRIB_CENTER, far, false, false, false, false, false));
    }

    #[test]
    fn mode_a_defers_spawn_when_far_from_mandys_house() {
        // Right outside Mandy's house or within 120m -> spawn immediately
        assert!(!should_defer_pickup_spawn(SpawnMode::PickupAtMandyHouse, MANDY_HOUSE_PICKUP_POS));
        let nearby = Vec3::new(MANDY_HOUSE_PICKUP_POS.x + 100.0, MANDY_HOUSE_PICKUP_POS.y, MANDY_HOUSE_PICKUP_POS.z);
        assert!(!should_defer_pickup_spawn(SpawnMode::PickupAtMandyHouse, nearby));
        // Far across Leonida (> 120m) -> defer spawn until Jason approaches
        let far = Vec3::new(MANDY_HOUSE_PICKUP_POS.x + 250.0, MANDY_HOUSE_PICKUP_POS.y, MANDY_HOUSE_PICKUP_POS.z);
        assert!(should_defer_pickup_spawn(SpawnMode::PickupAtMandyHouse, far));
        assert!(should_defer_pickup_spawn(SpawnMode::PickupAtMandyHouse, Vec3::new(0.0, 0.0, 5.0)));
        // Mode B never defers
        assert!(!should_defer_pickup_spawn(SpawnMode::WalkUpAtJasonsCrib, JASON_CRIB_CENTER));
    }

    #[test]
    fn blip_hashes_match_expected_joaat() {
        assert_eq!(BLIP_STYLE_OBJECTIVE, 0x1857_A152);
        assert_ne!(BLIP_SPRITE_PARTNER, 0);
    }
}
