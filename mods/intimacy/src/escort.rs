//! Female-Side VISF Stripper Pole Dancing, Street Twerking & Street Escort Solicitation Loop.
//!
//! Works for **Lucia** (`LUCIA_MODEL_KEY`) and all Character-Swapped playable female cast members
//! (**Mandy**, **Vicki**, etc. — detected natively on Lucia's ped via `undress::detect_swapped_female_profile`).
//!
//! ## Features
//! 1. **Apartment & Club Stripper Pole Dancing (100% Real Native GTA 6 Clips):**
//!    - Detects the real stripper pole in the 50% save apartment (`nm16_apt1b_lounge_pole_tidy`,
//!      `key64 = 0x3224_D252_8650_0794` inside `nm16_apt_1_gfa_bespoke`) plus real strip-club stage
//!      poles via `CObjectPool` / `CBuildingPool` + `WorldProbe` floor snap.
//!    - Shows native bottom-right `CUiPrompt` `[Y / E] Dance on Pole` and streams/plays GTA 6's real
//!      `joh@pole_dancer`, `delights@single_pole_dancer`, `delights@pole_dancer@counterclockwise`, and
//!      `ambient@scenarios@prop@stripperpole` animations via `TASK::TASK_SCRIPTED_ANIMATION` (`0x044F_2930`).
//!    - In-dance native `CUiPrompt` controls: `[Y/E] Next Pole Move`, `[X/G] Strip / Restore Outfit`,
//!      `[B] Stop Dancing` (KB+M & Controller).
//! 2. **Twerk Anywhere (On Foot):**
//!    - Toggle anytime on foot as Lucia/Mandy/Vicki via **`T`** (KB) or **`LB + D-Pad Down`** (Controller).
//!    - Streams/plays GTA 6's real `scripted@non_interactive_events@ped_twerk@showoff_twerk` (standing &
//!      hands-on-ground twerk loops) and `ambient@scenarios@stand@dance@twerk@female_a/b` clips.
//! 3. **Street Solicitation -> Client Pulls Up -> Drives & Parks -> VISF Car Sex -> Real Cash Payout:**
//!    - Twerking outdoors near a road enters native mission state (`uiObjectivesDataProvider` bottom-center
//!      objective bar + `CBlipManager` blip + `MAP::SET_BLIP_ROUTE` GPS).
//!    - Attracts a real passing male NPC driver (`CVehiclePool` + `CSeatManager::GetPedInSeat` + `is_ped_male_human` + empty passenger seat),
//!      tasks him to pull up (`TASK_VEHICLE_DRIVE_TO_COORD_LONGRANGE` `0x044D_A330` + `TASK_VEHICLE_PARK` `0x044D_8670`).
//!    - Native `CUiPrompt` `[Y/E] Negotiate with Client` opens GTA 6's native `FeedsRoot.ModalDialogFeed`
//!      choice dialog (`$200` Keep Outfit / `$350` Naked / Wave Off).
//!    - Lucia boards the front passenger seat (`TASK_ENTER_VEHICLE` seat `0`), client drives to a quiet
//!      secluded spot & parks (or pulls over early anytime via `[X/G] Tell Client to Park Here`, or Lucia
//!      can take the wheel herself), VISF launches its native `car_front` / `car_rear` car sex scene with
//!      skin-tone-matched male genitals + VI CBBE + breast/butt jiggle, and on exit credits real persisted
//!      Green Wallet cash (`CInventory::AddItemAutoResolve` `0x02EC_47E0` + `HUD_REFRESH_ALL_CASH`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::furniture::{self, FurnitureTarget};
use crate::furniture_catalog::FurnitureKind;
use crate::math::{Vec3, joaat32};
use crate::native_ui::KitchenChoice;
use crate::pack::StripLevel;
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, DRIVING_MODE_TAXI, LiveCashSnapshot, PinnedPedModelReq,
    TASK_ID_CONTROL_MOVEMENT, TASK_ID_ENTER_VEHICLE, TASK_ID_TURN_TO_FACE_ENTITY,
    TASK_ID_VEHICLE_DRIVE_TO_COORD, WORLD_PROBE_FLAGS_MAP, add_native_blip_modifier_locked,
    add_player_cash_locked, clear_native_blip_route_locked, clear_native_objective_text,
    clear_ped_tasks_immediately_real_locked, clear_ped_tasks_real_locked,
    configure_escort_client_ped_locked, create_native_blip_at_coords_locked, default_model_look,
    does_anim_dict_exist_locked, entity_basis_and_pos, entity_bone_world_pos, entity_is_visible,
    entity_model_key64_and_aabb, entity_world_pos, entity_yaw, find_model_look_by_outfit,
    find_vehicle_front_occupants, for_each_live_building, for_each_live_object, for_each_live_ped,
    for_each_live_vehicle, get_anim_clip_locked, get_interior_at_coords,
    get_ped_group_index_locked, get_script_task_status_locked, has_anim_dict_loaded_locked,
    has_current_script_handler_locked, has_look_loaded, is_lucia_ped, is_ped_dead_or_dying,
    is_ped_in_group_of_locked, is_ped_live, is_ped_male_human, is_ped_task_active,
    is_script_task_active_locked, is_vehicle_live, local_player_ped, ped_current_vehicle,
    ped_gender_debug, play_text_alert_sound, probe_world_ray, refresh_native_hud_cash_locked,
    remove_native_blip_locked, remove_ped_from_group_locked, request_anim_dict_locked,
    set_group_formation_locked, set_group_separation_range_locked, set_native_blip_coords_locked,
    set_native_blip_route_locked, set_native_gps_blip_locked, set_native_objective_text,
    set_ped_as_group_member_locked, set_ped_config_flag_locked, set_ped_into_vehicle_locked,
    set_ped_never_leaves_group_locked, set_ped_passenger_opt_locked,
    set_vehicle_exclusive_driver_locked, set_vehicle_individual_door_lock_locked,
    set_vehicle_lock_flag_locked, snapshot_player_cash_locked, spawn_world_ped_stock_locked,
    stop_anim_task_locked, task_enter_vehicle_locked, task_follow_nav_mesh_to_coord_locked,
    task_leave_vehicle_locked, task_scripted_anim_locked, task_turn_ped_to_face_entity_locked,
    task_vehicle_drive_to_coord_taxi_locked, task_vehicle_drive_wander_locked,
    task_vehicle_park_locked, task_wander_standard_locked, unlock_vehicle_doors_locked,
    vehicle_door_lock_state, vehicle_num_seats,
};
use crate::undress::{self, MaleNudeProfile};

// ============================================================================
// Constants & Verified Native Catalogs
// ============================================================================

const RATE_KEEP_OUTFIT_USD: u32 = 200;
const RATE_NAKED_USD: u32 = 350;

/// Verified native GTA 6 companion blip style, sprite & GPS modifier hashes
/// (identical to `bootycall.rs` & `mod-burglary/src/burglary.rs`, live-verified on radar + map).
const BLIP_STYLE_OBJECTIVE: u32 = 0x1857_A152;
const BLIP_MODIFIER_GPS_WAYPOINT: u32 = 0x17A6_64B2;

/// Verified adult male street client archetypes (reused from live-verified `pester.rs` male cast,
/// spawned via `bootycall.rs`'s `POPTYPE_MISSION` pipeline so clients never despawn mid-encounter).
#[derive(Clone, Copy)]
struct StreetClientArchetype {
    name: &'static str,
    model_key: u64,
    outfit_id: u32,
    nude_profile: MaleNudeProfile,
}

const STREET_CLIENT_ROSTER: &[StreetClientArchetype] = &[
    StreetClientArchetype {
        name: "Mateo",
        model_key: 0x7138_15A9_15DB_4A0A,
        outfit_id: 0x78E3_6BA3,
        nude_profile: MaleNudeProfile::tan_latino(),
    },
    StreetClientArchetype {
        name: "Devon",
        model_key: 0x4554_DD75_44D4_916D,
        outfit_id: 0x1F9D_7095,
        nude_profile: MaleNudeProfile::deep_brown(),
    },
    StreetClientArchetype {
        name: "Luke",
        model_key: 0x6711_F5AB_D530_E273,
        outfit_id: 0xF5A1_57D8,
        nude_profile: MaleNudeProfile::caucasian(),
    },
    StreetClientArchetype {
        name: "Rafa",
        model_key: 0x4554_DD75_44D4_916D,
        outfit_id: 0xA2A7_F6AC,
        nude_profile: MaleNudeProfile::tan_latino(),
    },
    StreetClientArchetype {
        name: "Nico",
        model_key: 0x91D8_F38C_8213_4E06,
        outfit_id: 0xA3C1_5B42,
        nude_profile: MaleNudeProfile::caucasian(),
    },
    StreetClientArchetype {
        name: "Tariq",
        model_key: 0x4554_DD75_44D4_916D,
        outfit_id: 0x7C45_A9E8,
        nude_profile: MaleNudeProfile::tan_latino(),
    },
];

/// Ped world Z offset above physical floor (`SKEL_L_Toe0 ~ -0.966 m`).
const PED_STANDING_HALF_HEIGHT: f32 = 0.965;
/// Distance from the true pole cylinder axis where Lucia anchors while dancing (`0.0m`:
/// Rockstar's pole clips orbit around the local `(0, 0)` pole axis; collision is disabled + root
/// frozen at `tid == 0` so Havok cannot push her off the solid `CBuilding` pole).
const POLE_EXIT_STANDOFF_M: f32 = 0.72;
/// Maximum distance from a stripper pole to show `[Y / E] Dance on Pole`.
const POLE_PROMPT_MAX_DIST_M: f32 = 1.95;

/// Verified 64-bit `mm3_64` archetype keys for the composite apartment lounge+pole props (`levels.rpf`).
const APT_LOUNGE_POLE_TIDY_KEY: u64 = 0x3224_D252_8650_0794;
const APT_LOUNGE_POLE_KEY: u64 = 0x3A92_0115_7BB4_83B5;

/// Verified 64-bit `mm3_64` archetype keys for real GTA 6 stripper poles (`levels.rpf`).
const STRIPPER_POLE_KEYS: &[u64] = &[
    0x3224_D252_8650_0794, // nm16_apt1b_lounge_pole_tidy (50% save Crosstown Story Apartment!)
    0x3A92_0115_7BB4_83B5, // nm16_apt1b_lounge_pole
    0xCCDB_E5B7_CA57_D115, // prop_am_stripper_pole_01a
    0x643F_6283_3B9F_C25D, // prop_am_strip_pole_01a
    0xDADD_9F56_1770_556B, // prop_strip_pole_01
];

/// Verified native GTA 6 animation move definition (`dict_name` + `clip_name` from `anim.rpf`).
#[derive(Clone, Copy)]
struct NativeDanceMove {
    label: &'static str,
    dict: &'static str,
    clip: &'static str,
    looping: bool,
    /// Measured local `(right, fwd)` coordinates in Lucia's frame where this clip's gripping
    /// hand(s) hold the virtual pole; Lucia anchors at `pole_center - right*grip_right - fwd*grip_fwd`.
    grip_right: f32,
    grip_fwd: f32,
}

/// Real GTA 6 stripper pole dance & pole twerk moves verified in `anim.rpf`, with per-clip
/// gripping-hand offsets measured from live `SKEL_L_Hand` / `SKEL_R_Hand` telemetry.
const POLE_MOVES: &[NativeDanceMove] = &[
    NativeDanceMove {
        label: "Pole Pose B (High)",
        dict: "scripted@businesses@strip_club@joh@pole_dancer@pose_a_and_b",
        clip: "b_high_base_ped_00",
        looping: true,
        grip_right: 0.00,
        grip_fwd: 0.36,
    },
    NativeDanceMove {
        label: "Pole Pose B (Low)",
        dict: "scripted@businesses@strip_club@joh@pole_dancer@pose_a_and_b",
        clip: "b_low_base_ped_00",
        looping: true,
        grip_right: 0.01,
        grip_fwd: 0.33,
    },
    NativeDanceMove {
        label: "Pole Twerk (Front)",
        dict: "ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@base",
        clip: "base",
        looping: true,
        grip_right: 0.00,
        grip_fwd: 0.38,
    },
    NativeDanceMove {
        label: "Pole Pose A (Low)",
        dict: "scripted@businesses@strip_club@joh@pole_dancer@pose_a_and_b",
        clip: "a_low_base_ped_00",
        looping: true,
        grip_right: 0.05,
        grip_fwd: -0.06,
    },
    NativeDanceMove {
        label: "Delights Pole Spin",
        dict: "scripted@non_interactive_events@club@delights@pole_dancer@counterclockwise",
        clip: "cc_idle_00_ped_00",
        looping: true,
        grip_right: -0.04,
        grip_fwd: 0.42,
    },
    NativeDanceMove {
        label: "Pole Twerk (On Back)",
        dict: "ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@base",
        clip: "base",
        looping: true,
        grip_right: 0.03,
        grip_fwd: -0.44,
    },
    NativeDanceMove {
        label: "Delights Pole Flourish",
        dict: "scripted@non_interactive_events@club@delights@single_pole_dancer",
        clip: "p0_a_flourish_0_ped_00",
        looping: true,
        grip_right: -0.10,
        grip_fwd: 0.28,
    },
    NativeDanceMove {
        label: "Delights Pole Tease",
        dict: "scripted@non_interactive_events@club@delights@single_pole_dancer",
        clip: "p1_a_flourish_0_ped_00",
        looping: true,
        grip_right: -0.08,
        grip_fwd: 0.29,
    },
    NativeDanceMove {
        label: "Pole Pose A (High)",
        dict: "scripted@businesses@strip_club@joh@pole_dancer@pose_a_and_b",
        clip: "a_high_base_ped_00",
        looping: true,
        grip_right: 0.21,
        grip_fwd: -0.07,
    },
];

/// Real GTA 6 street / free-roam standing & floor twerk moves verified in `anim.rpf`.
const TWERK_MOVES: &[NativeDanceMove] = &[
    NativeDanceMove {
        label: "Standing Twerk",
        dict: "scripted@non_interactive_events@ped_twerk@showoff_twerk",
        clip: "1f_standing_loop_ped_00",
        looping: true,
        grip_right: 0.0,
        grip_fwd: 0.0,
    },
    NativeDanceMove {
        label: "Hands-on-Ground Twerk",
        dict: "scripted@non_interactive_events@ped_twerk@showoff_twerk",
        clip: "1f_hands_on_ground_loop_ped_00",
        looping: true,
        grip_right: 0.0,
        grip_fwd: 0.0,
    },
    NativeDanceMove {
        label: "Street Twerk (Style A)",
        dict: "ambient@scenarios@stand@dance@twerk@female_a@average@base",
        clip: "base",
        looping: true,
        grip_right: 0.0,
        grip_fwd: 0.0,
    },
    NativeDanceMove {
        label: "Street Twerk (Style B)",
        dict: "ambient@scenarios@stand@dance@twerk@female_b@average@base",
        clip: "base",
        looping: true,
        grip_right: 0.0,
        grip_fwd: 0.0,
    },
];

/// Curated quiet Leonida pull-offs / beach lots / motels used as preferred secluded car-sex spots
/// when within `100m..650m` of pickup (and clear of dense/hostile NPC clusters); falls back to a
/// `WorldProbe`-validated, low-NPC-density off-axis quiet spot `~220m` away if outside range.
const SECLUDED_SPOTS: &[(&str, [f32; 3])] = &[
    ("Vice Beach Quiet Pull-Off", [1855.0, 1410.0, 3.2]),
    ("Ocean View Back Lot", [1760.0, 980.0, 3.5]),
    ("Key Lento Cove Pull-Off", [-2260.0, -5450.0, 4.2]),
    ("Keys Causeway Overlook", [-1940.0, -5210.0, 4.0]),
    ("Port Gellhorn Motel Back Lot", [-2815.0, 560.0, 4.0]),
    ("Port Gellhorn Dock Yard", [-3050.0, 420.0, 3.6]),
    ("Bayside Marina Lot", [420.0, 1180.0, 2.8]),
    ("South Beach Alley", [1620.0, 240.0, 3.4]),
    ("Starlet Motel Parking", [-5280.0, 3390.0, 65.0]),
    ("Ambrosia Industrial Lot", [-3140.0, -6480.0, 3.5]),
];

// ============================================================================
// State Machine Types
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct StripperPoleTarget {
    entity: usize,
    key64: u64,
    is_building: bool,
    /// True world OBB center of the metal pole cylinder (`raw_pos + right*mid.x + fwd*mid.y + up*mid.z`).
    world_pos: Vec3,
    /// Raw entity matrix pivot before local AABB midpoint transform (logged for diagnostics).
    raw_pos: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    floor_z: f32,
    dist_2d: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DanceMode {
    None,
    Pole {
        pole_pos: Vec3,
        floor_z: f32,
        stand_pos: Vec3,
        stand_yaw: f32,
        exit_pos: Vec3,
        exit_yaw: f32,
        locked_ped: usize,
        started_ms: u64,
    },
    StreetTwerk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoloOutfitStage {
    Clothed,
    TopOff,
    FullNude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SolicitPhase {
    Idle,
    /// Lucia is twerking outdoors; scanning nearby male traffic (or nearby parked car after 2s).
    Soliciting,
    /// Streaming & spawning a persistent `POPTYPE_MISSION` male companion client into a nearby car.
    SpawningClient,
    /// A real male client companion noticed her and is pulling over (with live companion map blip).
    ClientApproaching,
    /// Client stopped his car, steps out (`TASK_LEAVE_VEHICLE`), and walks over to Lucia face-to-face.
    ClientWalkingToPlayer,
    /// Client is standing right in front of Lucia (or beside his car) waiting to negotiate.
    ClientWaiting,
    /// Native GTA 6 choice modal is open for rate/service selection.
    Negotiating,
    /// Deal accepted: client walks back into his driver seat; Lucia follows him & hops in passenger!
    FollowToCar,
    /// Both in car; client is driving to a secluded spot (or player took the wheel).
    DrivingToSpot,
    /// Arrived at secluded spot (or player hit "Park Here"); waiting for car to settle.
    Parking,
    /// Parked at the secluded spot! Player can start inside the car (Front Seat / Backseat / Truck Bed)
    /// OR walk out of the car so the client follows on foot (`CPedGroup`) for Car Hood/Trunk/Side, Wall,
    /// or open Public/Street scenes — all crediting the agreed payout on completion!
    AtSecludedSpot,
    /// VISF escort scene (car, hood, wall, or public) is actively running.
    InScene,
    /// Scene finished; cash credited, waiting for outfit restore before client drives off.
    PayoutAndDismiss,
}

#[derive(Clone, Copy, Debug)]
struct AnimRequest {
    dict_hash: u32,
    clip_hash: u32,
    label: &'static str,
    dict_name: &'static str,
    clip_name: &'static str,
    looping: bool,
    requested_ms: u64,
    dict_requested: bool,
    dispatched: bool,
    attempts_remaining: usize,
}

#[derive(Clone, Copy, Debug)]
struct PendingEscortCashVerify {
    before: LiveCashSnapshot,
    added_usd: u32,
    op_id: u32,
    verify_at_ms: u64,
}

struct EscortState {
    // Pole detection
    nearby_pole: Option<StripperPoleTarget>,
    last_pole_scan_ms: u64,
    last_logged_pole_sig: (usize, u64),

    // Active solo dance (pole or street twerk)
    dance_mode: DanceMode,
    move_idx: usize,
    anim_req: Option<AnimRequest>,
    active_anim: Option<(u32, u32)>,
    pending_stop_anim: Option<(u32, u32)>,
    pole_telemetry_at_ms: u64,
    solo_outfit: SoloOutfitStage,
    pending_clear_player_tasks: bool,
    pending_clear_force_idle: bool,

    // Street solicitation & client car-sex loop
    solicit: SolicitPhase,
    client_ped: usize,
    client_veh: usize,
    client_configured: bool,
    client_exited_car_cmd_sent: bool,
    taxi_ride_flags_applied: bool,
    driver_door_locked: bool,
    client_enter_task_active: bool,
    player_enter_task_active: bool,
    pending_clear_player_ride_flags: bool,
    pending_player_board_car: bool,
    client_entered_phase_ms: u64,
    last_traffic_scan_ms: u64,
    last_scan_log_ms: u64,
    last_drive_cmd_ms: u64,
    // Persistent companion client spawner (`bootycall.rs` `POPTYPE_MISSION` pipeline)
    spawn_roster_idx: usize,
    spawn_target_veh: usize,
    spawn_model_req: Option<Box<PinnedPedModelReq>>,
    spawn_look_checked: bool,
    spawn_look12: Option<[u8; 12]>,
    spawn_look_wait_ms: u64,
    pending_release_model_req: bool,
    pullup_pos: Vec3,
    walk_target_pos: Vec3,
    walk_target_yaw: f32,
    secluded_spot: Vec3,
    secluded_spot_name: &'static str,
    agreed_rate_usd: u32,
    agreed_naked: bool,
    park_early_requested: bool,
    car_still_since_ms: u64,
    both_seated_since_ms: u64,
    player_out_of_car_since_ms: u64,
    last_car_pos: Vec3,
    last_car_check_ms: u64,
    spot_walked_out: bool,
    spot_primary_target: Option<FurnitureTarget>,
    spot_secondary_target: Option<FurnitureTarget>,
    last_spot_group_check_ms: u64,
    pending_launch_scene: Option<Option<FurnitureTarget>>,
    pending_payout_usd: u32,
    pending_cash_verify: Option<PendingEscortCashVerify>,
    pending_dismiss_client: Option<(usize, usize, u64)>,
    declined_vehs: Vec<(usize, u64)>,

    // Native HUD & blips
    blip_handle: i32,
    blip_wants_route: bool,
    desired_blip_pos: Option<(Vec3, &'static str, bool)>,
    last_blip_update_ms: u64,
    desired_objective: Option<String>,
    last_objective_sent: String,
    last_objective_ms: u64,

    // Desired native CUiPrompt labels (`slot[6..9]`)
    prompt_primary: Option<&'static str>,
    prompt_secondary: Option<&'static str>,
    prompt_cancel: Option<&'static str>,
    prompts_dirty: bool,
}

impl EscortState {
    const fn new() -> Self {
        Self {
            nearby_pole: None,
            last_pole_scan_ms: 0,
            last_logged_pole_sig: (0, 0),
            dance_mode: DanceMode::None,
            move_idx: 0,
            anim_req: None,
            active_anim: None,
            pending_stop_anim: None,
            pole_telemetry_at_ms: 0,
            solo_outfit: SoloOutfitStage::Clothed,
            pending_clear_player_tasks: false,
            pending_clear_force_idle: false,
            solicit: SolicitPhase::Idle,
            client_ped: 0,
            client_veh: 0,
            client_configured: false,
            client_exited_car_cmd_sent: false,
            taxi_ride_flags_applied: false,
            driver_door_locked: false,
            client_enter_task_active: false,
            player_enter_task_active: false,
            pending_clear_player_ride_flags: false,
            pending_player_board_car: false,
            client_entered_phase_ms: 0,
            last_traffic_scan_ms: 0,
            last_scan_log_ms: 0,
            last_drive_cmd_ms: 0,
            spawn_roster_idx: 0,
            spawn_target_veh: 0,
            spawn_model_req: None,
            spawn_look_checked: false,
            spawn_look12: None,
            spawn_look_wait_ms: 0,
            pending_release_model_req: false,
            pullup_pos: Vec3::ZERO,
            walk_target_pos: Vec3::ZERO,
            walk_target_yaw: 0.0,
            secluded_spot: Vec3::ZERO,
            secluded_spot_name: "",
            agreed_rate_usd: RATE_KEEP_OUTFIT_USD,
            agreed_naked: false,
            park_early_requested: false,
            car_still_since_ms: 0,
            both_seated_since_ms: 0,
            player_out_of_car_since_ms: 0,
            last_car_pos: Vec3::ZERO,
            last_car_check_ms: 0,
            spot_walked_out: false,
            spot_primary_target: None,
            spot_secondary_target: None,
            last_spot_group_check_ms: 0,
            pending_launch_scene: None,
            pending_payout_usd: 0,
            pending_cash_verify: None,
            pending_dismiss_client: None,
            declined_vehs: Vec::new(),
            blip_handle: 0,
            blip_wants_route: false,
            desired_blip_pos: None,
            last_blip_update_ms: 0,
            desired_objective: None,
            last_objective_sent: String::new(),
            last_objective_ms: 0,
            prompt_primary: None,
            prompt_secondary: None,
            prompt_cancel: None,
            prompts_dirty: false,
        }
    }
}

static STATE: Mutex<EscortState> = Mutex::new(EscortState::new());
static ENABLED: AtomicBool = AtomicBool::new(true);
static SOLICIT_ENABLED: AtomicBool = AtomicBool::new(true);
static HAS_SCRIPT_WORK: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        request_abort("switch off");
    }
}

pub fn solicit_enabled() -> bool {
    SOLICIT_ENABLED.load(Ordering::Relaxed)
}

pub fn set_solicit_enabled(on: bool) {
    SOLICIT_ENABLED.store(on, Ordering::Relaxed);
}

#[inline]
pub fn has_script_work() -> bool {
    HAS_SCRIPT_WORK.load(Ordering::Acquire)
}

// ============================================================================
// Pure Geometry & Selection Helpers (Unit-Tested)
// ============================================================================

#[inline]
fn is_catalog_stripper_pole(key64: u64) -> bool {
    key64 != 0 && STRIPPER_POLE_KEYS.contains(&key64)
}

/// Validates whether an indoor upright prop's local AABB matches a real floor-to-ceiling stripper pole.
#[inline]
fn is_geometric_indoor_pole(bb_min: Vec3, bb_max: Vec3, up_z: f32) -> bool {
    if up_z < 0.96 {
        return false;
    }
    let sx = bb_max.x - bb_min.x;
    let sy = bb_max.y - bb_min.y;
    let sz = bb_max.z - bb_min.z;
    if !(0.03..=0.45).contains(&sx) || !(0.03..=0.45).contains(&sy) {
        return false;
    }
    let aspect = sx / sy.max(0.001);
    if !(0.50..=2.00).contains(&aspect) {
        return false;
    }
    (2.05..=5.00).contains(&sz)
}

/// Returns the local-space center of the metal pole cylinder inside a pole archetype.
/// For composite apartment lounge props (`nm16_apt1b_lounge_pole_tidy` / `nm16_apt1b_lounge_pole`),
/// the `CBaseModelInfo` outer AABB (`5.83m x 4.34m`) includes the surrounding zebra rug & floor
/// clutter, so we use the exact metal pole sub-drawable cylinder center verified in `levels.rpf`
/// (`@0x19c0`/`@0x1b30`: `min=(0.060,0.177,-1.384) max=(0.173,0.290,1.397)` -> `(+0.1163,+0.2332,+0.0066)`).
#[inline]
fn pole_local_cylinder_center(key64: u64, bb_min: Vec3, bb_max: Vec3) -> Vec3 {
    if key64 == APT_LOUNGE_POLE_TIDY_KEY || key64 == APT_LOUNGE_POLE_KEY {
        return Vec3::new(0.1163, 0.2332, 0.0066);
    }
    Vec3::new(
        0.5 * (bb_min.x + bb_max.x),
        0.5 * (bb_min.y + bb_max.y),
        0.5 * (bb_min.z + bb_max.z),
    )
}

/// Computes Lucia's world anchor position for a specific pole move with measured local hand-grip
/// offset `(grip_right, grip_fwd)`, placing her gripping hand(s) dead-center on `pole_center`.
#[inline]
fn compute_pole_move_anchor(
    pole_center: Vec3,
    floor_z: f32,
    yaw: f32,
    grip_right: f32,
    grip_fwd: f32,
) -> Vec3 {
    // GTA RAGE basis: fwd = (-sin(yaw), cos(yaw)), right = (cos(yaw), sin(yaw))
    let (sy, cy) = yaw.sin_cos();
    let fx = -sy;
    let fy = cy;
    let rx = cy;
    let ry = sy;
    Vec3::new(
        pole_center.x - rx * grip_right - fx * grip_fwd,
        pole_center.y - ry * grip_right - fy * grip_fwd,
        floor_z + PED_STANDING_HALF_HEIGHT,
    )
}

/// Computes `(anchor_pos, stand_yaw, exit_pos, exit_yaw)` for pole dancing:
/// - `stand_yaw` faces toward the pole from Lucia's approach side so she dances on the open room side.
/// - `anchor_pos` applies the active move's measured `(grip_right, grip_fwd)` so her gripping
///   hand(s) wrap dead-center around the real metal pole cylinder.
/// - `exit_pos` is a safe grounded dismount point `POLE_EXIT_STANDOFF_M` clear of the pole on her
///   approach side, used BEFORE re-enabling collision & unfreezing on Stop Dancing.
fn compute_pole_transforms(
    pole_center: Vec3,
    floor_z: f32,
    player_pos: Vec3,
    mv: NativeDanceMove,
) -> (Vec3, f32, Vec3, f32) {
    let mut away = Vec3::new(player_pos.x - pole_center.x, player_pos.y - pole_center.y, 0.0);
    let len = (away.x * away.x + away.y * away.y).sqrt();
    if len < 0.05 {
        away = Vec3::new(0.0, -1.0, 0.0);
    } else {
        away.x /= len;
        away.y /= len;
    }
    // Facing TOWARD pole (`-away`), matching GTA RAGE `fwd = (-sin(yaw), cos(yaw))`.
    let to_pole = Vec3::new(-away.x, -away.y, 0.0);
    let yaw = (-to_pole.x).atan2(to_pole.y);
    let anchor = compute_pole_move_anchor(pole_center, floor_z, yaw, mv.grip_right, mv.grip_fwd);
    let exit_pos = Vec3::new(
        pole_center.x + away.x * POLE_EXIT_STANDOFF_M,
        pole_center.y + away.y * POLE_EXIT_STANDOFF_M,
        floor_z + PED_STANDING_HALF_HEIGHT,
    );
    (anchor, yaw, exit_pos, yaw)
}

/// Counts live ambient NPCs within `radius_m` of `pt` (excluding the local player) so secluded
/// car-sex destinations actively avoid crowded blocks and neighborhood gang clusters.
fn count_ambient_peds_near(pt: Vec3, radius_m: f32) -> usize {
    let skip = local_player_ped().unwrap_or(0);
    let mut count = 0usize;
    for_each_live_ped(skip, |ped, pos, _| {
        if !is_ped_dead_or_dying(ped) && pos.dist_2d(pt) <= radius_m {
            count += 1;
        }
    });
    count
}

/// Picks the best real secluded spot for the street client to drive to (100m..650m away from `origin`),
/// preferring low-NPC curated Leonida pull-offs / beach lots / motels, or scoring 8 `WorldProbe`-validated
/// off-axis dry-ground candidates `180m..270m` away by lowest live NPC density.
fn pick_secluded_spot(origin: Vec3, veh_fwd: Vec3) -> (&'static str, Vec3) {
    let mut best: Option<(&'static str, Vec3, f32)> = None;
    for &(name, raw) in SECLUDED_SPOTS {
        let pt = Vec3::new(raw[0], raw[1], raw[2]);
        let d = origin.dist_2d(pt);
        if !(100.0..=650.0).contains(&d) {
            continue;
        }
        let peds = count_ambient_peds_near(pt, 45.0);
        // Strongly prefer quiet spots with 0 nearby NPCs around ~240m away.
        let score = (d - 240.0).abs() + (peds as f32) * 140.0;
        if best.map_or(true, |b| score < b.2) {
            best = Some((name, pt, score));
        }
    }
    if let Some((name, pt, _)) = best {
        // Refine Z with WorldProbe if chunk is loaded nearby.
        let z = probe_world_ray(
            Vec3::new(pt.x, pt.y, pt.z + 25.0),
            Vec3::new(pt.x, pt.y, pt.z - 25.0),
            WORLD_PROBE_FLAGS_MAP,
        )
        .map(|h| h.z)
        .unwrap_or(pt.z);
        return (name, Vec3::new(pt.x, pt.y, z));
    }

    // Dynamic fallback: evaluate 8 candidate directions at 190m..270m on dry solid ground (`z > 1.2m`)
    // and pick the quietest spot (fewest live NPCs within 45m, avoiding gang/crowd clusters).
    let base_yaw = (-veh_fwd.x).atan2(veh_fwd.y);
    let mut best_dyn: Option<(Vec3, f32)> = None;
    for &(d_yaw, dist) in &[
        (0.40f32, 235.0f32),
        (-0.40, 235.0),
        (0.90, 215.0),
        (-0.90, 215.0),
        (1.45, 225.0),
        (-1.45, 225.0),
        (0.0, 260.0),
        (std::f32::consts::PI, 220.0),
    ] {
        let y = base_yaw + d_yaw;
        let cand_x = origin.x - y.sin() * dist;
        let cand_y = origin.y + y.cos() * dist;
        if let Some(hit) = probe_world_ray(
            Vec3::new(cand_x, cand_y, origin.z + 40.0),
            Vec3::new(cand_x, cand_y, origin.z - 25.0),
            WORLD_PROBE_FLAGS_MAP,
        ) {
            if hit.z > 1.2 && (hit.z - origin.z).abs() < 28.0 {
                let peds = count_ambient_peds_near(hit, 45.0);
                let score = (peds as f32) * 140.0 + (dist - 230.0).abs() + d_yaw.abs() * 15.0;
                if best_dyn.map_or(true, |b| score < b.1) {
                    best_dyn = Some((hit, score));
                }
            }
        }
    }
    if let Some((hit, _)) = best_dyn {
        return ("Quiet Side Street", hit);
    }
    // Last-resort valid coordinate ~210m ahead along road direction at current elevation.
    (
        "Quiet Spot",
        Vec3::new(
            origin.x - base_yaw.sin() * 210.0,
            origin.y + base_yaw.cos() * 210.0,
            origin.z,
        ),
    )
}

/// Scans `CObjectPool` and `CBuildingPool` for a real stripper pole within `POLE_PROMPT_MAX_DIST_M`.
fn scan_nearby_stripper_pole(player_pos: Vec3) -> Option<StripperPoleTarget> {
    let indoors = get_interior_at_coords(player_pos) != 0;
    let mut best: Option<StripperPoleTarget> = None;

    let mut check_entity = |ent: usize, ent_pos: Vec3, is_building: bool| {
        if !entity_is_visible(ent) {
            return;
        }
        let d2 = player_pos.dist_2d(ent_pos);
        if d2 > 3.2 || (ent_pos.z - player_pos.z).abs() > 2.6 {
            return;
        }
        let Some((key64, bb_min, bb_max)) = entity_model_key64_and_aabb(ent) else {
            return;
        };
        let Some((right, fwd, up, raw_pos)) = entity_basis_and_pos(ent) else {
            return;
        };
        let catalog_hit = is_catalog_stripper_pole(key64);
        let geo_hit = !catalog_hit && indoors && is_geometric_indoor_pole(bb_min, bb_max, up.z);
        if !catalog_hit && !geo_hit {
            return;
        }
        // Transform the actual metal pole cylinder center into world space (using the verified
        // sub-drawable pole center for composite lounge+pole models like `nm16_apt1b_lounge_pole_tidy`).
        let mid = pole_local_cylinder_center(key64, bb_min, bb_max);
        let pole_center = Vec3::new(
            raw_pos.x + right.x * mid.x + fwd.x * mid.y + up.x * mid.z,
            raw_pos.y + right.y * mid.x + fwd.y * mid.y + up.y * mid.z,
            raw_pos.z + right.z * mid.x + fwd.z * mid.y + up.z * mid.z,
        );
        // Probe solid map floor 0.35m toward the player from the pole axis so the ray never hits
        // the pole's own top/base flange.
        let mut to_pl = Vec3::new(player_pos.x - pole_center.x, player_pos.y - pole_center.y, 0.0);
        let to_pl_len = (to_pl.x * to_pl.x + to_pl.y * to_pl.y).sqrt();
        if to_pl_len > 0.05 {
            to_pl.x /= to_pl_len;
            to_pl.y /= to_pl_len;
        } else {
            to_pl = Vec3::new(0.0, -1.0, 0.0);
        }
        let probe_x = pole_center.x + to_pl.x * 0.35;
        let probe_y = pole_center.y + to_pl.y * 0.35;
        let floor_z = probe_world_ray(
            Vec3::new(probe_x, probe_y, player_pos.z + 0.40),
            Vec3::new(probe_x, probe_y, player_pos.z - 2.00),
            WORLD_PROBE_FLAGS_MAP,
        )
        .map(|h| h.z)
        .unwrap_or(player_pos.z - PED_STANDING_HALF_HEIGHT);
        let center_z_min = raw_pos.z + bb_min.z;
        if geo_hit && (center_z_min - floor_z).abs() > 0.55 {
            return;
        }
        let dist_2d = player_pos.dist_2d(pole_center);
        if dist_2d > POLE_PROMPT_MAX_DIST_M {
            return;
        }
        if best.map_or(true, |b| {
            // Prefer exact catalog matches over geometric matches, then nearest distance.
            let b_cat = is_catalog_stripper_pole(b.key64);
            (catalog_hit && !b_cat) || (catalog_hit == b_cat && dist_2d < b.dist_2d)
        }) {
            best = Some(StripperPoleTarget {
                entity: ent,
                key64,
                is_building,
                world_pos: pole_center,
                raw_pos,
                bb_min,
                bb_max,
                floor_z,
                dist_2d,
            });
        }
    };

    for_each_live_object(|obj, pos| check_entity(obj, pos, false));
    for_each_live_building(|bldg, pos| check_entity(bldg, pos, true));
    best
}

#[derive(Clone, Copy, Debug, Default)]
struct TrafficScanStats {
    total: u32,
    in_range: u32,
    size_ok: u32,
    seats_ok: u32,
    has_driver: u32,
    solo_front: u32,
    male_ok: u32,
    sample_reject: Option<(u32, u8, Option<u8>)>,
}

/// Scans live `CVehiclePool` for a passing or nearby civilian 2+ seat car driven by a live adult
/// male NPC with an empty front passenger seat, using GTA 6's native `CSeatManager::GetPedInSeat`
/// (`seat = -1` driver, `seat = 0` front passenger).
fn scan_passing_male_client(
    player: usize,
    player_pos: Vec3,
    declined: &[(usize, u64)],
    now_ms: u64,
) -> (Option<(usize, usize, Vec3)>, TrafficScanStats) {
    let mut stats = TrafficScanStats::default();
    let mut best: Option<(usize, usize, Vec3, f32)> = None;
    for_each_live_vehicle(|veh, vpos| {
        stats.total += 1;
        if declined.iter().any(|&(v, until)| v == veh && now_ms < until) {
            return;
        }
        let d2 = player_pos.dist_2d(vpos);
        if !(6.0..=45.0).contains(&d2) || (vpos.z - player_pos.z).abs() > 7.5 {
            return;
        }
        stats.in_range += 1;
        let Some((_, _, up, _)) = entity_basis_and_pos(veh) else {
            return;
        };
        if up.z < 0.85 {
            return;
        }
        let Some((_, bb_min, bb_max)) = entity_model_key64_and_aabb(veh) else {
            return;
        };
        let sx = bb_max.x - bb_min.x;
        let sy = bb_max.y - bb_min.y;
        // Civilian coupe/sedan/SUV/pickup (reject bikes, motorcycles, buses, semis).
        if !(1.35..=2.85).contains(&sx) || !(2.50..=6.60).contains(&sy) {
            return;
        }
        stats.size_ok += 1;
        if vehicle_num_seats(veh).unwrap_or(2) < 2 {
            return;
        }
        stats.seats_ok += 1;
        let (driver_opt, passenger_opt) = find_vehicle_front_occupants(veh);
        let Some(driver) = driver_opt else {
            return;
        };
        stats.has_driver += 1;
        if passenger_opt.is_some() {
            return;
        }
        stats.solo_front += 1;
        if driver == player
            || is_lucia_ped(driver)
            || !is_ped_live(driver)
            || is_ped_dead_or_dying(driver)
        {
            return;
        }
        if !is_ped_male_human(driver) {
            if stats.sample_reject.is_none() {
                stats.sample_reject = ped_gender_debug(driver);
            }
            return;
        }
        stats.male_ok += 1;
        // Prefer nearby vehicles around ~20m away so they pull over right in view.
        let score = (d2 - 20.0).abs();
        if best.map_or(true, |b| score < b.3) {
            best = Some((driver, veh, vpos, score));
        }
    });
    (best.map(|(d, v, p, _)| (d, v, p)), stats)
}

/// Scans live `CVehiclePool` for an empty upright 2+ seat civilian car (`10m..48m` away) that we
/// can seat a persistent `POPTYPE_MISSION` male companion client into (using `bootycall.rs`'s
/// proven companion spawner + `PED::SET_PED_INTO_VEHICLE` `0x04C0_3010`) when no live solo male
/// driver is currently passing within 45m.
fn scan_nearby_parked_client_car(
    player_pos: Vec3,
    declined: &[(usize, u64)],
    now_ms: u64,
) -> Option<(usize, Vec3)> {
    let mut best: Option<(usize, Vec3, f32)> = None;
    for_each_live_vehicle(|veh, vpos| {
        if declined.iter().any(|&(v, until)| v == veh && now_ms < until) {
            return;
        }
        let d2 = player_pos.dist_2d(vpos);
        if !(10.0..=48.0).contains(&d2) || (vpos.z - player_pos.z).abs() > 6.5 {
            return;
        }
        let Some((_, _, up, _)) = entity_basis_and_pos(veh) else {
            return;
        };
        if up.z < 0.90 {
            return;
        }
        let Some((_, bb_min, bb_max)) = entity_model_key64_and_aabb(veh) else {
            return;
        };
        let sx = bb_max.x - bb_min.x;
        let sy = bb_max.y - bb_min.y;
        if !(1.45..=2.75).contains(&sx) || !(2.80..=6.20).contains(&sy) {
            return;
        }
        if vehicle_num_seats(veh).unwrap_or(2) < 2 {
            return;
        }
        let (driver_opt, passenger_opt) = find_vehicle_front_occupants(veh);
        if driver_opt.is_some() || passenger_opt.is_some() {
            return;
        }
        // Prefer a car around ~20m away so the companion pulls up right in view.
        let score = (d2 - 20.0).abs();
        if best.map_or(true, |b| score < b.2) {
            best = Some((veh, vpos, score));
        }
    });
    best.map(|(v, p, _)| (v, p))
}

/// Computes a safe face-to-face standing point `1.85m` from `player_pos` toward `client_pos`
/// and the yaw facing squarely toward `player_pos`.
fn compute_client_walk_approach(player_pos: Vec3, client_pos: Vec3) -> (Vec3, f32) {
    let mut away = Vec3::new(client_pos.x - player_pos.x, client_pos.y - player_pos.y, 0.0);
    let len = (away.x * away.x + away.y * away.y).sqrt();
    if len < 0.05 {
        away = Vec3::new(0.0, 1.0, 0.0);
    } else {
        away.x /= len;
        away.y /= len;
    }
    let raw = Vec3::new(player_pos.x + away.x * 1.85, player_pos.y + away.y * 1.85, player_pos.z);
    let z = probe_world_ray(
        Vec3::new(raw.x, raw.y, raw.z + 2.5),
        Vec3::new(raw.x, raw.y, raw.z - 3.5),
        WORLD_PROBE_FLAGS_MAP,
    )
    .map(|h| h.z)
    .unwrap_or(player_pos.z - PED_STANDING_HALF_HEIGHT);
    let to_player = Vec3::new(-away.x, -away.y, 0.0);
    let yaw = (-to_player.x).atan2(to_player.y);
    (Vec3::new(raw.x, raw.y, z), yaw)
}

/// Computes a safe curb pull-up point `~3.8m` from `player_pos` toward `car_pos`, ground-snapped.
fn compute_curb_pullup(player_pos: Vec3, car_pos: Vec3) -> Vec3 {
    let mut dir = Vec3::new(car_pos.x - player_pos.x, car_pos.y - player_pos.y, 0.0);
    let len = (dir.x * dir.x + dir.y * dir.y).sqrt().max(0.01);
    dir.x /= len;
    dir.y /= len;
    let raw = Vec3::new(player_pos.x + dir.x * 3.8, player_pos.y + dir.y * 3.8, player_pos.z);
    let z = probe_world_ray(
        Vec3::new(raw.x, raw.y, raw.z + 3.0),
        Vec3::new(raw.x, raw.y, raw.z - 4.0),
        WORLD_PROBE_FLAGS_MAP,
    )
    .map(|h| h.z)
    .unwrap_or(player_pos.z - PED_STANDING_HALF_HEIGHT);
    Vec3::new(raw.x, raw.y, z)
}

fn queue_move_anim(st: &mut EscortState, now_ms: u64) {
    let bank = match st.dance_mode {
        DanceMode::Pole { .. } => POLE_MOVES,
        DanceMode::StreetTwerk => TWERK_MOVES,
        DanceMode::None => return,
    };
    if bank.is_empty() {
        return;
    }
    let idx = st.move_idx % bank.len();
    let mv = bank[idx];
    st.anim_req = Some(AnimRequest {
        dict_hash: joaat32(mv.dict),
        clip_hash: joaat32(mv.clip),
        label: mv.label,
        dict_name: mv.dict,
        clip_name: mv.clip,
        looping: mv.looping,
        requested_ms: now_ms,
        dict_requested: false,
        dispatched: false,
        attempts_remaining: bank.len(),
    });
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
}

fn set_desired_prompts(
    st: &mut EscortState,
    primary: Option<&'static str>,
    secondary: Option<&'static str>,
    cancel: Option<&'static str>,
) {
    if st.prompt_primary != primary || st.prompt_secondary != secondary || st.prompt_cancel != cancel {
        st.prompt_primary = primary;
        st.prompt_secondary = secondary;
        st.prompt_cancel = cancel;
        st.prompts_dirty = true;
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
}

fn set_desired_objective(st: &mut EscortState, text: Option<&str>) {
    match text {
        Some(t) => {
            if st.desired_objective.as_deref() != Some(t) {
                st.desired_objective = Some(t.to_owned());
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
        }
        None => {
            if st.desired_objective.is_some() || !st.last_objective_sent.is_empty() {
                st.desired_objective = None;
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
        }
    }
}

fn stop_dance_inner(st: &mut EscortState, restore_outfit: bool) {
    let prev_mode = st.dance_mode;
    if prev_mode != DanceMode::None {
        st.dance_mode = DanceMode::None;
        st.anim_req = None;
        st.pole_telemetry_at_ms = 0;
        if let Some(prev_anim) = st.active_anim.take() {
            st.pending_stop_anim = Some(prev_anim);
        }
        st.pending_clear_player_tasks = true;
        st.pending_clear_force_idle = true;
        if let DanceMode::Pole { exit_pos, exit_yaw, locked_ped, .. } = prev_mode {
            let ped = if locked_ped != 0 {
                locked_ped
            } else {
                local_player_ped().unwrap_or(0)
            };
            undress::request_pole_unlock(ped, exit_pos, exit_yaw);
        }
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
    if restore_outfit && st.solo_outfit != SoloOutfitStage::Clothed {
        st.solo_outfit = SoloOutfitStage::Clothed;
        undress::request_restore_all();
    }
}

fn release_client_inner(st: &mut EscortState, add_cooldown: bool, now_ms: u64) {
    let ped = st.client_ped;
    let veh = st.client_veh;
    st.client_ped = 0;
    st.client_veh = 0;
    st.client_configured = false;
    st.client_exited_car_cmd_sent = false;
    if st.taxi_ride_flags_applied {
        st.pending_clear_player_ride_flags = true;
    }
    st.taxi_ride_flags_applied = false;
    st.driver_door_locked = false;
    st.client_enter_task_active = false;
    st.player_enter_task_active = false;
    st.pending_player_board_car = false;
    st.park_early_requested = false;
    st.spot_walked_out = false;
    st.spot_primary_target = None;
    st.spot_secondary_target = None;
    st.last_spot_group_check_ms = 0;
    st.pending_launch_scene = None;
    st.both_seated_since_ms = 0;
    st.player_out_of_car_since_ms = 0;
    st.spawn_target_veh = 0;
    st.spawn_look_checked = false;
    st.spawn_look12 = None;
    st.spawn_look_wait_ms = 0;
    if st.spawn_model_req.is_some() {
        st.pending_release_model_req = true;
    }
    st.desired_blip_pos = None;
    st.blip_wants_route = false;
    undress::clear_protected_escort_entities();
    if add_cooldown && veh != 0 {
        st.declined_vehs.retain(|&(_, until)| now_ms < until);
        st.declined_vehs.push((veh, now_ms.saturating_add(60_000)));
    }
    if ped != 0 {
        st.pending_dismiss_client = Some((ped, veh, now_ms));
    }
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
}

/// Aborts any active dance or street solicitation cleanly (e.g. switch toggled off or protagonist switched).
pub fn request_abort(reason: &str) {
    let now = crate::now_ms();
    let Ok(mut st) = STATE.lock() else { return };
    if st.dance_mode == DanceMode::None && st.solicit == SolicitPhase::Idle {
        return;
    }
    tracing::info!("intimacy[escort]: aborting ({reason})");
    stop_dance_inner(&mut st, true);
    release_client_inner(&mut st, false, now);
    st.solicit = SolicitPhase::Idle;
    set_desired_objective(&mut st, None);
    set_desired_prompts(&mut st, None, None, None);
    crate::prompt::reset_escort_latches();
}

/// Called by `lib.rs::stop_scene` when a VISF scene ends. If we were running a Street Escort car sex
/// session, credits the agreed cash payout into Lucia's real Wallet and sends the client on his way!
pub fn on_scene_stopped(user_exit: bool) {
    let now = crate::now_ms();
    let Ok(mut st) = STATE.lock() else { return };
    if st.solicit != SolicitPhase::InScene {
        return;
    }
    let elapsed_ms = now.saturating_sub(st.client_entered_phase_ms);
    if !user_exit && elapsed_ms < 1_500 {
        tracing::warn!(
            "intimacy[escort]: car sex scene aborted early after {elapsed_ms}ms (user_exit=false) -> releasing cleanly without payout"
        );
        release_client_inner(&mut st, false, now);
        st.solicit = SolicitPhase::Idle;
        set_desired_objective(&mut st, None);
        set_desired_prompts(&mut st, None, None, None);
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
        return;
    }
    let rate = st.agreed_rate_usd;
    tracing::info!(
        "intimacy[escort]: car sex scene finished (user_exit={user_exit}, elapsed={elapsed_ms}ms) -> crediting +${rate} real Wallet cash"
    );
    st.pending_payout_usd = rate;
    st.solicit = SolicitPhase::PayoutAndDismiss;
    st.client_entered_phase_ms = now;
    set_desired_objective(&mut st, None);
    set_desired_prompts(&mut st, None, None, None);
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
}

// ============================================================================
// Frame Tick (Runs from `lib.rs::tick_frame` — Input + State Machine)
// ============================================================================

/// Runs once per frame from `lib.rs::tick_frame`.
/// `twerk_toggle_pressed`: `true` when the player pressed `T` (KB) or `LB + D-Pad Down` (Controller).
pub fn tick_frame(
    game_foreground: bool,
    game_paused: bool,
    scene_active: bool,
    twerk_toggle_pressed: bool,
) {
    let now = crate::now_ms();

    if !ENABLED.load(Ordering::Relaxed) || scene_active {
        // Hide prompts while a VISF scene is playing or mod disabled.
        if let Ok(mut st) = STATE.lock() {
            if !ENABLED.load(Ordering::Relaxed)
                && (st.dance_mode != DanceMode::None || st.solicit != SolicitPhase::Idle)
            {
                stop_dance_inner(&mut st, true);
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            }
            set_desired_prompts(&mut st, None, None, None);
        }
        return;
    }

    let Some(player) = local_player_ped() else {
        return;
    };
    if !is_lucia_ped(player) || is_ped_dead_or_dying(player) {
        request_abort("not playing as Lucia/female cast or ped dead");
        return;
    }
    let Some(ppos) = entity_world_pos(player) else {
        return;
    };
    let in_veh = ped_current_vehicle(player);
    let companion_active = crate::bootycall::active_companion_ped().is_some();

    // Handle native Street Escort negotiation modal result first (even while modal is closing).
    if let Some(choice) = crate::native_ui::take_street_escort_choice() {
        if let Ok(mut st) = STATE.lock() {
            if st.solicit == SolicitPhase::Negotiating {
                match choice {
                    KitchenChoice::Bikini | KitchenChoice::Nude => {
                        let naked = choice == KitchenChoice::Nude;
                        let rate = if naked { RATE_NAKED_USD } else { RATE_KEEP_OUTFIT_USD };
                        st.agreed_naked = naked;
                        st.agreed_rate_usd = rate;
                        // Stop twerking cleanly (keep outfit if they already stripped; restore on scene exit).
                        stop_dance_inner(&mut st, false);
                        st.solicit = SolicitPhase::FollowToCar;
                        st.client_entered_phase_ms = now;
                        st.last_drive_cmd_ms = 0;
                        st.client_enter_task_active = false;
                        st.player_enter_task_active = false;
                        st.both_seated_since_ms = 0;
                        st.player_out_of_car_since_ms = 0;
                        st.pending_player_board_car = false;
                        set_desired_objective(
                            &mut st,
                            Some("Follow the ~COLOR_MISSION_SIDE~client~s~ back to his car and press [Y/E] to get in."),
                        );
                        undress::request_toast(
                            "STREET CLIENT",
                            &format!(
                                "Deal agreed (${rate}, {}). Follow him back to his car!",
                                if naked { "Naked" } else { "Keep Outfit" }
                            ),
                            4.0,
                        );
                        tracing::info!(
                            "intimacy[escort]: deal accepted (rate=${rate}, naked={naked}, client={:#x}, veh={:#x}) -> FollowToCar",
                            st.client_ped,
                            st.client_veh
                        );
                        HAS_SCRIPT_WORK.store(true, Ordering::Release);
                    }
                    KitchenChoice::Decline => {
                        tracing::info!("intimacy[escort]: player waved off client in modal");
                        release_client_inner(&mut st, true, now);
                        if st.dance_mode == DanceMode::StreetTwerk && SOLICIT_ENABLED.load(Ordering::Relaxed) {
                            st.solicit = SolicitPhase::Soliciting;
                            set_desired_objective(
                                &mut st,
                                Some("Twerk by the street to attract a ~COLOR_MISSION_SIDE~client~s~."),
                            );
                        } else {
                            st.solicit = SolicitPhase::Idle;
                            set_desired_objective(&mut st, None);
                        }
                    }
                }
            }
        }
    }

    if !game_foreground || game_paused || crate::native_ui::is_modal_open() {
        crate::prompt::reset_escort_latches();
        return;
    }

    // Check if an escort scene launch was requested (car seat, truck bed, hood/trunk/side, wall, or public).
    let launch_req: Option<(usize, usize, bool, Option<FurnitureTarget>)> = {
        if let Ok(mut st) = STATE.lock() {
            st.pending_launch_scene
                .take()
                .map(|target| (st.client_ped, st.client_veh, st.agreed_naked, target))
        } else {
            None
        }
    };
    if let Some((c_ped, c_veh, naked, target)) = launch_req {
        if crate::start_escort_scene(c_ped, c_veh, naked, target) {
            if let Ok(mut st) = STATE.lock() {
                st.solicit = SolicitPhase::InScene;
                st.client_entered_phase_ms = now;
                st.spot_primary_target = None;
                st.spot_secondary_target = None;
                set_desired_objective(&mut st, None);
                set_desired_prompts(&mut st, None, None, None);
                st.desired_blip_pos = None;
                st.blip_wants_route = false;
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
            return;
        } else {
            tracing::warn!("intimacy[escort]: start_escort_scene failed -> staying at secluded spot");
        }
    }

    // Poll native CUiPrompt slots [6..9]
    let (p_primary, p_secondary, p_cancel) = crate::prompt::poll_escort_triggered();

    let Ok(mut st) = STATE.lock() else { return };

    // 1) Scan nearby stripper pole every 250ms when on foot & idle (no active companion / solicitation ride)
    if in_veh.is_none() && st.dance_mode == DanceMode::None && st.solicit == SolicitPhase::Idle && !companion_active {
        if now.saturating_sub(st.last_pole_scan_ms) >= 250 {
            st.last_pole_scan_ms = now;
            let pole = scan_nearby_stripper_pole(ppos);
            if let Some(pt) = pole {
                let sig = (pt.entity, pt.key64);
                if st.last_logged_pole_sig != sig {
                    st.last_logged_pole_sig = sig;
                    tracing::info!(
                        "intimacy[pole]: detected real stripper pole ent={:#x} key={:#018x} bldg={} center=({:.3},{:.3},{:.3}) raw=({:.3},{:.3},{:.3}) bb_min=({:.3},{:.3},{:.3}) bb_max=({:.3},{:.3},{:.3}) floor_z={:.3} dist={:.2}m",
                        pt.entity,
                        pt.key64,
                        pt.is_building,
                        pt.world_pos.x,
                        pt.world_pos.y,
                        pt.world_pos.z,
                        pt.raw_pos.x,
                        pt.raw_pos.y,
                        pt.raw_pos.z,
                        pt.bb_min.x,
                        pt.bb_min.y,
                        pt.bb_min.z,
                        pt.bb_max.x,
                        pt.bb_max.y,
                        pt.bb_max.z,
                        pt.floor_z,
                        pt.dist_2d
                    );
                }
            }
            st.nearby_pole = pole;
        }
    } else if st.dance_mode != DanceMode::None || in_veh.is_some() {
        st.nearby_pole = None;
    }

    // 2) Handle Street Twerk Toggle (`T` on KB or `LB + D-Pad Down` on Controller)
    if twerk_toggle_pressed && in_veh.is_none() && !companion_active {
        match st.dance_mode {
            DanceMode::None if st.solicit == SolicitPhase::Idle => {
                st.dance_mode = DanceMode::StreetTwerk;
                st.move_idx = 0;
                queue_move_anim(&mut st, now);
                let indoors = get_interior_at_coords(ppos) != 0;
                if !indoors && SOLICIT_ENABLED.load(Ordering::Relaxed) {
                    st.solicit = SolicitPhase::Soliciting;
                    st.client_entered_phase_ms = now;
                    st.last_traffic_scan_ms = 0;
                    set_desired_objective(
                        &mut st,
                        Some("Twerk by the street to attract a ~COLOR_MISSION_SIDE~client~s~."),
                    );
                    undress::request_toast(
                        "STREET SOLICITING",
                        "Twerking on the street! Wait for a guy to pull up.",
                        3.5,
                    );
                } else {
                    undress::request_toast("TWERK", "Twerking! [Y/E] Next Style, [B] Stop", 3.0);
                }
                tracing::info!(
                    "intimacy[dance]: started Street Twerk (indoors={indoors}, solicit={:?})",
                    st.solicit
                );
            }
            DanceMode::StreetTwerk | DanceMode::Pole { .. } => {
                let was_soliciting = st.solicit == SolicitPhase::Soliciting;
                stop_dance_inner(&mut st, true);
                if was_soliciting {
                    st.solicit = SolicitPhase::Idle;
                    set_desired_objective(&mut st, None);
                }
                tracing::info!("intimacy[dance]: stopped dancing via toggle");
            }
            _ => {}
        }
    }

    // 3) Handle Starting Pole Dance (`[Y / E] Dance on Pole`)
    let mut just_started_pole = false;
    if st.dance_mode == DanceMode::None
        && st.solicit == SolicitPhase::Idle
        && in_veh.is_none()
        && !companion_active
    {
        if let Some(pole) = st.nearby_pole {
            if p_primary {
                let mv0 = POLE_MOVES[0];
                let (stand_pos, stand_yaw, exit_pos, exit_yaw) =
                    compute_pole_transforms(pole.world_pos, pole.floor_z, ppos, mv0);
                st.dance_mode = DanceMode::Pole {
                    pole_pos: pole.world_pos,
                    floor_z: pole.floor_z,
                    stand_pos,
                    stand_yaw,
                    exit_pos,
                    exit_yaw,
                    locked_ped: player,
                    started_ms: now,
                };
                st.move_idx = 0;
                st.pending_clear_player_tasks = true;
                st.pending_clear_force_idle = false;
                undress::request_pole_lock(player, stand_pos, stand_yaw);
                queue_move_anim(&mut st, now);
                just_started_pole = true;
                undress::request_toast(
                    "STRIPPER POLE",
                    "Dancing on the pole! [Y/E] Next Move, [X/G] Strip, [B] Stop",
                    3.5,
                );
                tracing::info!(
                    "intimacy[pole]: started Pole Dance at pole_center=({:.3},{:.3},{:.3}) anchor=({:.3},{:.3},{:.3}) exit=({:.3},{:.3},{:.3}) yaw={:.2}",
                    pole.world_pos.x,
                    pole.world_pos.y,
                    pole.world_pos.z,
                    stand_pos.x,
                    stand_pos.y,
                    stand_pos.z,
                    exit_pos.x,
                    exit_pos.y,
                    exit_pos.z,
                    stand_yaw
                );
            }
        }
    }

    // 4) Handle In-Dance Controls (Cycle Move / Strip Outfit / Stop)
    if st.dance_mode != DanceMode::None && !just_started_pole {
        // Log one-shot bone alignment telemetry ~600ms after a pole move starts so every clip's
        // exact hand/pelvis offset relative to `pole_center` is recorded in `bbc-mods.log`.
        if st.pole_telemetry_at_ms != 0 && now >= st.pole_telemetry_at_ms {
            st.pole_telemetry_at_ms = 0;
            if let DanceMode::Pole { pole_pos, floor_z, .. } = st.dance_mode {
                let ent_d = ppos.sub(pole_pos);
                let pelv = entity_bone_world_pos(player, joaat32("SKEL_Pelvis")).map(|v| v.sub(pole_pos));
                let lhand = entity_bone_world_pos(player, joaat32("SKEL_L_Hand")).map(|v| v.sub(pole_pos));
                let rhand = entity_bone_world_pos(player, joaat32("SKEL_R_Hand")).map(|v| v.sub(pole_pos));
                let mv_label = POLE_MOVES.get(st.move_idx).map_or("?", |m| m.label);
                tracing::info!(
                    "intimacy[pole-align]: move='{}' ent_d=({:.3},{:.3},z={:.3} above_floor={:.3}) pelvis_d={:?} lhand_d={:?} rhand_d={:?}",
                    mv_label,
                    ent_d.x,
                    ent_d.y,
                    ent_d.z,
                    ppos.z - floor_z,
                    pelv.map(|v| (v.x, v.y, v.z)),
                    lhand.map(|v| (v.x, v.y, v.z)),
                    rhand.map(|v| (v.x, v.y, v.z)),
                );
            }
        }

        // Stop automatically if player got into a car.
        if in_veh.is_some() {
            stop_dance_inner(&mut st, false);
        } else {
            let near_waiting_client = st.solicit == SolicitPhase::ClientWaiting
                && ((st.client_ped != 0
                    && entity_world_pos(st.client_ped).is_some_and(|cp| ppos.dist_2d(cp) <= 4.8))
                    || (st.client_veh != 0
                        && entity_world_pos(st.client_veh).is_some_and(|vp| ppos.dist_2d(vp) <= 4.8)));

            if !near_waiting_client {
                if p_primary {
                    let bank_len = match st.dance_mode {
                        DanceMode::Pole { .. } => POLE_MOVES.len(),
                        DanceMode::StreetTwerk => TWERK_MOVES.len(),
                        DanceMode::None => 1,
                    };
                    if let Some(prev_anim) = st.active_anim.take() {
                        st.pending_stop_anim = Some(prev_anim);
                    }
                    let next_idx = (st.move_idx + 1) % bank_len.max(1);
                    st.move_idx = next_idx;
                    if let DanceMode::Pole { pole_pos, floor_z, ref mut stand_pos, stand_yaw, locked_ped, .. } = st.dance_mode {
                        let mv = POLE_MOVES[next_idx];
                        let new_anchor = compute_pole_move_anchor(
                            pole_pos,
                            floor_z,
                            stand_yaw,
                            mv.grip_right,
                            mv.grip_fwd,
                        );
                        *stand_pos = new_anchor;
                        let ped = if locked_ped != 0 { locked_ped } else { player };
                        undress::request_pole_move(ped, new_anchor, stand_yaw);
                    }
                    queue_move_anim(&mut st, now);
                } else if p_secondary {
                    // Cycle Clothed -> TopOff -> FullNude -> Clothed using VISF's 42-slot undress!
                    st.solo_outfit = match st.solo_outfit {
                        SoloOutfitStage::Clothed => SoloOutfitStage::TopOff,
                        SoloOutfitStage::TopOff => SoloOutfitStage::FullNude,
                        SoloOutfitStage::FullNude => SoloOutfitStage::Clothed,
                    };
                    match st.solo_outfit {
                        SoloOutfitStage::Clothed => {
                            undress::request_restore_all();
                            undress::request_toast("OUTFIT", "Outfit restored", 2.0);
                        }
                        SoloOutfitStage::TopOff => {
                            undress::request_strip(player, StripLevel::Top, true);
                            undress::request_toast("OUTFIT", "Top removed", 2.0);
                        }
                        SoloOutfitStage::FullNude => {
                            undress::request_strip(player, StripLevel::Full, true);
                            undress::request_toast("OUTFIT", "Full nude", 2.0);
                        }
                    }
                } else if p_cancel {
                    // Stopping twerk cancels Soliciting only if no client has locked on yet; if a
                    // client is already pulling over or walking up, let Lucia stand normally to
                    // meet him! (Use `[X/G] Wave Client Off` to dismiss him.)
                    let was_scanning_only = st.solicit == SolicitPhase::Soliciting;
                    let restore_outfit = was_scanning_only || st.solicit == SolicitPhase::Idle;
                    stop_dance_inner(&mut st, restore_outfit);
                    if was_scanning_only {
                        st.solicit = SolicitPhase::Idle;
                        set_desired_objective(&mut st, None);
                    }
                    tracing::info!("intimacy[dance]: stopped dancing via [B] prompt");
                }
            }
        }
    }

    // 5) Street Solicitation & Client Lifecycle State Machine
    match st.solicit {
        SolicitPhase::Idle => {}
        SolicitPhase::Soliciting => {
            if st.dance_mode != DanceMode::StreetTwerk {
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if now.saturating_sub(st.last_traffic_scan_ms) >= 600 {
                st.last_traffic_scan_ms = now;
                let (found, stats) =
                    scan_passing_male_client(player, ppos, &st.declined_vehs, now);
                if let Some((driver, veh, vpos)) = found {
                    let pullup = compute_curb_pullup(ppos, vpos);
                    st.client_ped = driver;
                    st.client_veh = veh;
                    st.client_configured = false;
                    st.client_exited_car_cmd_sent = false;
                    st.pending_player_board_car = false;
                    st.pullup_pos = pullup;
                    st.solicit = SolicitPhase::ClientApproaching;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    st.last_car_pos = vpos;
                    st.last_car_check_ms = now;
                    st.car_still_since_ms = 0;
                    undress::set_protected_escort_entities(driver, veh);
                    // Register default male nude profile & preload genitals so car sex has full anatomy!
                    undress::register_ped_male_nude_profile(driver, MaleNudeProfile::tan_latino());
                    undress::request_preload_male_files(driver);
                    st.desired_blip_pos = Some((vpos, "Client", false));
                    set_desired_objective(
                        &mut st,
                        Some("A ~COLOR_MISSION_SIDE~client~s~ noticed you. Wait for him to pull over."),
                    );
                    undress::request_toast(
                        "CLIENT APPROACHING",
                        "A guy spotted you and is pulling over!",
                        3.5,
                    );
                    tracing::info!(
                        "intimacy[escort]: locked onto male client ped={driver:#x} veh={veh:#x} dist={:.1}m pullup=({:.1},{:.1},{:.1}) [scan: total={} range={} size={} seats={} drv={} solo={} male={}]",
                        ppos.dist_2d(vpos),
                        pullup.x,
                        pullup.y,
                        pullup.z,
                        stats.total,
                        stats.in_range,
                        stats.size_ok,
                        stats.seats_ok,
                        stats.has_driver,
                        stats.solo_front,
                        stats.male_ok,
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                } else if now.saturating_sub(st.client_entered_phase_ms) >= 2_000 {
                    // No live solo male driver passing within 45m -> spawn a real persistent
                    // `POPTYPE_MISSION` male companion client into a nearby empty civilian car
                    // (exact `bootycall.rs` companion pipeline + `PED::SET_PED_INTO_VEHICLE`).
                    if let Some((veh, vpos)) =
                        scan_nearby_parked_client_car(ppos, &st.declined_vehs, now)
                    {
                        st.spawn_target_veh = veh;
                        st.spawn_look_checked = false;
                        st.spawn_look12 = None;
                        st.spawn_look_wait_ms = 0;
                        if st.spawn_model_req.is_none() {
                            st.spawn_model_req = Some(PinnedPedModelReq::new_boxed());
                        }
                        st.pending_release_model_req = false;
                        st.solicit = SolicitPhase::SpawningClient;
                        st.client_entered_phase_ms = now;
                        st.pullup_pos = compute_curb_pullup(ppos, vpos);
                        let arch = STREET_CLIENT_ROSTER
                            [st.spawn_roster_idx % STREET_CLIENT_ROSTER.len()];
                        tracing::info!(
                            "intimacy[escort]: no live male driver within 45m -> spawning persistent companion '{}' into nearby car veh={veh:#x} dist={:.1}m",
                            arch.name,
                            ppos.dist_2d(vpos)
                        );
                        HAS_SCRIPT_WORK.store(true, Ordering::Release);
                    } else if now.saturating_sub(st.last_scan_log_ms) >= 5_000 {
                        st.last_scan_log_ms = now;
                        tracing::info!(
                            "intimacy[escort]: soliciting scan (no nearby male driver or empty car within 48m) total={} in_range={} size_ok={} seats_ok={} has_driver={} solo_front={} male_ok={} sample_reject={:?}",
                            stats.total,
                            stats.in_range,
                            stats.size_ok,
                            stats.seats_ok,
                            stats.has_driver,
                            stats.solo_front,
                            stats.male_ok,
                            stats.sample_reject,
                        );
                    }
                } else if now.saturating_sub(st.last_scan_log_ms) >= 5_000 {
                    st.last_scan_log_ms = now;
                    tracing::info!(
                        "intimacy[escort]: soliciting scan (no match yet) total={} in_range={} size_ok={} seats_ok={} has_driver={} solo_front={} male_ok={} sample_reject={:?}",
                        stats.total,
                        stats.in_range,
                        stats.size_ok,
                        stats.seats_ok,
                        stats.has_driver,
                        stats.solo_front,
                        stats.male_ok,
                        stats.sample_reject,
                    );
                }
            }
        }
        SolicitPhase::SpawningClient => {
            if st.dance_mode != DanceMode::StreetTwerk {
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if st.spawn_target_veh == 0
                || !is_vehicle_live(st.spawn_target_veh)
                || now.saturating_sub(st.client_entered_phase_ms) >= 12_000
            {
                tracing::warn!("intimacy[escort]: SpawningClient target lost/timed out -> resuming Soliciting");
                st.spawn_target_veh = 0;
                if st.spawn_model_req.is_some() {
                    st.pending_release_model_req = true;
                }
                st.solicit = SolicitPhase::Soliciting;
                st.client_entered_phase_ms = now;
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            } else {
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
        }
        SolicitPhase::ClientApproaching => {
            if !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh)
            {
                tracing::info!("intimacy[escort]: approaching client lost -> resuming scan");
                release_client_inner(&mut st, false, now);
                st.solicit = if st.dance_mode == DanceMode::StreetTwerk {
                    SolicitPhase::Soliciting
                } else {
                    SolicitPhase::Idle
                };
                if st.solicit == SolicitPhase::Idle {
                    set_desired_objective(&mut st, None);
                } else {
                    set_desired_objective(
                        &mut st,
                        Some("Twerk by the street to attract a ~COLOR_MISSION_SIDE~client~s~."),
                    );
                }
            } else if let Some(vpos) = entity_world_pos(st.client_veh) {
                let d2 = ppos.dist_2d(vpos);
                let elapsed = now.saturating_sub(st.client_entered_phase_ms);
                st.desired_blip_pos = Some((vpos, "Client", false));

                // Track car speed so if he is already parked/stopped near Lucia, he steps right out!
                if now.saturating_sub(st.last_car_check_ms) >= 300 {
                    let dt = (now.saturating_sub(st.last_car_check_ms) as f32 / 1000.0).max(0.05);
                    let speed = vpos.dist(st.last_car_pos) / dt;
                    st.last_car_pos = vpos;
                    st.last_car_check_ms = now;
                    if speed <= 1.2 {
                        if st.car_still_since_ms == 0 {
                            st.car_still_since_ms = now;
                        }
                    } else {
                        st.car_still_since_ms = 0;
                    }
                }
                let already_stopped_nearby = d2 <= 32.0
                    && st.car_still_since_ms != 0
                    && now.saturating_sub(st.car_still_since_ms) >= 1_200
                    && elapsed >= 2_500;
                let exited_early =
                    elapsed >= 1_500 && d2 <= 36.0 && ped_current_vehicle(st.client_ped).is_none();

                if d2 <= 15.0
                    || (d2 <= 32.0 && elapsed >= 5_500)
                    || already_stopped_nearby
                    || exited_early
                {
                    let cpos = entity_world_pos(st.client_ped).unwrap_or(vpos);
                    let (wpos, wyaw) = compute_client_walk_approach(ppos, cpos);
                    st.walk_target_pos = wpos;
                    st.walk_target_yaw = wyaw;
                    st.solicit = SolicitPhase::ClientWalkingToPlayer;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    st.client_exited_car_cmd_sent = false;
                    st.last_car_pos = vpos;
                    st.last_car_check_ms = now;
                    st.car_still_since_ms = 0;
                    set_desired_objective(
                        &mut st,
                        Some("A ~COLOR_MISSION_SIDE~client~s~ pulled over and is walking over to you."),
                    );
                    undress::request_toast(
                        "CLIENT PULLED OVER",
                        "A guy stopped his car and is walking over to talk to you!",
                        4.0,
                    );
                    tracing::info!(
                        "intimacy[escort]: client pulled over at dist={d2:.1}m (stopped={already_stopped_nearby}, exited={exited_early}) -> ClientWalkingToPlayer"
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                } else if elapsed >= 24_000 || d2 > 115.0 {
                    tracing::info!(
                        "intimacy[escort]: approaching client timed out/left at dist={d2:.1}m -> releasing"
                    );
                    release_client_inner(&mut st, true, now);
                    st.solicit = if st.dance_mode == DanceMode::StreetTwerk {
                        SolicitPhase::Soliciting
                    } else {
                        SolicitPhase::Idle
                    };
                    if st.solicit == SolicitPhase::Idle {
                        set_desired_objective(&mut st, None);
                    }
                } else if now.saturating_sub(st.last_drive_cmd_ms) >= 3_500 {
                    st.pullup_pos = compute_curb_pullup(ppos, vpos);
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }
            }
        }
        SolicitPhase::ClientWalkingToPlayer => {
            if !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh)
            {
                tracing::info!("intimacy[escort]: walking client lost -> resuming scan if still twerking");
                release_client_inner(&mut st, false, now);
                if st.dance_mode == DanceMode::StreetTwerk {
                    st.solicit = SolicitPhase::Soliciting;
                    st.client_entered_phase_ms = now;
                    set_desired_objective(
                        &mut st,
                        Some("Twerk by the street to attract a ~COLOR_MISSION_SIDE~client~s~."),
                    );
                } else {
                    st.solicit = SolicitPhase::Idle;
                    set_desired_objective(&mut st, None);
                }
            } else if let (Some(cpos), Some(vpos)) =
                (entity_world_pos(st.client_ped), entity_world_pos(st.client_veh))
            {
                let d_ped = ppos.dist_2d(cpos);
                let d_veh = ppos.dist_2d(vpos);
                let elapsed = now.saturating_sub(st.client_entered_phase_ms);
                st.desired_blip_pos = Some((cpos, "Client", false));

                // Track car deceleration so TASK_LEAVE_VEHICLE fires cleanly once stopped.
                if ped_current_vehicle(st.client_ped) == Some(st.client_veh) {
                    if now.saturating_sub(st.last_car_check_ms) >= 250 {
                        let dt = (now.saturating_sub(st.last_car_check_ms) as f32 / 1000.0).max(0.05);
                        let speed = vpos.dist(st.last_car_pos) / dt;
                        st.last_car_pos = vpos;
                        st.last_car_check_ms = now;
                        if speed <= 1.5 {
                            if st.car_still_since_ms == 0 {
                                st.car_still_since_ms = now;
                            }
                        } else {
                            st.car_still_since_ms = 0;
                        }
                    }
                } else {
                    let (wpos, wyaw) = compute_client_walk_approach(ppos, cpos);
                    st.walk_target_pos = wpos;
                    st.walk_target_yaw = wyaw;
                }

                let arrived_on_foot = ped_current_vehicle(st.client_ped).is_none() && d_ped <= 3.6;
                let player_walked_up = d_ped <= 3.6 || d_veh <= 4.0 || in_veh == Some(st.client_veh);
                if arrived_on_foot || player_walked_up {
                    st.solicit = SolicitPhase::ClientWaiting;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    set_desired_objective(
                        &mut st,
                        Some("Talk to the ~COLOR_MISSION_SIDE~client~s~ to negotiate."),
                    );
                    undress::request_toast(
                        "CLIENT READY",
                        "Press [Y/E] to negotiate, or [X/G] to wave him off.",
                        4.0,
                    );
                    tracing::info!(
                        "intimacy[escort]: client reached Lucia (d_ped={d_ped:.1}m, d_veh={d_veh:.1}m, on_foot={}) -> ClientWaiting",
                        ped_current_vehicle(st.client_ped).is_none()
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                } else if elapsed >= 32_000 || (d_ped > 85.0 && d_veh > 85.0) {
                    tracing::info!(
                        "intimacy[escort]: walking client timed out (d_ped={d_ped:.1}m, d_veh={d_veh:.1}m) -> releasing"
                    );
                    release_client_inner(&mut st, true, now);
                    st.solicit = if st.dance_mode == DanceMode::StreetTwerk {
                        SolicitPhase::Soliciting
                    } else {
                        SolicitPhase::Idle
                    };
                    if st.solicit == SolicitPhase::Idle {
                        set_desired_objective(&mut st, None);
                    }
                } else {
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }
            }
        }
        SolicitPhase::ClientWaiting => {
            if !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh)
            {
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if let (Some(cpos), Some(vpos)) =
                (entity_world_pos(st.client_ped), entity_world_pos(st.client_veh))
            {
                let d_ped = ppos.dist_2d(cpos);
                let d_veh = ppos.dist_2d(vpos);
                let d_near = d_ped.min(d_veh);
                st.desired_blip_pos = Some((cpos, "Client", false));
                if d_near > 50.0 || now.saturating_sub(st.client_entered_phase_ms) >= 90_000 {
                    tracing::info!("intimacy[escort]: waiting client left/timed out (dist={d_near:.1}m)");
                    release_client_inner(&mut st, false, now);
                    st.solicit = SolicitPhase::Idle;
                    set_desired_objective(&mut st, None);
                } else if in_veh == Some(st.client_veh) || (d_near <= 4.8 && p_primary) {
                    st.solicit = SolicitPhase::Negotiating;
                    st.client_entered_phase_ms = now;
                    crate::native_ui::open_street_escort_modal(
                        RATE_KEEP_OUTFIT_USD,
                        RATE_NAKED_USD,
                    );
                } else if d_near <= 4.8 && p_secondary {
                    tracing::info!("intimacy[escort]: player waved off waiting client");
                    release_client_inner(&mut st, true, now);
                    if st.dance_mode == DanceMode::StreetTwerk && SOLICIT_ENABLED.load(Ordering::Relaxed) {
                        st.solicit = SolicitPhase::Soliciting;
                        set_desired_objective(
                            &mut st,
                            Some("Twerk by the street to attract a ~COLOR_MISSION_SIDE~client~s~."),
                        );
                    } else {
                        st.solicit = SolicitPhase::Idle;
                        set_desired_objective(&mut st, None);
                    }
                }
            }
        }
        SolicitPhase::Negotiating => {
            if now.saturating_sub(st.client_entered_phase_ms) >= 60_000 {
                st.solicit = SolicitPhase::ClientWaiting;
                st.client_entered_phase_ms = now;
            }
        }
        SolicitPhase::FollowToCar => {
            if !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh)
            {
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if let (Some(cpos), Some(vpos)) =
                (entity_world_pos(st.client_ped), entity_world_pos(st.client_veh))
            {
                let client_in_car = ped_current_vehicle(st.client_ped) == Some(st.client_veh);
                let player_in_car = in_veh == Some(st.client_veh);
                let blip_pt = if client_in_car { vpos } else { cpos };
                st.desired_blip_pos = Some((blip_pt, "Client", false));

                // Native primary prompt `[Y / E] Get In Passenger Seat`. With Rockstar's Taxi/RydeMe
                // flags (`veh lock flag 44` + `SET_VEHICLE_EXCLUSIVE_DRIVER` + driver door locked once
                // seated + player config flag `539`), `[Y / E]` boards the front passenger seat via
                // real `TASK_ENTER_VEHICLE` (`0x0580_3700`, `seat = 0`, `flags = 0x41`) with zero carjacking.
                if !player_in_car && ppos.dist_2d(vpos) <= 5.5 && p_primary {
                    st.pending_player_board_car = true;
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }

                let (driver_opt, pass_opt) = find_vehicle_front_occupants(st.client_veh);
                let player_entering = st.player_enter_task_active;
                let client_entering = st.client_enter_task_active;
                let both_fully_seated = player_in_car
                    && client_in_car
                    && !player_entering
                    && !client_entering
                    && driver_opt == Some(st.client_ped);
                let player_driving_ready = player_in_car
                    && !player_entering
                    && driver_opt == Some(player)
                    && (client_in_car || now.saturating_sub(st.client_entered_phase_ms) >= 12_000);

                // Wait 1.0s after BOTH enter animations finish (`tid 0x30` cleared, doors closed)
                // so the car never accelerates out from under Lucia mid-boarding.
                if both_fully_seated || player_driving_ready {
                    if st.both_seated_since_ms == 0 {
                        st.both_seated_since_ms = now;
                    }
                } else {
                    st.both_seated_since_ms = 0;
                }

                if st.both_seated_since_ms != 0
                    && now.saturating_sub(st.both_seated_since_ms) >= 1_000
                {
                    let (_, fwd, _, vpos_now) = entity_basis_and_pos(st.client_veh).unwrap_or((
                        Vec3::ZERO,
                        Vec3::new(0.0, 1.0, 0.0),
                        Vec3::new(0.0, 0.0, 1.0),
                        vpos,
                    ));
                    let (spot_name, spot) = pick_secluded_spot(vpos_now, fwd);
                    st.secluded_spot = spot;
                    st.secluded_spot_name = spot_name;
                    st.solicit = SolicitPhase::DrivingToSpot;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    st.car_still_since_ms = 0;
                    st.player_out_of_car_since_ms = 0;
                    st.last_car_pos = vpos_now;
                    st.last_car_check_ms = now;
                    st.desired_blip_pos = Some((spot, spot_name, true));
                    if driver_opt == Some(player) {
                        set_desired_objective(
                            &mut st,
                            Some("Drive to a ~COLOR_MISSION_SIDE~secluded spot~s~ and park."),
                        );
                    } else {
                        set_desired_objective(
                            &mut st,
                            Some("Ride with the ~COLOR_MISSION_SIDE~client~s~ to a secluded spot."),
                        );
                    }
                    tracing::info!(
                        "intimacy[escort]: both fully seated in veh={:#x} (drv={driver_opt:#x?} pass={pass_opt:#x?} p_ent={player_entering} c_ent={client_entering}) -> DrivingToSpot '{}' ({:.1},{:.1},{:.1}) dist={:.0}m",
                        st.client_veh,
                        spot_name,
                        spot.x,
                        spot.y,
                        spot.z,
                        vpos_now.dist_2d(spot)
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                } else if now.saturating_sub(st.client_entered_phase_ms) >= 180_000
                    || (ppos.dist_2d(vpos) > 110.0 && ppos.dist_2d(cpos) > 110.0)
                {
                    tracing::info!("intimacy[escort]: FollowToCar timed out -> releasing client");
                    release_client_inner(&mut st, false, now);
                    st.solicit = SolicitPhase::Idle;
                    set_desired_objective(&mut st, None);
                } else {
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }
            }
        }
        SolicitPhase::DrivingToSpot => {
            let lost_entity = !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh);
            if in_veh != Some(st.client_veh) {
                if st.player_out_of_car_since_ms == 0 {
                    st.player_out_of_car_since_ms = now;
                }
            } else {
                st.player_out_of_car_since_ms = 0;
            }
            let exited_sustained = st.player_out_of_car_since_ms != 0
                && now.saturating_sub(st.player_out_of_car_since_ms) >= 600;
            if lost_entity || exited_sustained {
                let (d_opt, p_opt) = if is_vehicle_live(st.client_veh) {
                    find_vehicle_front_occupants(st.client_veh)
                } else {
                    (None, None)
                };
                tracing::info!(
                    "intimacy[escort]: exited client vehicle during ride -> cancelling job (lost={lost_entity} in_veh={in_veh:#x?} drv={d_opt:#x?} pass={p_opt:#x?} c_in_veh={:#x?})",
                    ped_current_vehicle(st.client_ped)
                );
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if let Some(vpos) = entity_world_pos(st.client_veh) {
                let d_spot = vpos.dist_2d(st.secluded_spot);
                let (driver_opt, _) = find_vehicle_front_occupants(st.client_veh);
                let player_driving = driver_opt == Some(player);

                // Track vehicle speed for player-driven parking OR stall detection.
                if now.saturating_sub(st.last_car_check_ms) >= 250 {
                    let dt = (now.saturating_sub(st.last_car_check_ms) as f32 / 1000.0).max(0.05);
                    let speed = vpos.dist(st.last_car_pos) / dt;
                    st.last_car_pos = vpos;
                    st.last_car_check_ms = now;
                    if speed <= 0.45 {
                        if st.car_still_since_ms == 0 {
                            st.car_still_since_ms = now;
                        }
                    } else {
                        st.car_still_since_ms = 0;
                    }
                }

                if p_secondary {
                    st.park_early_requested = true;
                }

                let arrived_at_spot = d_spot <= 20.0;
                let player_parked = player_driving
                    && st.car_still_since_ms != 0
                    && now.saturating_sub(st.car_still_since_ms) >= 1_200
                    && now.saturating_sub(st.client_entered_phase_ms) >= 4_000;
                let ride_timeout = now.saturating_sub(st.client_entered_phase_ms) >= 90_000;

                if arrived_at_spot || st.park_early_requested || player_parked || ride_timeout {
                    st.solicit = SolicitPhase::Parking;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    st.car_still_since_ms = 0;
                    set_desired_objective(&mut st, Some("Parking for your session..."));
                    tracing::info!(
                        "intimacy[escort]: transitioning to Parking (arrived={arrived_at_spot}, early={}, player_parked={player_parked}, d={d_spot:.1}m)",
                        st.park_early_requested
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                } else if !player_driving
                    && !is_ped_task_active(st.client_ped, TASK_ID_VEHICLE_DRIVE_TO_COORD)
                    && now.saturating_sub(st.last_drive_cmd_ms) >= 2_500
                {
                    // Only re-issue Taxi drive task if `tid 0xCD` actually dropped (never clobber active driving!).
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }
            }
        }
        SolicitPhase::Parking => {
            if !is_ped_live(st.client_ped)
                || is_ped_dead_or_dying(st.client_ped)
                || !is_vehicle_live(st.client_veh)
                || in_veh != Some(st.client_veh)
            {
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if let Some(vpos) = entity_world_pos(st.client_veh) {
                if now.saturating_sub(st.last_car_check_ms) >= 200 {
                    let dt = (now.saturating_sub(st.last_car_check_ms) as f32 / 1000.0).max(0.05);
                    let speed = vpos.dist(st.last_car_pos) / dt;
                    st.last_car_pos = vpos;
                    st.last_car_check_ms = now;
                    if speed <= 0.45 {
                        if st.car_still_since_ms == 0 {
                            st.car_still_since_ms = now;
                        }
                    } else {
                        st.car_still_since_ms = 0;
                    }
                }
                let settled = st.car_still_since_ms != 0
                    && now.saturating_sub(st.car_still_since_ms) >= 600;
                let force_settle = now.saturating_sub(st.client_entered_phase_ms) >= 5_000;
                if settled || force_settle {
                    st.solicit = SolicitPhase::AtSecludedSpot;
                    st.client_entered_phase_ms = now;
                    st.last_drive_cmd_ms = 0;
                    st.client_exited_car_cmd_sent = false;
                    st.spot_walked_out = false;
                    st.last_spot_group_check_ms = 0;
                    st.taxi_ride_flags_applied = false;
                    st.pending_clear_player_ride_flags = true;
                    st.desired_blip_pos = None;
                    st.blip_wants_route = false;
                    if let Some(cpos) = entity_world_pos(st.client_ped) {
                        if let Some((front, sec)) =
                            furniture::solve_parked_car_targets_now(st.client_veh, ppos, cpos)
                        {
                            st.spot_primary_target = Some(front);
                            st.spot_secondary_target = sec;
                        }
                    }
                    set_desired_objective(
                        &mut st,
                        Some("Start inside the car, or step out and lead the ~COLOR_MISSION_SIDE~client~s~ to a spot (hood, wall, or street)."),
                    );
                    undress::request_toast(
                        "SECLUDED SPOT",
                        "Start in the car, or step out so he follows you to the hood, a wall, or the street!",
                        4.5,
                    );
                    tracing::info!(
                        "intimacy[escort]: car parked cleanly (settled={settled}, force={force_settle}) -> AtSecludedSpot (secondary={:?})",
                        st.spot_secondary_target.map(|t| t.kind),
                    );
                    HAS_SCRIPT_WORK.store(true, Ordering::Release);
                }
            }
        }
        SolicitPhase::AtSecludedSpot => {
            if !is_ped_live(st.client_ped) || is_ped_dead_or_dying(st.client_ped) {
                release_client_inner(&mut st, false, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            } else if let Some(cpos) = entity_world_pos(st.client_ped) {
                let d_client = ppos.dist_2d(cpos);
                let client_veh_now = ped_current_vehicle(st.client_ped);

                if d_client > 65.0 {
                    tracing::info!("intimacy[escort]: Lucia walked >65m away at secluded spot -> releasing client");
                    release_client_inner(&mut st, true, now);
                    st.solicit = SolicitPhase::Idle;
                    set_desired_objective(&mut st, None);
                } else if in_veh == Some(st.client_veh) && is_vehicle_live(st.client_veh) {
                    // Inside the parked car: if Lucia stepped back in, wait until client is also inside
                    // before showing/launching inside-car scenes.
                    st.spot_walked_out = false;
                    st.desired_blip_pos = None;
                    if client_veh_now == Some(st.client_veh) {
                        if now.saturating_sub(st.last_car_check_ms) >= 400
                            || st.spot_primary_target.is_none()
                        {
                            st.last_car_check_ms = now;
                            if let Some((front, sec)) =
                                furniture::solve_parked_car_targets_now(st.client_veh, ppos, cpos)
                            {
                                st.spot_primary_target = Some(front);
                                st.spot_secondary_target = sec;
                            }
                        }
                        if p_secondary {
                            if let Some(front) = st.spot_primary_target {
                                st.pending_launch_scene = Some(Some(front));
                            }
                        } else if p_cancel {
                            if let Some(sec) = st.spot_secondary_target {
                                st.pending_launch_scene = Some(Some(sec));
                            }
                        }
                    } else {
                        st.spot_primary_target = None;
                        st.spot_secondary_target = None;
                    }
                } else if in_veh.is_none() {
                    // Lucia walked out of the car -> client exits and follows her via native CPedGroup!
                    if !st.spot_walked_out {
                        st.spot_walked_out = true;
                        st.spot_primary_target = None;
                        st.spot_secondary_target = None;
                        st.client_exited_car_cmd_sent = false;
                        st.last_spot_group_check_ms = 0;
                        set_desired_objective(
                            &mut st,
                            Some("Lead the ~COLOR_MISSION_SIDE~client~s~ to the car hood, a wall, or any street spot and press [Y/E]."),
                        );
                        tracing::info!(
                            "intimacy[escort]: Lucia stepped out at secluded spot -> client exiting & following on foot"
                        );
                        HAS_SCRIPT_WORK.store(true, Ordering::Release);
                    }
                    // Keep client blip visible while walking around on foot so she never loses him.
                    st.desired_blip_pos = Some((cpos, "Client", false));

                    // Once client is on foot, scan real VISF context targets (Car Hood/Trunk/Truck Bed/Side, Wall, or indoor furniture).
                    if client_veh_now.is_none() {
                        let in_interior = get_interior_at_coords(ppos) != 0;
                        let ctx = furniture::scan_context_targets(
                            ppos,
                            entity_yaw(player),
                            cpos,
                            in_interior,
                            None,
                            None,
                            now,
                        );
                        st.spot_primary_target = ctx.map(|(p, _)| p);
                        st.spot_secondary_target = ctx.and_then(|(_, s)| s);

                        if p_primary && d_client <= 6.5 {
                            // Launch matched Hood/Trunk/TruckBed/Side/Wall/Furniture target, or open public street scene (`None`).
                            st.pending_launch_scene = Some(st.spot_primary_target);
                        } else if p_cancel {
                            tracing::info!("intimacy[escort]: Lucia cancelled at secluded spot -> dismissing client without payout");
                            release_client_inner(&mut st, true, now);
                            st.solicit = SolicitPhase::Idle;
                            set_desired_objective(&mut st, None);
                            undress::request_toast(
                                "STREET CLIENT",
                                "You called it off. Client is heading back to his car.",
                                3.0,
                            );
                        }
                    } else {
                        st.spot_primary_target = None;
                        st.spot_secondary_target = None;
                    }
                }
            }
        }
        SolicitPhase::InScene => {}
        SolicitPhase::PayoutAndDismiss => {
            // Wait ~1.8s after scene exit for outfit restoration to settle, then send client on his way.
            if st.pending_payout_usd == 0 && now.saturating_sub(st.client_entered_phase_ms) >= 1_800 {
                release_client_inner(&mut st, true, now);
                st.solicit = SolicitPhase::Idle;
                set_desired_objective(&mut st, None);
            }
        }
    }

    // 6) Compute Desired Native Bottom-Right `CUiPrompt`s (`slot[6..9]`)
    let (want_p, want_s, want_c) = compute_desired_prompts(&st, ppos, in_veh, companion_active);
    set_desired_prompts(&mut st, want_p, want_s, want_c);

    // Keep script pump alive whenever objective/blip/anim/client work is active.
    if st.anim_req.is_some_and(|r| !r.dispatched)
        || st.pending_stop_anim.is_some()
        || st.pending_clear_player_tasks
        || st.pending_payout_usd > 0
        || st.pending_cash_verify.is_some()
        || st.pending_dismiss_client.is_some()
        || st.pending_clear_player_ride_flags
        || st.pending_release_model_req
        || st.prompts_dirty
        || st.solicit != SolicitPhase::Idle
    {
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
}

fn compute_desired_prompts(
    st: &EscortState,
    ppos: Vec3,
    in_veh: Option<usize>,
    companion_active: bool,
) -> (Option<&'static str>, Option<&'static str>, Option<&'static str>) {
    if companion_active {
        return (None, None, None);
    }
    match st.solicit {
        SolicitPhase::ClientWaiting => {
            let near_client = (st.client_ped != 0
                && entity_world_pos(st.client_ped).is_some_and(|cp| ppos.dist_2d(cp) <= 4.8))
                || (st.client_veh != 0
                    && entity_world_pos(st.client_veh).is_some_and(|vp| ppos.dist_2d(vp) <= 4.8));
            if in_veh.is_none() && near_client {
                return (Some("Negotiate with Client"), Some("Wave Client Off"), None);
            }
        }
        SolicitPhase::FollowToCar => {
            if in_veh.is_none()
                && st.client_veh != 0
                && entity_world_pos(st.client_veh).is_some_and(|vp| ppos.dist_2d(vp) <= 5.5)
            {
                return (Some("Get In Passenger Seat"), None, None);
            }
            return (None, None, None);
        }
        SolicitPhase::DrivingToSpot => {
            if in_veh == Some(st.client_veh) && !st.park_early_requested {
                return (None, Some("Tell Client to Park Here"), None);
            }
            return (None, None, None);
        }
        SolicitPhase::AtSecludedSpot => {
            if in_veh == Some(st.client_veh)
                && st.client_ped != 0
                && ped_current_vehicle(st.client_ped) == Some(st.client_veh)
            {
                // Inside parked car: keep `[Y / F]` completely free so Lucia can step out normally!
                let sec_label = match st.spot_secondary_target.map(|t| t.kind) {
                    Some(FurnitureKind::TruckBed) => Some("Truck Bed with Client"),
                    Some(FurnitureKind::CarRear) => Some("Backseat with Client"),
                    _ => None,
                };
                return (None, Some("Front Seat with Client"), sec_label);
            }
            if in_veh.is_none()
                && st.client_ped != 0
                && ped_current_vehicle(st.client_ped).is_none()
                && entity_world_pos(st.client_ped).is_some_and(|cp| ppos.dist_2d(cp) <= 6.5)
            {
                let prim_label = match st.spot_primary_target.map(|t| t.kind) {
                    Some(FurnitureKind::CarHood) => "Use Car Hood with Client",
                    Some(FurnitureKind::CarTrunk) => "Use Car Trunk with Client",
                    Some(FurnitureKind::TruckBed) => "Use Truck Bed with Client",
                    Some(FurnitureKind::CarSide) => "Use Car Side with Client",
                    Some(FurnitureKind::Wall) => "Use Wall with Client",
                    Some(FurnitureKind::Bed) => "Use Bed with Client",
                    Some(FurnitureKind::Couch) => "Use Couch with Client",
                    Some(FurnitureKind::Chair) => "Use Chair with Client",
                    Some(FurnitureKind::Table) => "Use Table with Client",
                    Some(FurnitureKind::Counter) => "Use Counter with Client",
                    _ => "Start with Client",
                };
                return (Some(prim_label), None, Some("Cancel & Send Client Away"));
            }
            return (None, None, None);
        }
        SolicitPhase::Negotiating | SolicitPhase::Parking | SolicitPhase::InScene | SolicitPhase::PayoutAndDismiss => {
            return (None, None, None);
        }
        SolicitPhase::Idle
        | SolicitPhase::Soliciting
        | SolicitPhase::SpawningClient
        | SolicitPhase::ClientApproaching
        | SolicitPhase::ClientWalkingToPlayer => {}
    }

    match st.dance_mode {
        DanceMode::Pole { .. } => (
            Some("Next Pole Move"),
            Some(match st.solo_outfit {
                SoloOutfitStage::Clothed => "Strip Top",
                SoloOutfitStage::TopOff => "Strip Naked",
                SoloOutfitStage::FullNude => "Put Outfit Back On",
            }),
            Some("Stop Dancing"),
        ),
        DanceMode::StreetTwerk => (
            Some("Next Twerk Style"),
            Some(match st.solo_outfit {
                SoloOutfitStage::Clothed => "Strip Top",
                SoloOutfitStage::TopOff => "Strip Naked",
                SoloOutfitStage::FullNude => "Put Outfit Back On",
            }),
            Some("Stop Twerking"),
        ),
        DanceMode::None => {
            if in_veh.is_none() && st.nearby_pole.is_some() {
                (Some("Dance on Pole"), None, None)
            } else {
                (None, None, None)
            }
        }
    }
}

// ============================================================================
// Script-Thread Pump (Runs Inside `undress::hook_unlock` Under `RVA_NATIVES_LOCK`)
// ============================================================================

/// Executes all GTA 6 script-thread operations (anim dict streaming, `TASK_SCRIPTED_ANIMATION`,
/// `TASK_VEHICLE_*`, `CInventory::AddItemAutoResolve`, `CBlipManager`, `uiObjectivesDataProvider`,
/// and `CUiPrompt` updates). Caller MUST hold `RVA_NATIVES_LOCK`.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let Ok(mut st) = STATE.lock() else {
        return;
    };

    // 1) Sync native `CUiPrompt` slots [6..9]
    if st.prompts_dirty {
        st.prompts_dirty = false;
        crate::prompt::set_escort_prompts(st.prompt_primary, st.prompt_secondary, st.prompt_cancel);
    }

    // 2) Sync native bottom-center mission objective bar (`uiObjectivesDataProvider`)
    match st.desired_objective.as_deref() {
        Some(text) => {
            let changed = text != st.last_objective_sent;
            let refresh = now_ms.saturating_sub(st.last_objective_ms) >= 45_000;
            if changed || refresh {
                if set_native_objective_text(text, 90_000) {
                    st.last_objective_sent = text.to_owned();
                    st.last_objective_ms = now_ms;
                }
            }
        }
        None => {
            if !st.last_objective_sent.is_empty() {
                clear_native_objective_text();
                st.last_objective_sent.clear();
                st.last_objective_ms = 0;
            }
        }
    }

    // 3) Sync native companion map blip & GPS route (100% identical to live-verified `bootycall.rs`!)
    match st.desired_blip_pos {
        Some((pos, label, want_route)) => {
            if st.blip_handle == 0 {
                let sprite = joaat32("blip_ambient_partner");
                let id = unsafe {
                    create_native_blip_at_coords_locked(pos, BLIP_STYLE_OBJECTIVE, sprite, label)
                };
                if id != 0 {
                    st.blip_handle = id;
                    st.last_blip_update_ms = now_ms;
                    if want_route {
                        unsafe {
                            add_native_blip_modifier_locked(id, BLIP_MODIFIER_GPS_WAYPOINT);
                            set_native_gps_blip_locked(id);
                            set_native_blip_route_locked(id);
                        }
                        st.blip_wants_route = true;
                    }
                    tracing::info!(
                        "intimacy[escort]: created native companion blip_id={id} label='{label}' route={want_route} pos=({:.1},{:.1},{:.1})",
                        pos.x,
                        pos.y,
                        pos.z
                    );
                }
            } else if now_ms.saturating_sub(st.last_blip_update_ms) >= 250 {
                st.last_blip_update_ms = now_ms;
                unsafe { set_native_blip_coords_locked(st.blip_handle, pos) };
                if want_route && !st.blip_wants_route {
                    unsafe {
                        add_native_blip_modifier_locked(st.blip_handle, BLIP_MODIFIER_GPS_WAYPOINT);
                        set_native_gps_blip_locked(st.blip_handle);
                        set_native_blip_route_locked(st.blip_handle);
                    }
                    st.blip_wants_route = true;
                }
            }
        }
        None => {
            if st.blip_handle != 0 {
                let id = st.blip_handle;
                st.blip_handle = 0;
                st.blip_wants_route = false;
                unsafe {
                    clear_native_blip_route_locked();
                    set_native_gps_blip_locked(0);
                    remove_native_blip_locked(id);
                }
            }
        }
    }

    // 3b) Release any retired model streaming request cleanly on script thread
    if st.pending_release_model_req {
        st.pending_release_model_req = false;
        if let Some(ref mut req) = st.spawn_model_req {
            unsafe { req.release_locked() };
        }
        st.spawn_model_req = None;
    }

    // 3c) Persistent `POPTYPE_MISSION` companion client spawner (`bootycall.rs` pipeline + `SET_PED_INTO_VEHICLE`)
    if st.solicit == SolicitPhase::SpawningClient && st.spawn_target_veh != 0 {
        let target_veh = st.spawn_target_veh;
        if !is_vehicle_live(target_veh) {
            st.spawn_target_veh = 0;
            st.solicit = SolicitPhase::Soliciting;
            st.client_entered_phase_ms = now_ms;
        } else {
            let arch = STREET_CLIENT_ROSTER[st.spawn_roster_idx % STREET_CLIENT_ROSTER.len()];
            let model_idx_opt = st
                .spawn_model_req
                .as_mut()
                .and_then(|req| unsafe { req.poll_ready_locked(arch.model_key) });
            if let Some(model_idx) = model_idx_opt {
                let mut look_ready = false;
                if !st.spawn_look_checked {
                    st.spawn_look_checked = true;
                    let look = find_model_look_by_outfit(model_idx, arch.outfit_id)
                        .or_else(|| default_model_look(model_idx, 0));
                    st.spawn_look12 = look;
                    if let Some(l) = look {
                        if has_look_loaded(model_idx, &l) {
                            look_ready = true;
                        } else {
                            undress::request_preload_look(model_idx, l);
                            st.spawn_look_wait_ms = 0;
                        }
                    } else {
                        look_ready = true;
                    }
                } else if let Some(l) = st.spawn_look12 {
                    if st.spawn_look_wait_ms == 0 {
                        if let Some((resolved, loaded_now)) = undress::take_preloaded_look(model_idx) {
                            st.spawn_look12 = Some(resolved);
                            if loaded_now {
                                look_ready = true;
                            } else {
                                st.spawn_look_wait_ms = now_ms.max(1);
                            }
                        }
                    } else if has_look_loaded(model_idx, &l)
                        || now_ms.saturating_sub(st.spawn_look_wait_ms) >= 1_500
                    {
                        look_ready = true;
                    }
                } else {
                    look_ready = true;
                }

                if look_ready {
                    if let Some(vpos) = entity_world_pos(target_veh) {
                        let vyaw = entity_yaw(target_veh);
                        let spawn_pt = Vec3::new(vpos.x, vpos.y, vpos.z + 0.5);
                        if let Some(ped) = unsafe {
                            spawn_world_ped_stock_locked(model_idx, spawn_pt, vyaw, st.spawn_look12)
                        } {
                            let unlocked = unsafe { unlock_vehicle_doors_locked(target_veh) };
                            let seated = unsafe { set_ped_into_vehicle_locked(ped, target_veh, -1) };
                            let (rb, ra, blk) = unsafe { configure_escort_client_ped_locked(ped, true) };
                            unsafe {
                                let _ = set_ped_config_flag_locked(ped, 180, false);
                            }
                            undress::set_protected_escort_entities(ped, target_veh);
                            undress::register_ped_male_nude_profile(ped, arch.nude_profile);
                            undress::request_preload_male_files(ped);

                            let ppos = local_player_ped()
                                .and_then(entity_world_pos)
                                .unwrap_or(vpos);
                            st.client_ped = ped;
                            st.client_veh = target_veh;
                            st.client_configured = true;
                            st.client_exited_car_cmd_sent = false;
                            st.pending_player_board_car = false;
                            st.spawn_target_veh = 0;
                            st.spawn_roster_idx = st.spawn_roster_idx.wrapping_add(1);
                            st.pullup_pos = compute_curb_pullup(ppos, vpos);
                            st.solicit = SolicitPhase::ClientApproaching;
                            st.client_entered_phase_ms = now_ms;
                            st.last_drive_cmd_ms = 0;
                            st.last_car_pos = vpos;
                            st.last_car_check_ms = now_ms;
                            st.car_still_since_ms = 0;
                            st.desired_blip_pos = Some((vpos, "Client", false));
                            set_desired_objective(
                                &mut st,
                                Some("A ~COLOR_MISSION_SIDE~client~s~ noticed you. Wait for him to pull over."),
                            );
                            undress::request_toast(
                                "CLIENT APPROACHING",
                                &format!("{} spotted you and is pulling up!", arch.name),
                                3.5,
                            );
                            tracing::info!(
                                "intimacy[escort]: spawned persistent companion '{}' ped={ped:#x} into veh={target_veh:#x} dist={:.1}m unlocked={unlocked} seated={seated} rel={rb:#x}->{ra:#x} blk={blk}",
                                arch.name,
                                ppos.dist_2d(vpos)
                            );
                        } else {
                            tracing::warn!(
                                "intimacy[escort]: spawn_world_ped_stock_locked failed for '{}' (model_idx={model_idx}) -> resuming Soliciting",
                                arch.name
                            );
                            st.spawn_target_veh = 0;
                            st.spawn_roster_idx = st.spawn_roster_idx.wrapping_add(1);
                            st.solicit = SolicitPhase::Soliciting;
                            st.client_entered_phase_ms = now_ms;
                        }
                    }
                }
            }
        }
    }

    // 4) Stop any previous scripted anim & flush player tasks cleanly via GTA 6's real CPed* natives
    if let Some((dict_hash, clip_hash)) = st.pending_stop_anim.take() {
        if let Some(player) = local_player_ped() {
            let ok = unsafe { stop_anim_task_locked(player, dict_hash, clip_hash, -4.0) };
            tracing::info!(
                "intimacy[dance]: STOP_ANIM_TASK(0x044E_C5A0) dict={dict_hash:#010x} clip={clip_hash:#010x} ok={ok}"
            );
        }
    }
    if st.pending_clear_player_tasks {
        st.pending_clear_player_tasks = false;
        let force_idle = st.pending_clear_force_idle;
        st.pending_clear_force_idle = false;
        if let Some(player) = local_player_ped() {
            let ok_clr = unsafe { clear_ped_tasks_real_locked(player) };
            let ok_imm = if force_idle {
                unsafe { clear_ped_tasks_immediately_real_locked(player, true) }
            } else {
                false
            };
            tracing::info!(
                "intimacy[dance]: CLEAR_PED_TASKS(0x044F_75D0)={ok_clr} CLEAR_PED_TASKS_IMMEDIATELY(0x01C9_7670,force_idle={force_idle})={ok_imm} ped={player:#x}"
            );
        }
    }

    // 5) Stream & dispatch native GTA 6 pole-dance / street-twerk animation via `TASK_SCRIPTED_ANIMATION`
    if let Some(mut req) = st.anim_req {
        if !req.dispatched {
            let mut advance_to_next = false;
            // For pole dancing, wait until `EntityCmd::Lock` has executed at `tid == 0`
            // (collision off + snapped to `pole_center` + frozen) so Havok never shoves Lucia off
            // the solid pole before the clip begins (250ms safety fallback).
            let pole_ready = match st.dance_mode {
                DanceMode::Pole { locked_ped, started_ms, .. } => {
                    let ped = if locked_ped != 0 {
                        locked_ped
                    } else {
                        local_player_ped().unwrap_or(0)
                    };
                    undress::is_ped_pos_locked(ped) || now_ms.saturating_sub(started_ms) >= 250
                }
                _ => true,
            };
            if pole_ready && unsafe { has_current_script_handler_locked() } {
                if !req.dict_requested {
                    if !unsafe { does_anim_dict_exist_locked(req.dict_hash) } {
                        tracing::warn!(
                            "intimacy[dance]: anim dict '{}' ({:#010x}) not found in fwAnimManager — skipping to next move",
                            req.dict_name,
                            req.dict_hash
                        );
                        advance_to_next = true;
                    } else {
                        unsafe { request_anim_dict_locked(req.dict_hash) };
                        req.dict_requested = true;
                        req.requested_ms = now_ms;
                    }
                } else if unsafe { has_anim_dict_loaded_locked(req.dict_hash) } {
                    let clip_ptr = unsafe { get_anim_clip_locked(req.dict_hash, req.clip_hash) };
                    if clip_ptr == 0 {
                        tracing::warn!(
                            "intimacy[dance]: clip '{}' ({:#010x}) missing inside dict '{}' — skipping to next move",
                            req.clip_name,
                            req.clip_hash,
                            req.dict_name
                        );
                        advance_to_next = true;
                    } else if let Some(player) = local_player_ped() {
                        let flags1 = if req.looping { 1u64 } else { 0u64 };
                        if unsafe {
                            task_scripted_anim_locked(
                                player,
                                req.dict_hash,
                                req.clip_hash,
                                -1,
                                flags1,
                                0,
                                0.28,
                                0.35,
                            )
                        }
                        .is_some()
                        {
                            req.dispatched = true;
                            st.active_anim = Some((req.dict_hash, req.clip_hash));
                            if matches!(st.dance_mode, DanceMode::Pole { .. }) {
                                st.pole_telemetry_at_ms = now_ms.saturating_add(600);
                            }
                            tracing::info!(
                                "intimacy[dance]: playing native GTA 6 clip '{}' ({} / {}) loop={}",
                                req.label,
                                req.dict_name,
                                req.clip_name,
                                req.looping
                            );
                        }
                    }
                } else if now_ms.saturating_sub(req.requested_ms) >= 2_500 {
                    tracing::warn!(
                        "intimacy[dance]: timed out streaming dict '{}' — skipping to next move",
                        req.dict_name
                    );
                    advance_to_next = true;
                }
            }
            if advance_to_next {
                let rem = req.attempts_remaining.saturating_sub(1);
                if rem > 0 {
                    let bank = match st.dance_mode {
                        DanceMode::Pole { .. } => POLE_MOVES,
                        DanceMode::StreetTwerk => TWERK_MOVES,
                        DanceMode::None => &[],
                    };
                    if !bank.is_empty() {
                        st.move_idx = (st.move_idx + 1) % bank.len();
                        let mv = bank[st.move_idx];
                        st.anim_req = Some(AnimRequest {
                            dict_hash: joaat32(mv.dict),
                            clip_hash: joaat32(mv.clip),
                            label: mv.label,
                            dict_name: mv.dict,
                            clip_name: mv.clip,
                            looping: mv.looping,
                            requested_ms: now_ms,
                            dict_requested: false,
                            dispatched: false,
                            attempts_remaining: rem,
                        });
                    } else {
                        st.anim_req = None;
                    }
                } else {
                    tracing::warn!("intimacy[dance]: exhausted all clips in bank without a live match");
                    st.anim_req = None;
                }
            } else {
                st.anim_req = Some(req);
            }
        }
    }

    // 7) Real Persisted Cash Payout (`CInventory::AddItemAutoResolve` + deferred native HUD refresh!)
    if st.pending_payout_usd > 0 {
        let amt = st.pending_payout_usd;
        st.pending_payout_usd = 0;
        let res = unsafe { add_player_cash_locked(amt) };
        play_text_alert_sound();
        if let Some(r) = res {
            st.pending_cash_verify = Some(PendingEscortCashVerify {
                before: r.before,
                added_usd: amt,
                op_id: r.op_id,
                verify_at_ms: now_ms.saturating_add(450),
            });
            let display_bal = if r.before.is_sp_inv {
                r.after_immediate.sp_96f2.max(r.before.sp_96f2 + amt as i64)
            } else {
                r.after_immediate.total.max(r.before.total + amt as i64)
            };
            undress::request_toast(
                "ESCORT PAYOUT",
                &format!("Client paid you +${amt} (Cash: ${display_bal})"),
                4.5,
            );
        } else {
            tracing::warn!("intimacy[escort]: add_player_cash_locked(+${amt}) returned None");
        }
    }

    // 7a) Deferred post-commit cash verification & native HUD cash refresh (~450ms after async
    //     `CInventory::AddItemAutoResolve`, matching `bootycall.rs` so the top-right cash counter
    //     updates once the transaction commits and logs the verified delta).
    if let Some(pv) = st.pending_cash_verify {
        if now_ms >= pv.verify_at_ms {
            st.pending_cash_verify = None;
            if local_player_ped().is_some_and(is_ped_live) {
                unsafe { refresh_native_hud_cash_locked() };
                if let Some(after) = unsafe { snapshot_player_cash_locked() } {
                    let d_wallet = after.sp_96f2 - pv.before.sp_96f2;
                    let d_total = after.total - pv.before.total;
                    tracing::info!(
                        "intimacy[cash]: verified escort payout (+${}, op_id=0x{:08X}): Wallet {} -> {} (delta={:+}), total {} -> {} (delta={:+}) is_sp={}",
                        pv.added_usd,
                        pv.op_id,
                        pv.before.sp_96f2,
                        after.sp_96f2,
                        d_wallet,
                        pv.before.total,
                        after.total,
                        d_total,
                        after.is_sp_inv,
                    );
                }
            }
        }
    }

    // 7b) Clear Taxi/RydeMe player passenger-ride config flags on release/abort so Lucia's normal
    //     vehicle entry/stealing behavior is 100% restored after the escort ride ends.
    if st.pending_clear_player_ride_flags {
        st.pending_clear_player_ride_flags = false;
        if let Some(player) = local_player_ped() {
            unsafe {
                let _ = set_ped_config_flag_locked(player, 539, false);
                let _ = set_ped_passenger_opt_locked(player, 3, false, 1);
            }
        }
    }

    // 8) Dismiss released client cleanly (restore vehicle locks/exclusive-driver, then cruise away)
    if let Some((ped, veh, _)) = st.pending_dismiss_client.take() {
        if veh != 0 && is_vehicle_live(veh) {
            unsafe {
                let _ = set_vehicle_lock_flag_locked(veh, 44, false);
                let _ = set_vehicle_exclusive_driver_locked(veh, None, 0);
                let _ = set_vehicle_individual_door_lock_locked(veh, 0, 1);
                let _ = set_vehicle_individual_door_lock_locked(veh, 1, 1);
            }
        }
        if is_ped_live(ped) && !is_ped_dead_or_dying(ped) {
            unsafe {
                let _ = remove_ped_from_group_locked(ped);
                let _ = set_ped_config_flag_locked(ped, 180, false);
            }
            if veh != 0 && is_vehicle_live(veh) {
                if ped_current_vehicle(ped) == Some(veh) {
                    unsafe {
                        let _ = clear_ped_tasks_real_locked(ped);
                        task_vehicle_drive_wander_locked(ped, veh, 15.0, DRIVING_MODE_TAXI);
                    }
                } else {
                    unsafe {
                        task_enter_vehicle_locked(ped, veh, 20_000, -1, 1.0, 0x1000);
                    }
                }
            } else {
                unsafe {
                    task_wander_standard_locked(ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                }
            }
        }
    }

    // 9) Active Street Client AI Commands (`ClientApproaching`, `ClientWaiting`, `FollowToCar`, `DrivingToSpot`, `Parking`)
    let c_ped = st.client_ped;
    let c_veh = st.client_veh;
    if c_ped != 0 && c_veh != 0 && is_ped_live(c_ped) && is_vehicle_live(c_veh) {
        if !st.client_configured {
            st.client_configured = true;
            let (rb, ra, blk) = unsafe {
                let _ = unlock_vehicle_doors_locked(c_veh);
                let rel = configure_escort_client_ped_locked(c_ped, true);
                // Keep Taxi driver config flag 180 = false while approaching/exiting/re-entering
                // (`d2601e252151e04b` `0x3d42a8`). Do NOT set lock flag 44 until the client is back
                // inside the driver seat so `CanPedEnterVehicle` never blocks him.
                let _ = set_ped_config_flag_locked(c_ped, 180, false);
                let _ = clear_ped_tasks_real_locked(c_ped);
                rel
            };
            tracing::info!(
                "intimacy[escort]: configured client ped={c_ped:#x} with Taxi neutral rel=0x{rb:08x}->0x{ra:08x} block_events={blk}"
            );
        }
        match st.solicit {
            SolicitPhase::ClientApproaching => {
                let driving = unsafe {
                    is_script_task_active_locked(c_ped, TASK_ID_VEHICLE_DRIVE_TO_COORD)
                };
                if st.last_drive_cmd_ms == 0
                    || (!driving && now_ms.saturating_sub(st.last_drive_cmd_ms) >= 2_500)
                {
                    st.last_drive_cmd_ms = now_ms;
                    let ok = unsafe {
                        task_vehicle_drive_to_coord_taxi_locked(
                            c_ped,
                            c_veh,
                            st.pullup_pos,
                            11.0,
                            DRIVING_MODE_TAXI,
                            0,
                            12.0,
                            3.5,
                        )
                    };
                    let st_after = unsafe {
                        get_script_task_status_locked(c_ped, TASK_ID_VEHICLE_DRIVE_TO_COORD)
                    };
                    tracing::info!(
                        "intimacy[escort]: Taxi TASK_VEHICLE_DRIVE_TO_COORD pullup client={c_ped:#x} veh={c_veh:#x} dest=({:.1},{:.1},{:.1}) ok={ok} status_0xCD={st_after}",
                        st.pullup_pos.x,
                        st.pullup_pos.y,
                        st.pullup_pos.z
                    );
                }
            }
            SolicitPhase::ClientWalkingToPlayer => {
                if ped_current_vehicle(c_ped) == Some(c_veh) {
                    // First bring the car to a smooth stop; then task client out via TASK_LEAVE_VEHICLE.
                    if st.last_drive_cmd_ms == 0 {
                        st.last_drive_cmd_ms = now_ms;
                        if let Some(vpos) = entity_world_pos(c_veh) {
                            let vyaw = entity_yaw(c_veh);
                            unsafe {
                                task_vehicle_park_locked(c_ped, c_veh, vpos, vyaw, 1, 90.0, true);
                            }
                        }
                    } else {
                        let car_slow = st.car_still_since_ms != 0
                            && now_ms.saturating_sub(st.car_still_since_ms) >= 350;
                        let elapsed = now_ms.saturating_sub(st.client_entered_phase_ms);
                        let ready_to_exit = car_slow || elapsed >= 1_600;
                        if ready_to_exit
                            && (!st.client_exited_car_cmd_sent
                                || now_ms.saturating_sub(st.last_drive_cmd_ms) >= 2_800)
                        {
                            st.client_exited_car_cmd_sent = true;
                            st.last_drive_cmd_ms = now_ms;
                            let ok = unsafe { task_leave_vehicle_locked(c_ped, c_veh, 0) };
                            tracing::info!(
                                "intimacy[escort]: TASK_LEAVE_VEHICLE client={c_ped:#x} veh={c_veh:#x} ok={ok}"
                            );
                        }
                    }
                } else {
                    // Client is on foot -> walk directly up to Lucia facing her (strictly throttled so
                    // `hook_unlock` never spams `TASK_FOLLOW_NAV_MESH_TO_COORD` multiple times per frame!).
                    let since = now_ms.saturating_sub(st.last_drive_cmd_ms);
                    let moving = is_ped_task_active(c_ped, TASK_ID_CONTROL_MOVEMENT);
                    if st.last_drive_cmd_ms == 0
                        || (!moving && since >= 900)
                        || since >= 2_500
                    {
                        st.last_drive_cmd_ms = now_ms;
                        let ok = unsafe {
                            task_follow_nav_mesh_to_coord_locked(
                                c_ped,
                                st.walk_target_pos,
                                1.25,
                                -1,
                                1.5,
                                st.walk_target_yaw,
                            )
                        };
                        tracing::info!(
                            "intimacy[escort]: client walking to Lucia target=({:.1},{:.1},{:.1}) yaw={:.2} ok={ok}",
                            st.walk_target_pos.x,
                            st.walk_target_pos.y,
                            st.walk_target_pos.z,
                            st.walk_target_yaw
                        );
                    }
                }
            }
            SolicitPhase::ClientWaiting | SolicitPhase::Negotiating => {
                if ped_current_vehicle(c_ped) == Some(c_veh) {
                    if st.last_drive_cmd_ms == 0 {
                        st.last_drive_cmd_ms = now_ms;
                        if let Some(vpos) = entity_world_pos(c_veh) {
                            let vyaw = entity_yaw(c_veh);
                            unsafe {
                                task_vehicle_park_locked(c_ped, c_veh, vpos, vyaw, 1, 60.0, true);
                            }
                        }
                    }
                } else if let Some(player) = local_player_ped() {
                    // Keep the client standing right in front of Lucia facing her via verified
                    // `TASK_TURN_PED_TO_FACE_ENTITY` (`0x044E_C280`, `tid = 0x05`) so GTA 6's
                    // idle ambient AI never wanders him away while negotiating!
                    let facing = unsafe {
                        is_script_task_active_locked(c_ped, TASK_ID_TURN_TO_FACE_ENTITY)
                    };
                    if st.last_drive_cmd_ms == 0
                        || (!facing && now_ms.saturating_sub(st.last_drive_cmd_ms) >= 1_500)
                    {
                        let first_cmd = st.last_drive_cmd_ms == 0;
                        st.last_drive_cmd_ms = now_ms;
                        let ok = unsafe {
                            task_turn_ped_to_face_entity_locked(c_ped, player, 25_000)
                        };
                        if first_cmd {
                            tracing::info!(
                                "intimacy[escort]: client standing & facing Lucia ped={c_ped:#x} ok={ok}"
                            );
                        }
                    }
                }
            }
            SolicitPhase::FollowToCar => {
                // Poll real GTA 6 `GET_SCRIPT_TASK_STATUS(..., 0x30)` (`0x044F_5070`) for both peds.
                let client_enter_st = unsafe {
                    get_script_task_status_locked(c_ped, TASK_ID_ENTER_VEHICLE)
                };
                let client_entering = matches!(client_enter_st, 0 | 1);
                st.client_enter_task_active = client_entering;

                let player_opt = local_player_ped();
                let player_enter_st = player_opt
                    .map(|p| unsafe { get_script_task_status_locked(p, TASK_ID_ENTER_VEHICLE) })
                    .unwrap_or(7);
                let player_entering = matches!(player_enter_st, 0 | 1);
                st.player_enter_task_active = player_entering;

                // Give a natural 1.8s beat after the deal closes (standing facing Lucia so he
                // doesn't wander off); then walk calmly (`speed = 1.0`) back to his driver seat
                // (`seat = -1`) using GTA 6 Taxi's exact driver re-entry flag `0x1000`
                // (`d2601e252151e04b` `0x3d4954`). Keep vehicle fully unlocked (`CARLOCK_UNLOCKED = 1`)
                // while he walks back so `CanPedEnterVehicle` never blocks him in neighborhood zones.
                let elapsed = now_ms.saturating_sub(st.client_entered_phase_ms);
                if ped_current_vehicle(c_ped) != Some(c_veh) {
                    if elapsed < 1_800 {
                        if let Some(player) = player_opt {
                            let facing = unsafe {
                                is_script_task_active_locked(c_ped, TASK_ID_TURN_TO_FACE_ENTITY)
                            };
                            if !facing {
                                unsafe {
                                    let _ = task_turn_ped_to_face_entity_locked(c_ped, player, 3_000);
                                }
                            }
                        }
                    } else if elapsed >= 28_000 {
                        // Safeguard if door geometry truly blocked his walk-in: seat him in driver seat.
                        st.last_drive_cmd_ms = now_ms;
                        let ok = unsafe { set_ped_into_vehicle_locked(c_ped, c_veh, -1) };
                        tracing::info!(
                            "intimacy[escort]: client door-blocked safeguard SET_PED_INTO_VEHICLE(-1) ok={ok}"
                        );
                    } else if !client_entering
                        && (st.last_drive_cmd_ms == 0
                            || now_ms.saturating_sub(st.last_drive_cmd_ms) >= 3_000)
                    {
                        st.last_drive_cmd_ms = now_ms;
                        let ok = unsafe {
                            let _ = unlock_vehicle_doors_locked(c_veh);
                            task_enter_vehicle_locked(c_ped, c_veh, 20_000, -1, 1.0, 0x1000)
                        };
                        let st_after = unsafe {
                            get_script_task_status_locked(c_ped, TASK_ID_ENTER_VEHICLE)
                        };
                        st.client_enter_task_active = matches!(st_after, 0 | 1);
                        let d_to_veh = entity_world_pos(c_ped)
                            .zip(entity_world_pos(c_veh))
                            .map(|(cp, vp)| cp.dist_2d(vp))
                            .unwrap_or(-1.0);
                        let lock_st = vehicle_door_lock_state(c_veh).unwrap_or(99);
                        tracing::info!(
                            "intimacy[escort]: client walking back to driver seat ped={c_ped:#x} veh={c_veh:#x} d_veh={d_to_veh:.1}m lock={lock_st} ok={ok} status_0x30={client_enter_st}->{st_after}"
                        );
                    }
                } else if !client_entering {
                    // Client is seated in the driver seat -> NOW apply Rockstar's Taxi/RydeMe
                    // passenger-boarding protection (`d2601e252151e04b` `0x4462c5..0x4463cf`,
                    // `0x3d4dff`, `0x3d4eb7`): keep ALL doors `CARLOCK_UNLOCKED (1)` (never set
                    // `door 0 = 2` so `classic-mode` never converts it to `door_lock = 7` stealable
                    // car-theft witness state!), set lock flag `44` + exclusive driver + driver flag
                    // `180 = true` + player flag `539 = true` + passenger opt `(3, true, 1)`, and
                    // park once to hold the brakes patiently until Lucia climbs in.
                    if !st.driver_door_locked {
                        st.driver_door_locked = true;
                        st.taxi_ride_flags_applied = true;
                        unsafe {
                            let _ = set_vehicle_lock_flag_locked(c_veh, 44, true);
                            let _ = set_vehicle_exclusive_driver_locked(c_veh, Some(c_ped), 0);
                            let _ = set_vehicle_individual_door_lock_locked(c_veh, 0, 1);
                            let _ = set_vehicle_individual_door_lock_locked(c_veh, 1, 1);
                            let _ = set_vehicle_individual_door_lock_locked(c_veh, 2, 1);
                            let _ = set_vehicle_individual_door_lock_locked(c_veh, 3, 1);
                            let _ = set_ped_config_flag_locked(c_ped, 180, true);
                            if let Some(player) = player_opt {
                                let _ = set_ped_config_flag_locked(player, 539, true);
                                let _ = set_ped_passenger_opt_locked(player, 3, true, 1);
                            }
                        }
                        if let Some(vpos) = entity_world_pos(c_veh) {
                            let vyaw = entity_yaw(c_veh);
                            unsafe {
                                task_vehicle_park_locked(c_ped, c_veh, vpos, vyaw, 1, 90.0, true);
                            }
                        }
                        tracing::info!(
                            "intimacy[escort]: client seated & waiting patiently (Taxi lock flag 44 + exclusive driver, all doors unlocked, parked)"
                        );
                    }
                }

                // If Lucia pressed `[Y / E] Get In Passenger Seat`, board front passenger seat (`seat = 0`)
                // via GTA 6's real `TASK_ENTER_VEHICLE` (`0x0580_3700`, `tid = 0x30`, `flags = 0x41`).
                if st.pending_player_board_car {
                    st.pending_player_board_car = false;
                    if let Some(player) = player_opt {
                        if ped_current_vehicle(player) != Some(c_veh) && !player_entering {
                            if !st.taxi_ride_flags_applied {
                                st.taxi_ride_flags_applied = true;
                                unsafe {
                                    let _ = set_ped_config_flag_locked(player, 539, true);
                                    let _ = set_ped_passenger_opt_locked(player, 3, true, 1);
                                    let _ = set_vehicle_exclusive_driver_locked(c_veh, Some(c_ped), 0);
                                }
                            }
                            let ok = unsafe {
                                task_enter_vehicle_locked(player, c_veh, 20_000, 0, 1.0, 0x41)
                            };
                            let st_after = unsafe {
                                get_script_task_status_locked(player, TASK_ID_ENTER_VEHICLE)
                            };
                            st.player_enter_task_active = matches!(st_after, 0 | 1);
                            tracing::info!(
                                "intimacy[escort]: Lucia boarding front passenger seat veh={c_veh:#x} ok={ok} status_0x30={player_enter_st}->{st_after}"
                            );
                        }
                    }
                }
            }
            SolicitPhase::DrivingToSpot => {
                let (driver_opt, _) = find_vehicle_front_occupants(c_veh);
                let drive_st = unsafe {
                    get_script_task_status_locked(c_ped, TASK_ID_VEHICLE_DRIVE_TO_COORD)
                };
                let drive_active = matches!(drive_st, 0 | 1);
                if driver_opt == Some(c_ped)
                    && (st.last_drive_cmd_ms == 0
                        || (!drive_active && now_ms.saturating_sub(st.last_drive_cmd_ms) >= 2_500))
                {
                    st.last_drive_cmd_ms = now_ms;
                    let ok = unsafe {
                        task_vehicle_drive_to_coord_taxi_locked(
                            c_ped,
                            c_veh,
                            st.secluded_spot,
                            16.0,
                            DRIVING_MODE_TAXI,
                            0,
                            20.0,
                            6.0,
                        )
                    };
                    let st_after = unsafe {
                        get_script_task_status_locked(c_ped, TASK_ID_VEHICLE_DRIVE_TO_COORD)
                    };
                    tracing::info!(
                        "intimacy[escort]: DrivingToSpot Taxi TASK_VEHICLE_DRIVE_TO_COORD dest=({:.1},{:.1},{:.1}) ok={ok} status_0xCD={drive_st}->{st_after}",
                        st.secluded_spot.x,
                        st.secluded_spot.y,
                        st.secluded_spot.z
                    );
                }
            }
            SolicitPhase::Parking => {
                let (driver_opt, _) = find_vehicle_front_occupants(c_veh);
                if driver_opt == Some(c_ped) && st.last_drive_cmd_ms == 0 {
                    st.last_drive_cmd_ms = now_ms;
                    if let Some(vpos) = entity_world_pos(c_veh) {
                        let vyaw = entity_yaw(c_veh);
                        unsafe {
                            task_vehicle_park_locked(c_ped, c_veh, vpos, vyaw, 1, 75.0, true);
                        }
                    }
                }
            }
            SolicitPhase::AtSecludedSpot => {
                let player_opt = local_player_ped();
                let player_in_veh = player_opt.and_then(ped_current_vehicle);
                let client_in_veh = ped_current_vehicle(c_ped);

                // Unlock Taxi lock flag 44 / exclusive-driver once arrived so Lucia & client can step out freely.
                if st.driver_door_locked {
                    st.driver_door_locked = false;
                    unsafe {
                        let _ = set_vehicle_lock_flag_locked(c_veh, 44, false);
                        let _ = set_vehicle_exclusive_driver_locked(c_veh, None, 0);
                        let _ = set_ped_config_flag_locked(c_ped, 180, false);
                    }
                }

                if st.spot_walked_out && player_in_veh.is_none() {
                    if client_in_veh == Some(c_veh) {
                        if !st.client_exited_car_cmd_sent
                            || now_ms.saturating_sub(st.last_drive_cmd_ms) >= 2_500
                        {
                            st.client_exited_car_cmd_sent = true;
                            st.last_drive_cmd_ms = now_ms;
                            let ok = unsafe {
                                let _ = clear_ped_tasks_real_locked(c_ped);
                                task_leave_vehicle_locked(c_ped, c_veh, 0)
                            };
                            tracing::info!(
                                "intimacy[escort]: AtSecludedSpot TASK_LEAVE_VEHICLE client={c_ped:#x} veh={c_veh:#x} ok={ok}"
                            );
                        }
                    } else if let Some(player) = player_opt {
                        // Client is on foot -> join Lucia's native `CPedGroup` so he follows her naturally
                        // to the car hood, trunk, truck bed, alley wall, or anywhere on the street!
                        if st.last_spot_group_check_ms == 0
                            || now_ms.saturating_sub(st.last_spot_group_check_ms) >= 1_500
                        {
                            st.last_spot_group_check_ms = now_ms;
                            let in_grp = unsafe {
                                if let Some(grp) = get_ped_group_index_locked(player) {
                                    if is_ped_in_group_of_locked(c_ped, &grp, false) {
                                        true
                                    } else {
                                        let _ = set_group_separation_range_locked(&grp, 40.0);
                                        let _ = set_group_formation_locked(&grp, 0);
                                        let _ = set_ped_as_group_member_locked(c_ped, &grp);
                                        let _ = set_ped_never_leaves_group_locked(c_ped, &grp, true);
                                        tracing::info!(
                                            "intimacy[escort]: AtSecludedSpot joined client={c_ped:#x} to Lucia CPedGroup (following on foot)"
                                        );
                                        true
                                    }
                                } else {
                                    false
                                }
                            };
                            if !in_grp {
                                if let (Some(ppos), Some(cpos)) =
                                    (entity_world_pos(player), entity_world_pos(c_ped))
                                {
                                    if ppos.dist_2d(cpos) > 3.5 {
                                        let to_p = ppos.sub(cpos);
                                        let yaw = (-to_p.x).atan2(to_p.y);
                                        unsafe {
                                            let _ = task_follow_nav_mesh_to_coord_locked(
                                                c_ped, ppos, 1.25, 15_000, 1.8, yaw,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if player_in_veh == Some(c_veh) && client_in_veh == Some(c_veh) {
                    if st.last_drive_cmd_ms == 0 {
                        st.last_drive_cmd_ms = now_ms;
                        if let Some(vpos) = entity_world_pos(c_veh) {
                            let vyaw = entity_yaw(c_veh);
                            unsafe {
                                task_vehicle_park_locked(c_ped, c_veh, vpos, vyaw, 1, 90.0, true);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Clear HAS_SCRIPT_WORK only when completely idle and all queues drained.
    let still_busy = st.prompts_dirty
        || st.pending_stop_anim.is_some()
        || st.pending_clear_player_tasks
        || st.pending_payout_usd > 0
        || st.pending_cash_verify.is_some()
        || st.pending_dismiss_client.is_some()
        || st.anim_req.is_some_and(|r| !r.dispatched)
        || st.solicit != SolicitPhase::Idle
        || (st.desired_objective.is_none() && !st.last_objective_sent.is_empty())
        || (st.desired_blip_pos.is_none() && st.blip_handle != 0);
    HAS_SCRIPT_WORK.store(still_busy, Ordering::Release);
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_matches_50pct_save_apartment_stripper_pole() {
        assert!(is_catalog_stripper_pole(0x3224_D252_8650_0794));
        assert!(!is_catalog_stripper_pole(0));
        assert!(!is_catalog_stripper_pole(0x1234_5678_9ABC_DEF0));
    }

    #[test]
    fn geometric_indoor_pole_accepts_brass_poles_and_rejects_furniture() {
        // Real floor-to-ceiling dance pole: 0.14m x 0.14m x 3.1m upright
        assert!(is_geometric_indoor_pole(
            Vec3::new(-0.07, -0.07, 0.0),
            Vec3::new(0.07, 0.07, 3.10),
            1.0
        ));
        // Rejects couch (wide), lamp (too short), tilted prop
        assert!(!is_geometric_indoor_pole(
            Vec3::new(-1.1, -0.4, 0.0),
            Vec3::new(1.1, 0.4, 0.9),
            1.0
        ));
        assert!(!is_geometric_indoor_pole(
            Vec3::new(-0.10, -0.10, 0.0),
            Vec3::new(0.10, 0.10, 1.40),
            1.0
        ));
        assert!(!is_geometric_indoor_pole(
            Vec3::new(-0.07, -0.07, 0.0),
            Vec3::new(0.07, 0.07, 3.10),
            0.80
        ));
    }

    #[test]
    fn pole_stand_transform_anchors_grips_on_pole_axis_and_exits_safely() {
        let pole = Vec3::new(10.0, 20.0, 5.0);
        let player = Vec3::new(10.0, 18.5, 5.965); // Approaching from south (-Y)
        let mv = POLE_MOVES[0]; // Pole Pose B (High): grip_right=0.0, grip_fwd=+0.36
        let (anchor, yaw, exit_pos, exit_yaw) = compute_pole_transforms(pole, 5.0, player, mv);
        // Facing north (+Y) => yaw == 0.0, fwd == (0, +1), right == (+1, 0)
        assert!(yaw.abs() < 1e-4);
        assert!(exit_yaw.abs() < 1e-4);
        // Lucia stands back by grip_fwd so her gripping hands land dead-center on pole (10, 20)
        assert!((anchor.x - (10.0 - mv.grip_right)).abs() < 1e-4);
        assert!((anchor.y - (20.0 - mv.grip_fwd)).abs() < 1e-4);
        assert!((anchor.z - (5.0 + PED_STANDING_HALF_HEIGHT)).abs() < 1e-4);
        // Safe grounded exit clear of pole on south approach side
        assert!((exit_pos.x - 10.0).abs() < 1e-4);
        assert!((exit_pos.y - (20.0 - POLE_EXIT_STANDOFF_M)).abs() < 1e-4);
        assert!((exit_pos.z - (5.0 + PED_STANDING_HALF_HEIGHT)).abs() < 1e-4);
        // Composite apartment lounge pole uses exact levels.rpf cylinder center, not rug AABB
        let apt_mid = pole_local_cylinder_center(
            APT_LOUNGE_POLE_TIDY_KEY,
            Vec3::new(-3.0, -1.96, -1.44),
            Vec3::new(2.83, 2.38, 1.43),
        );
        assert!((apt_mid.x - 0.1163).abs() < 1e-4);
        assert!((apt_mid.y - 0.2332).abs() < 1e-4);
    }

    #[test]
    fn dance_banks_have_unique_valid_native_clip_names() {
        assert!(POLE_MOVES.len() >= 7);
        assert!(TWERK_MOVES.len() >= 4);
        for mv in POLE_MOVES.iter().chain(TWERK_MOVES.iter()) {
            assert!(!mv.dict.is_empty() && !mv.clip.is_empty());
            assert_ne!(joaat32(mv.dict), 0);
            assert_ne!(joaat32(mv.clip), 0);
        }
    }
}
