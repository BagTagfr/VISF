//! GTA 6 Paired Animation Framework & Mandy Sink Mission (`COM_KBOS_NEIGHB`) Scene Mod.
//!
//! Opt-in via Mod Settings -> "Intimacy" tab (`intimacy.enabled` in `mods.ini`) or `BBC_MOD_INTIMACY=1`.
//! Zero edits to `apps/larp`; every target RVA prologue is verified offline and checked at startup
//! before placing any detour (`3/3 hooks placed`).
//!
//! Controls while active (foreground game window only):
//! - `F7`: Accept Mandy during the `COM_KBOS_NEIGHB` post-sink bedroom window (replaces vanilla rejection)
//! - `F8`: Replay / dev trigger with nearby Mandy (or nearest live ped) without replaying the sink minigame
//! - `]` / `[` (or `PageUp` / `PageDown`): Next / Previous animation stage (0.35 s smooth cross-fade)
//! - `+` / `-`: Playback speed up / down (`0.4x`..`2.5x`)
//! - `F6`: Cycle scene camera (`Game` -> `Free Orbit` -> `Jason POV` -> `Mandy POV` -> `Cinematic Close-Up`)
//! - `I/J/K/L` + `O/P`: Orbit camera pitch/yaw/zoom
//! - `F9`: Cycle actor undress level (`Clothed` / `Top Off` / `Full Strip`)
//! - `Numpad 4/6/8/2/7/9`: Nudge active actor X/Y/Z alignment; `Numpad 0`: toggle actor 0/1; `Numpad 5`: reset offset
//! - `Numpad 1` / `Numpad 3`: Adjust Jason's erection angle down / up (`-35..+45 deg`)
//! - `F10` or `Backspace`: End scene cleanly, restore outfits & camera, hand mission back cleanly

mod audio;
mod bootycall;
mod camera;
mod escort;
mod face;
mod fappages;
mod furniture;
mod furniture_catalog;
mod gamepad;
mod keybinds;
mod mandy_sink;
mod math;
mod mouse;
mod native_ui;
mod pack;
mod pester;
mod phone;
mod prompt;
mod rva;
mod skeleton;
mod oral_addon;
mod undress;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_E, VK_F, VK_RETURN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::math::Vec3;
use crate::pack::{AnimPack, StripLevel};
use crate::rva::{
    BASE, ENTRY_AI_TASK_UPDATE, ENTRY_ANIM_DIR_UPDATE_MOTION, ENTRY_ANIM_SCENE_ENTITY_STAGE,
    ENTRY_ANIM_SCENE_EVENTS_STAGE, ENTRY_ANIM_SCENE_MGR_UPDATE, ENTRY_ANIM_SCENE_UPDATE_STAGE, ENTRY_AUD_SPEECH_PLAY,
    ENTRY_AUDIO_UNPAUSE, ENTRY_CAN_PED_BE_DELETED, ENTRY_COMPUTE_SPEECH_TIMER_ID, ENTRY_CONV_DIR_UPDATE,
    ENTRY_CR_EXPR_PROCESS_ALL,
    ENTRY_CR_SKELETON_POSE_UPDATE, ENTRY_CR_SKELETON_UPDATE, ENTRY_DESTROY_PED, ENTRY_DESTROY_VEHICLE,
    ENTRY_ENTITY_SET_POSITION, ENTRY_EVERY_FRAME_STREAM,
    ENTRY_NATIVE_GET_GAME_TIMER_SECS, ENTRY_NATIVE_SIMPLE_TIMER, ENTRY_PED_SET_MATRIX, ENTRY_PROPAGATE_FRAME,
    ENTRY_QUEUE_DESTROY_ENTITY,
    ENTRY_SCR_FIBER_DRAIN, ENTRY_SCR_UPDATE_ALL, ENTRY_SECMO_INIT_NODE_FLAGS, ENTRY_SECMO_SYNC_NODE_FLAGS,
    ENTRY_SMH_BUILD_SIM_DISPATCH, ENTRY_SMH_UPDATE_BBOX, ENTRY_STOP_LIVE_SPEECH,
    ENTRY_UI_DATAMODEL_PATH_CANONICALIZE, ENTRY_UI_DATAMODEL_PUSH_PROP, ENTRY_UI_EVENT_BUS_DISPATCH,
    ENTRY_UI_ITEM_CREATOR_COLL_CHANGED, ENTRY_UI_ITEM_CREATOR_FULL_REFRESH, ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH,
    ENTRY_UI_SCRIPT_EVENT_PUSH, ENTRY_UNLOCK,
    RIP_REL_EVERY_FRAME_STREAM, RVA_AI_TASK_UPDATE, RVA_ANIM_DIR_UPDATE_MOTION, RVA_ANIM_SCENE_ENTITY_STAGE,
    RVA_ANIM_SCENE_EVENTS_STAGE, RVA_ANIM_SCENE_MGR_UPDATE, RVA_ANIM_SCENE_UPDATE_STAGE, RVA_AUD_SPEECH_PLAY,
    RVA_AUDIO_UNPAUSE, RVA_CAN_PED_BE_DELETED, RVA_COMPUTE_SPEECH_TIMER_ID, RVA_CONV_DIR_UPDATE,
    RVA_CR_EXPR_PROCESS_ALL,
    RVA_CR_SKELETON_POSE_UPDATE, RVA_CR_SKELETON_UPDATE, RVA_DESTROY_PED, RVA_DESTROY_VEHICLE,
    RVA_ENTITY_SET_POSITION, RVA_EVERY_FRAME_STREAM,
    RVA_NATIVE_GET_FRAME_COUNT, RVA_NATIVE_GET_GAME_TIMER, RVA_NATIVE_GET_GAME_TIMER_SECS,
    RVA_NATIVE_GET_UNSCALED_TIMER, RVA_PED_SET_MATRIX, RVA_PROPAGATE_FRAME, RVA_QUEUE_DESTROY_ENTITY,
    RVA_SCR_FIBER_DRAIN, RVA_SCR_UPDATE_ALL,
    RVA_SECMO_INIT_NODE_FLAGS, RVA_SECMO_SYNC_NODE_FLAGS, RVA_SMH_BUILD_SIM_DISPATCH, RVA_SMH_UPDATE_BBOX,
    RVA_STOP_LIVE_SPEECH, RVA_UI_DATAMODEL_PATH_CANONICALIZE, RVA_UI_DATAMODEL_PUSH_PROP, RVA_UI_EVENT_BUS_DISPATCH,
    RVA_UI_ITEM_CREATOR_COLL_CHANGED, RVA_UI_ITEM_CREATOR_FULL_REFRESH, RVA_UI_OBJ_TEMPLATE_FULL_REFRESH,
    RVA_UI_SCRIPT_EVENT_PUSH, RVA_UNLOCK,
    entity_world_pos, entity_yaw, find_mandy_near, find_nearest_ped, is_mandy_ped, is_ped_live, local_player_ped,
    verify_all_entries,
};

static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static AUTO_UNDRESS: AtomicBool = AtomicBool::new(true);
static SCENE_TOASTS: AtomicBool = AtomicBool::new(true);
static PACKS: OnceLock<Mutex<Vec<AnimPack>>> = OnceLock::new();
static SELECTED_PACK: AtomicUsize = AtomicUsize::new(0);
static SELECTED_STAGE: AtomicUsize = AtomicUsize::new(0);
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_REFRESH_MS: AtomicU64 = AtomicU64::new(0);
static DIAG_FOLLOWUP_AT_MS: AtomicU64 = AtomicU64::new(0);
static POST_EXIT_DIAG_AT_MS: AtomicU64 = AtomicU64::new(0);
static POST_EXIT_PEDS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static LAST_PAD_BTN_MS: AtomicU64 = AtomicU64::new(0);
static LAST_KB_KEY_MS: AtomicU64 = AtomicU64::new(0);
/// Live last-used input device (`true` = Keyboard & Mouse, `false` = Controller) so GTA 6's native
/// `CUiPrompt::m_controls` switches seamlessly between KB+M keycap icons and controller button icons.
static ACTIVE_INPUT_KBM: AtomicBool = AtomicBool::new(true);
/// Keyboard Numpad nudge target: `0` = Actor 0 (Jason), `1` = Actor 1 (Mandy), `2` = Whole Scene (Both).
static NUDGE_MODE: AtomicU8 = AtomicU8::new(2);

fn scene_toast(title: &str, body: &str, duration_secs: f32) {
    if SCENE_TOASTS.load(Ordering::Relaxed) {
        undress::request_toast(title, body, duration_secs);
    }
}

fn apply_scene_nudge(dxyz_world: Vec3, dyaw: f32, reset: bool, immediate_move: bool) -> bool {
    let Some((new_anchor, new_yaw, off, yaw_off)) = skeleton::nudge_scene(dxyz_world, dyaw, reset) else {
        return false;
    };
    camera::update_anchor(new_anchor, new_yaw);
    if let Ok(mut s) = SESSION.lock() {
        if s.active {
            s.anchor = new_anchor;
            s.anchor_yaw = new_yaw;
        }
    }
    for i in 0..2 {
        if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(i) {
            if immediate_move {
                undress::request_move_actor(ped, pos, wyaw);
            } else {
                undress::update_locked_target(ped, pos, wyaw);
            }
        }
    }
    if reset {
        tracing::info!("intimacy: scene position reset to ({:.2}, {:.2}, {:.2}), yaw={:.2}", new_anchor.x, new_anchor.y, new_anchor.z, new_yaw);
    } else if immediate_move {
        tracing::info!(
            "intimacy: scene offset = ({:+.2}, {:+.2}, {:+.2}), yaw={:+.1}deg",
            off.x,
            off.y,
            off.z,
            yaw_off.to_degrees()
        );
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutfitChoice {
    Auto,
    /// Mandy wears her exact bikini (`0x662d_9bf7` + `0x191c_995c`); Jason strips completely (shirt + pants off).
    MandyBikini,
    /// Both actors strip completely nude.
    FullNude,
}

static SCENE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(crate) fn is_scene_active() -> bool {
    SCENE_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn is_kbm_input_active() -> bool {
    ACTIVE_INPUT_KBM.load(Ordering::Relaxed)
}

struct SceneSession {
    active: bool,
    from_mandy_sink: bool,
    bikini_mode: bool,
    player_is_actor1: bool,
    anchor_filter: Option<&'static str>,
    car_exit: Option<((Vec3, f32), (Vec3, f32))>,
    locked_vehicle: Option<usize>,
    actor0: usize,
    actor1: usize,
    anchor: Vec3,
    anchor_yaw: f32,
    pack_idx: usize,
    stage_idx: usize,
    speed: f32,
    strip_level: StripLevel,
}

static SESSION: Mutex<SceneSession> = Mutex::new(SceneSession {
    active: false,
    from_mandy_sink: false,
    bikini_mode: false,
    player_is_actor1: false,
    anchor_filter: None,
    car_exit: None,
    locked_vehicle: None,
    actor0: 0,
    actor1: 0,
    anchor: Vec3::ZERO,
    anchor_yaw: 0.0,
    pack_idx: 0,
    stage_idx: 0,
    speed: 1.0,
    strip_level: StripLevel::None,
});

/// Role-decoupled pairing for VISF scenes:
/// - **Jason + Female Partner:** `actor0 = Jason (mr1)`, `actor1 = Partner (fr1)`, `player_is_actor1 = false`.
/// - **Lucia + Male Partner:** `actor0 = Partner (mr1)`, `actor1 = Lucia (fr1)`, `player_is_actor1 = true`.
/// Keeping `actor0 = mr1` and `actor1 = fr1` preserves all 89 existing `.panim` clips, furniture/car/wall
/// anchors, Lucia's breast/butt physics + VICBBE body morphs + `lucia_01`/`lucia_02` VOFX moans, and
/// male erection posing on the male partner!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SceneRoles {
    actor0: usize,
    actor1: usize,
    player_is_actor1: bool,
}

#[inline]
fn resolve_scene_roles_for(player: usize, partner: usize, player_is_lucia: bool) -> SceneRoles {
    if player_is_lucia {
        SceneRoles { actor0: partner, actor1: player, player_is_actor1: true }
    } else {
        SceneRoles { actor0: player, actor1: partner, player_is_actor1: false }
    }
}

#[inline]
fn resolve_scene_roles(player: usize, partner: usize) -> SceneRoles {
    resolve_scene_roles_for(player, partner, rva::is_lucia_ped(player))
}

struct KeyLatch {
    prev: [bool; 256],
    cur: [bool; 256],
    wheel: i32,
}

impl KeyLatch {
    const fn new() -> Self {
        Self { prev: [false; 256], cur: [false; 256], wheel: 0 }
    }

    fn clear(&mut self) {
        self.prev = [false; 256];
        self.cur = [false; 256];
        self.wheel = 0;
    }

    /// Snapshots Win32 keyboard + mouse button state once per frame (mirroring `PadState::poll`),
    /// so multiple actions sharing a modifier or key read consistent, idempotent edges.
    fn poll_frame(&mut self, wheel_delta: i32) {
        self.prev = self.cur;
        self.wheel = wheel_delta;
        self.cur[0] = false;
        for vk in 1..=254usize {
            self.cur[vk] = unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
        }
        self.cur[255] = false;
    }

    #[inline]
    fn held(&self, vk: i32) -> bool {
        if vk <= 0 || vk > 254 {
            return false;
        }
        self.cur[vk as usize]
    }

    #[inline]
    fn prev_held(&self, vk: i32) -> bool {
        if vk <= 0 || vk > 254 {
            return false;
        }
        self.prev[vk as usize]
    }

    #[inline]
    fn pressed(&self, vk: i32) -> bool {
        if vk == keybinds::VK_WHEEL_UP {
            return self.wheel > 0;
        }
        if vk == keybinds::VK_WHEEL_DOWN {
            return self.wheel < 0;
        }
        self.held(vk) && !self.prev_held(vk)
    }

    /// Modifier-aware KB+M chord rising-edge check (exact mirror of `PadState::bind_pressed_ex`):
    /// - 2-input combo (`modifier != 0`): fires on rising edge when BOTH are held (or on wheel tick while modifier is held).
    /// - Singular key/mouse/wheel (`modifier == 0`): fires ONLY when no colliding modifier in `exclude_mods` is held.
    #[inline]
    fn chord_pressed_ex(&self, chord: keybinds::KeyChord, exclude_mods: &[i32]) -> bool {
        if chord.is_none() {
            return false;
        }
        if chord.is_wheel() {
            let fired = (chord.key == keybinds::VK_WHEEL_UP && self.wheel > 0)
                || (chord.key == keybinds::VK_WHEEL_DOWN && self.wheel < 0);
            if !fired {
                return false;
            }
            if chord.modifier != 0 {
                return self.held(chord.modifier);
            }
            return !exclude_mods.iter().any(|&m| m != 0 && self.held(m));
        }
        if chord.modifier != 0 {
            let now_both = self.held(chord.modifier) && self.held(chord.key);
            let prev_both = self.prev_held(chord.modifier) && self.prev_held(chord.key);
            now_both && !prev_both
        } else {
            let excluded = exclude_mods.iter().any(|&m| m != 0 && m != chord.key && self.held(m));
            !excluded && self.held(chord.key) && !self.prev_held(chord.key)
        }
    }

    #[inline]
    fn chord_held(&self, chord: keybinds::KeyChord) -> bool {
        if chord.is_none() || chord.is_wheel() {
            return false;
        }
        if chord.modifier != 0 {
            self.held(chord.modifier) && self.held(chord.key)
        } else {
            self.held(chord.key)
        }
    }

    #[inline]
    fn action_pressed_ex(&self, b: &keybinds::Bindings, a: keybinds::Action, exclude_mods: &[i32]) -> bool {
        let kp = b.get(a);
        self.chord_pressed_ex(kp.0, exclude_mods) || self.chord_pressed_ex(kp.1, exclude_mods)
    }

    #[inline]
    fn any_vk_held(&self, vks: &[i32]) -> bool {
        vks.iter().any(|&vk| vk != 0 && self.held(vk))
    }

    #[inline]
    fn prev_any_vk_held(&self, vks: &[i32]) -> bool {
        vks.iter().any(|&vk| vk != 0 && self.prev_held(vk))
    }

    #[inline]
    fn action_held(&self, b: &keybinds::Bindings, a: keybinds::Action) -> bool {
        let kp = b.get(a);
        self.chord_held(kp.0) || self.chord_held(kp.1)
    }

    /// True if any physical keyboard key, mouse button (`LMB..Mouse5`), or scroll wheel is active.
    fn any_keyboard_key_held(&self) -> bool {
        if self.wheel != 0 {
            return true;
        }
        const RANGES: &[(i32, i32)] = &[
            (0x01, 0x02), // LMB, RMB
            (0x04, 0x06), // MMB, Mouse4, Mouse5
            (0x08, 0x09), // Backspace, Tab
            (0x0D, 0x0D), // Enter
            (0x10, 0x12), // Shift, Ctrl, Alt
            (0x1B, 0x1B), // Esc
            (0x20, 0x2E), // Space, PageUp/Down, End, Home, Arrows, Ins, Del
            (0x30, 0x39), // 0..9
            (0x41, 0x5A), // A..Z
            (0x60, 0x6F), // Numpad
            (0x70, 0x87), // F1..F24
            (0xBA, 0xC0), // OEM ; = , - . / `
            (0xDB, 0xDF), // OEM [ \ ] '
        ];
        for &(lo, hi) in RANGES {
            for vk in lo..=hi {
                if self.held(vk) {
                    return true;
                }
            }
        }
        false
    }

    #[cfg(test)]
    fn from_test_state(prev_vks: &[i32], cur_vks: &[i32], wheel: i32) -> Self {
        let mut s = Self::new();
        for &vk in prev_vks {
            if (1..=254).contains(&vk) {
                s.prev[vk as usize] = true;
            }
        }
        for &vk in cur_vks {
            if (1..=254).contains(&vk) {
                s.cur[vk as usize] = true;
            }
        }
        s.wheel = wheel;
        s
    }
}

/// True ONLY when a physical keyboard key is actively driving the native `CUiPrompt` (and NOT during
/// or right after a controller button press/release, preventing bare `Y`/`X` release-frame lag from
/// ever taking the keyboard prompt fallback).
#[inline]
fn is_kb_prompt_active(
    now_ms: u64,
    pad_now: bool,
    pad_prev: bool,
    last_pad_ms: u64,
    kb_now: bool,
    last_kb_ms: u64,
) -> bool {
    if pad_now || pad_prev {
        return false;
    }
    if last_pad_ms != 0 && now_ms.saturating_sub(last_pad_ms) < 200 {
        return false;
    }
    kb_now || (last_kb_ms != 0 && now_ms.saturating_sub(last_kb_ms) <= 150)
}

/// Decides whether GTA 6's native `CUiPrompt` trigger for a crib slot (`0` = Spend Time, `1` = Send Home)
/// should be accepted on this frame:
/// - On keyboard (`kb_active`), allow native default `[F]`/`[Space]` only when that slot has no custom KB key.
/// - On controller with a 2-button combo (`pad_bind.modifier != 0`), allow native `CUiPrompt` ONLY when
///   `slot_pad_matched` is true (so `CUiPrompt::m_controls` holds BOTH controls and `eval_slot_down` requires
///   both simultaneously). When the modifier was stripped to keep both prompts in disjoint `CPromptSystem`
///   buckets (`slot_pad_matched == false`), return `false` so bare `Y`/`X` NEVER fires and XInput handles the combo.
/// - On controller with a singular bind (`PadBind::NONE` default or custom singular button like `Y`/`X`),
///   keep it 100% enabled unless a colliding combo modifier from the other crib prompt is currently held
///   (or was held on the previous frame), preventing any double-trigger or 1-frame release-lag leak.
#[inline]
fn should_allow_native_crib_slot(
    kb_active: bool,
    kb_custom: bool,
    pad_bind: keybinds::PadBind,
    default_pad_btn: u32,
    slot_pad_matched: bool,
    crib_mods: u32,
    pad: &gamepad::PadState,
    crib_kb_mods: &[i32],
    keys: &KeyLatch,
) -> bool {
    if kb_active {
        if kb_custom {
            return false;
        }
        return !(keys.any_vk_held(crib_kb_mods) || keys.prev_any_vk_held(crib_kb_mods));
    }
    if pad_bind.modifier != 0 {
        return slot_pad_matched;
    }
    let matched = pad_bind == keybinds::PadBind::NONE || slot_pad_matched;
    if !matched {
        return false;
    }
    let eff_btn = if pad_bind == keybinds::PadBind::NONE { default_pad_btn } else { pad_bind.button };
    let colliding_mods = crib_mods & !eff_btn;
    !(pad.any_held(colliding_mods) || pad.prev_any_held(colliding_mods))
}

static KEYS: Mutex<KeyLatch> = Mutex::new(KeyLatch::new());
static PAD: Mutex<gamepad::PadState> = Mutex::new(gamepad::PadState::new());

pub(crate) fn now_ms() -> u64 {
    START_INSTANT.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn game_is_foreground() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid == GetCurrentProcessId()
    }
}

fn packs() -> &'static Mutex<Vec<AnimPack>> {
    PACKS.get_or_init(|| Mutex::new(pack::load_all_packs()))
}

/// Returns true if `pack` belongs to the active anchor filter.
/// - `Some("bed" | "couch" | "chair" | "table")`: strictly matches `pack.anchor_type`.
/// - `None` (free-standing `Spend Time With <Name>` / `F7` / `F8`): matches general/bed packs (`"bed"` or empty)
///   so furniture-specific couch/chair/table poses never play on an empty floor.
#[inline]
fn pack_matches_anchor(pack: &AnimPack, anchor_filter: Option<&str>) -> bool {
    match anchor_filter {
        Some(want) => pack.anchor_type.eq_ignore_ascii_case(want),
        None => pack.anchor_type.is_empty() || pack.anchor_type.eq_ignore_ascii_case("bed"),
    }
}

static PACK_MANUALLY_SELECTED: AtomicBool = AtomicBool::new(false);

fn select_matching_pack_index(
    packs: &[AnimPack],
    preferred: usize,
    anchor_filter: Option<&str>,
    prefer_lucia: bool,
    manual_pack: bool,
) -> Option<usize> {
    if manual_pack
        && packs
            .get(preferred)
            .is_some_and(|p| pack_matches_anchor(p, anchor_filter))
    {
        return Some(preferred);
    }
    if prefer_lucia {
        if let Some(idx) = packs
            .iter()
            .position(|p| pack_matches_anchor(p, anchor_filter) && p.id.starts_with("lucia_"))
        {
            return Some(idx);
        }
    }
    if packs
        .get(preferred)
        .is_some_and(|p| pack_matches_anchor(p, anchor_filter))
    {
        return Some(preferred);
    }
    packs.iter().position(|p| pack_matches_anchor(p, anchor_filter))
}

/// Pure helper advancing `delta` (`+1` or `-1`) across ALL packs matching `anchor_filter`,
/// seamlessly stepping into the next/previous matching pack when crossing stage boundaries.
/// Returns `(new_pack_idx, new_stage_idx, pack_pos_1based, matching_pack_total)`.
fn step_stage_across_packs(
    packs: &[AnimPack],
    cur_pack: usize,
    cur_stage: usize,
    anchor_filter: Option<&str>,
    delta: isize,
) -> Option<(usize, usize, usize, usize)> {
    let matching: Vec<usize> = packs
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (pack_matches_anchor(p, anchor_filter) && !p.stages.is_empty()).then_some(i))
        .collect();
    if matching.is_empty() {
        return None;
    }
    let mpos = matching.iter().position(|&i| i == cur_pack).unwrap_or(0);
    let actual_pack = matching[mpos];
    let n = packs[actual_pack].stages.len();
    let raw = cur_stage as isize + delta;
    if raw >= 0 && (raw as usize) < n {
        return Some((actual_pack, raw as usize, mpos + 1, matching.len()));
    }
    if matching.len() == 1 {
        let wrapped = raw.rem_euclid(n as isize) as usize;
        return Some((actual_pack, wrapped, 1, 1));
    }
    if raw >= n as isize {
        let next_mpos = (mpos + 1) % matching.len();
        let next_pack = matching[next_mpos];
        Some((next_pack, 0, next_mpos + 1, matching.len()))
    } else {
        let prev_mpos = (mpos + matching.len() - 1) % matching.len();
        let prev_pack = matching[prev_mpos];
        let last_stage = packs[prev_pack].stages.len().saturating_sub(1);
        Some((prev_pack, last_stage, prev_mpos + 1, matching.len()))
    }
}

fn start_scene(
    actor0: usize,
    actor1: usize,
    player_is_actor1: bool,
    anchor: Vec3,
    anchor_yaw: f32,
    from_mandy_sink: bool,
    outfit_choice: OutfitChoice,
    anchor_filter: Option<&'static str>,
    car_exit: Option<((Vec3, f32), (Vec3, f32))>,
    lock_veh: Option<usize>,
) -> bool {
    let preferred_pack = SELECTED_PACK.load(Ordering::Relaxed);
    let manual_pack = PACK_MANUALLY_SELECTED.load(Ordering::Relaxed);
    let (
        pack_idx,
        pack_name,
        stage_id,
        stage_label,
        stage_total,
        fps,
        fc,
        looping,
        speed,
        strip,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        clips,
    ) = {
        let Ok(guard) = packs().lock() else { return false };
        let Some(resolved_idx) =
            select_matching_pack_index(&guard, preferred_pack, anchor_filter, player_is_actor1, manual_pack)
        else {
            let hint = pack::expected_packs_dir_hint();
            if let Some(want) = anchor_filter {
                tracing::error!(
                    "intimacy: cannot start '{want}' furniture scene — 0 matching .panim packs loaded! Expected packs in '{}'",
                    hint.display()
                );
                native_ui::dismiss_kitchen_choice_modal();
                undress::request_toast(
                    "VISF - MISSING PACK",
                    &format!("No '{want}' furniture animation pack found in mods\\intimacy\\packs\\!"),
                    6.0,
                );
            } else {
                tracing::error!(
                    "intimacy: cannot start scene — 0 .panim animation packs loaded! Expected packs in '{}'",
                    hint.display()
                );
                native_ui::dismiss_kitchen_choice_modal();
                mandy_sink::release_modal_pause_token();
                undress::request_toast(
                    "VISF - MISSING PACKS",
                    "Animation packs not found! Extract mods\\intimacy\\packs\\ into your LARP folder or reinstall via BBC Mod Manager.",
                    8.0,
                );
            }
            return false;
        };
        let p = &guard[resolved_idx];
        let stage = &p.stages[0];
        (
            resolved_idx,
            p.name.clone(),
            stage.id.clone(),
            stage.label.clone(),
            p.stages.len(),
            stage.clip.fps,
            stage.clip.frame_count,
            stage.clip.looping,
            stage.default_speed,
            stage.strip,
            stage.penis_bend_deg,
            stage.oral_mouth_open,
            stage.oral_role,
            stage.clip.actors.clone(),
        )
    };
    SELECTED_PACK.store(pack_idx, Ordering::Relaxed);

    // Capture pre-teleport positions & headings BEFORE binding the skeleton so Pipework returns
    // Mandy to her counter mark and free-standing scenes restore mutually separated exit positions.
    let jason_pre_pos = entity_world_pos(actor0).unwrap_or(anchor);
    let jason_pre_yaw = entity_yaw(actor0);
    let mandy_pre_pos = entity_world_pos(actor1).unwrap_or(anchor);
    let mandy_pre_yaw = entity_yaw(actor1);

    if !skeleton::set_stage(
        anchor,
        anchor_yaw,
        [actor0, actor1],
        fps,
        fc,
        looping,
        &clips,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        false,
    ) {
        tracing::warn!("intimacy: failed to bind skeletons for actor0={actor0:#x}, actor1={actor1:#x}");
        return false;
    }

    // Only hide nearby handheld mission props (Mandy's cigar box) during the Pipework sink scene —
    // NEVER hide crib furniture props (beds, couches, chairs, tables, counters) during free-roam scenes!
    if from_mandy_sink {
        undress::request_hide_nearby_props(mandy_pre_pos, anchor);
    }

    // Lock both actors cleanly on the script thread: clear stale AI tasks (on free-roam scenes),
    // disable capsule collision, teleport both peds to their exact shared anchor transform, and freeze solid.
    // Record grounded, mutually separated exit spots (`car_exit`) so `stop_scene` steps both peds cleanly
    // clear of walls, furniture, and vehicles BEFORE re-enabling collision.
    let (_, pos0, yaw0) = skeleton::actor_world_transform(0).unwrap_or((actor0, anchor, anchor_yaw));
    let (_, pos1, yaw1) = skeleton::actor_world_transform(1).unwrap_or((actor1, anchor, anchor_yaw));
    let (restore_a0, restore_a1) = if let Some((e0, e1)) = car_exit {
        // `car_exit` is ordered `(player_exit, companion_exit)`; keep each actor paired with its own exit spot!
        if player_is_actor1 { (Some(e1), Some(e0)) } else { (Some(e0), Some(e1)) }
    } else if from_mandy_sink {
        (None, Some((mandy_pre_pos, mandy_pre_yaw)))
    } else {
        // Free-standing scene: step actors at least 0.90 m apart on exit so ped capsules never overlap.
        let sep_a1 = if jason_pre_pos.dist_2d(mandy_pre_pos) >= 0.85 {
            (mandy_pre_pos, mandy_pre_yaw)
        } else {
            let (sy, cy) = jason_pre_yaw.sin_cos();
            let right = Vec3::new(cy, sy, 0.0);
            (jason_pre_pos.add(right.scale(0.95)), jason_pre_yaw)
        };
        (Some((jason_pre_pos, jason_pre_yaw)), Some(sep_a1))
    };
    undress::request_lock_actors(
        actor0,
        pos0,
        yaw0,
        actor1,
        pos1,
        yaw1,
        restore_a0,
        restore_a1,
        !from_mandy_sink,
    );
    if let Some(veh) = lock_veh {
        undress::request_lock_vehicle(veh);
    }

    let companion_name = bootycall::active_companion_name();
    if player_is_actor1 {
        let male_pov = format!("{companion_name} POV");
        camera::set_pov_labels(&male_pov, "Lucia POV");
    } else {
        let fem_pov = if is_mandy_ped(actor1) {
            "Mandy POV".to_string()
        } else {
            format!("{companion_name} POV")
        };
        camera::set_pov_labels("Jason POV", &fem_pov);
    }
    camera::set_scene(true, anchor, anchor_yaw, actor0, actor1);
    native_ui::dismiss_kitchen_choice_modal();
    if from_mandy_sink {
        mandy_sink::set_mission_paused(true);
        mandy_sink::set_suppress_reject(true);
    } else if bootycall::active_companion_ped().is_some_and(|p| p == actor0 || p == actor1) {
        bootycall::on_scene_started();
    }

    let (bikini_mode, applied_strip) = match outfit_choice {
        OutfitChoice::MandyBikini => {
            if player_is_actor1 {
                // Lucia + Male Partner ("Have Sex (Keep Outfits)"): keep Lucia's outfit intact and strip
                // male partner's bottoms/underwear only so his shirt/jacket stays on while exposing genitals.
                undress::request_strip(actor0, StripLevel::BottomsOnly, false);
                undress::request_strip(actor1, StripLevel::Bikini, true);
            } else {
                undress::request_strip(actor0, StripLevel::Full, false);
                undress::request_strip(actor1, StripLevel::Bikini, true);
            }
            (true, StripLevel::Bikini)
        }
        OutfitChoice::FullNude => {
            undress::request_strip(actor0, StripLevel::Full, false);
            undress::request_strip(actor1, StripLevel::Full, true);
            (false, StripLevel::Full)
        }
        OutfitChoice::Auto => {
            let lvl = if AUTO_UNDRESS.load(Ordering::Relaxed) { strip } else { StripLevel::None };
            if lvl != StripLevel::None {
                undress::request_strip(actor0, lvl, false);
                undress::request_strip(actor1, lvl, true);
            }
            (false, lvl)
        }
    };

    SELECTED_STAGE.store(0, Ordering::Relaxed);
    SCENE_ACTIVE.store(true, Ordering::Release);
    if let Ok(mut s) = SESSION.lock() {
        *s = SceneSession {
            active: true,
            from_mandy_sink,
            bikini_mode,
            player_is_actor1,
            anchor_filter,
            car_exit,
            locked_vehicle: lock_veh,
            actor0,
            actor1,
            anchor,
            anchor_yaw,
            pack_idx,
            stage_idx: 0,
            speed,
            strip_level: applied_strip,
        };
    }

    let now = now_ms();
    audio::start_scene_audio(actor0, actor1, &stage_id, &stage_label, oral_mouth_open, oral_role, speed, now);
    face::start_scene(&stage_id, &stage_label, oral_mouth_open, oral_role, speed, now);
    DIAG_FOLLOWUP_AT_MS.store(now + 4500, Ordering::Relaxed);
    let outfit_tag = if bikini_mode {
        " [Bikini]"
    } else if applied_strip == StripLevel::Full {
        " [Nude]"
    } else {
        ""
    };
    let anchor_tag = match anchor_filter {
        Some("bed") => "[Bed] ",
        Some("couch") => "[Couch] ",
        Some("chair") => "[Chair] ",
        Some("table") => "[Table] ",
        Some("wall") => "[Wall] ",
        Some("car_front") => "[Front Seat] ",
        Some("car_rear") => "[Backseat] ",
        _ => "",
    };
    let (pack_pos, pack_total) = packs()
        .lock()
        .ok()
        .map(|guard| {
            let matching: Vec<usize> = guard
                .iter()
                .enumerate()
                .filter_map(|(i, p)| (pack_matches_anchor(p, anchor_filter) && !p.stages.is_empty()).then_some(i))
                .collect();
            let pos = matching.iter().position(|&i| i == pack_idx).map_or(1, |idx| idx + 1);
            (pos, matching.len().max(1))
        })
        .unwrap_or((1, 1));
    let pack_tag = if pack_total > 1 {
        format!("Pack {pack_pos}/{pack_total} | ")
    } else {
        String::new()
    };
    scene_toast(
        "INTIMACY",
        &format!("{anchor_tag}{pack_tag}{stage_label}{outfit_tag} [1/{stage_total}] | LB+D-Pad: stage/pack | RB+Stick: move | LB+B: exit"),
        6.0,
    );
    tracing::info!(
        "intimacy: scene STARTED — pack='{pack_name}', stage='{stage_label}', outfit={outfit_choice:?}, anchor=({:.2}, {:.2}, {:.2}), yaw={:.2}, is_mandy={}, from_mandy_sink={from_mandy_sink}",
        anchor.x,
        anchor.y,
        anchor.z,
        anchor_yaw,
        is_mandy_ped(actor1),
    );
    skeleton::log_diagnostics("start");
    undress::log_worn_summary("start actor0", actor0);
    undress::log_worn_summary("start actor1", actor1);
    true
}

fn switch_pack() {
    let (
        actor0,
        actor1,
        player_is_actor1,
        anchor,
        anchor_yaw,
        from_mandy_sink,
        bikini_mode,
        anchor_filter,
        car_exit,
        locked_vehicle,
        cur_pack,
    ) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (
            s.actor0,
            s.actor1,
            s.player_is_actor1,
            s.anchor,
            s.anchor_yaw,
            s.from_mandy_sink,
            s.bikini_mode,
            s.anchor_filter,
            s.car_exit,
            s.locked_vehicle,
            s.pack_idx,
        )
    };
    let next = {
        let Ok(guard) = packs().lock() else { return };
        let matching: Vec<usize> = guard
            .iter()
            .enumerate()
            .filter_map(|(i, p)| pack_matches_anchor(p, anchor_filter).then_some(i))
            .collect();
        if matching.len() <= 1 {
            return;
        }
        let pos = matching.iter().position(|&i| i == cur_pack).unwrap_or(0);
        matching[(pos + 1) % matching.len()]
    };
    PACK_MANUALLY_SELECTED.store(true, Ordering::Relaxed);
    SELECTED_PACK.store(next, Ordering::Relaxed);
    let (live_anchor, live_yaw) = skeleton::current_scene_anchor().unwrap_or((anchor, anchor_yaw));
    let choice = if bikini_mode { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
    start_scene(
        actor0,
        actor1,
        player_is_actor1,
        live_anchor,
        live_yaw,
        from_mandy_sink,
        choice,
        anchor_filter,
        car_exit,
        locked_vehicle,
    );
}

fn switch_stage(delta: isize) {
    let (actor0, actor1, anchor, anchor_yaw, pack_idx, cur_stage, cur_strip, bikini_mode, anchor_filter) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (
            s.actor0,
            s.actor1,
            s.anchor,
            s.anchor_yaw,
            s.pack_idx,
            s.stage_idx,
            s.strip_level,
            s.bikini_mode,
            s.anchor_filter,
        )
    };

    let (
        new_pack_idx,
        pack_pos,
        pack_total,
        pack_name,
        new_idx,
        stage_total,
        stage_id,
        label,
        fps,
        fc,
        looping,
        speed,
        strip,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        clips,
    ) = {
        let Ok(guard) = packs().lock() else { return };
        let Some((next_pack, next_stage, p_pos, p_total)) =
            step_stage_across_packs(&guard, pack_idx, cur_stage, anchor_filter, delta)
        else {
            return;
        };
        let p = &guard[next_pack];
        let st = &p.stages[next_stage];
        (
            next_pack,
            p_pos,
            p_total,
            p.name.clone(),
            next_stage,
            p.stages.len(),
            st.id.clone(),
            st.label.clone(),
            st.clip.fps,
            st.clip.frame_count,
            st.clip.looping,
            st.default_speed,
            st.strip,
            st.penis_bend_deg,
            st.oral_mouth_open,
            st.oral_role,
            st.clip.actors.clone(),
        )
    };

    if skeleton::set_stage(
        anchor,
        anchor_yaw,
        [actor0, actor1],
        fps,
        fc,
        looping,
        &clips,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        true,
    ) {
        let crossed_pack = new_pack_idx != pack_idx;
        if crossed_pack {
            SELECTED_PACK.store(new_pack_idx, Ordering::Relaxed);
        }
        SELECTED_STAGE.store(new_idx, Ordering::Relaxed);
        if let Some((ped0, pos0, yaw0)) = skeleton::actor_world_transform(0) {
            undress::update_locked_target(ped0, pos0, yaw0);
        }
        if let Some((ped1, pos1, yaw1)) = skeleton::actor_world_transform(1) {
            undress::update_locked_target(ped1, pos1, yaw1);
        }
        // Never downgrade from Full Nude to Top when seamlessly flowing into another pack's Stage 0.
        let effective_strip = if cur_strip == StripLevel::Full { StripLevel::Full } else { strip };
        if !bikini_mode
            && AUTO_UNDRESS.load(Ordering::Relaxed)
            && effective_strip != StripLevel::None
            && effective_strip != cur_strip
        {
            undress::request_strip(actor0, effective_strip, false);
            undress::request_strip(actor1, effective_strip, true);
        }
        if let Ok(mut s) = SESSION.lock() {
            s.pack_idx = new_pack_idx;
            s.stage_idx = new_idx;
            s.speed = speed;
            if !bikini_mode && AUTO_UNDRESS.load(Ordering::Relaxed) && effective_strip != StripLevel::None {
                s.strip_level = effective_strip;
            }
        }
        let toast_body = if crossed_pack && pack_total > 1 {
            format!("{pack_name} (Pack {pack_pos}/{pack_total}) — {label} [{}/{stage_total}]", new_idx + 1)
        } else if pack_total > 1 {
            format!("{label} [{}/{stage_total}] (Pack {pack_pos}/{pack_total})", new_idx + 1)
        } else {
            format!("{label} [{}/{stage_total}]", new_idx + 1)
        };
        scene_toast("INTIMACY", &toast_body, if crossed_pack { 4.5 } else { 3.5 });
        let now = now_ms();
        audio::update_stage(&stage_id, &label, oral_mouth_open, oral_role, speed, now);
        face::update_stage(&stage_id, &label, oral_mouth_open, oral_role, speed, now);
        if crossed_pack {
            tracing::info!(
                "intimacy: seamlessly advanced to pack #{new_pack_idx} '{pack_name}' ({pack_pos}/{pack_total}) stage #{new_idx} '{label}' (speed={speed:.2}x, mouth_open={oral_mouth_open:.2}, oral_role={oral_role:?})"
            );
        } else {
            tracing::info!(
                "intimacy: switched to stage #{new_idx} '{label}' (speed={speed:.2}x, mouth_open={oral_mouth_open:.2}, oral_role={oral_role:?})"
            );
        }
    }
}

fn stop_scene(reason: &str) {
    SCENE_ACTIVE.store(false, Ordering::Release);
    let (was_active, was_from_mandy_sink, a0, a1) = {
        let Ok(mut s) = SESSION.lock() else { return };
        let a = s.active;
        let ms = s.from_mandy_sink;
        let p0 = s.actor0;
        let p1 = s.actor1;
        s.active = false;
        s.from_mandy_sink = false;
        s.bikini_mode = false;
        s.anchor_filter = None;
        s.car_exit = None;
        s.locked_vehicle = None;
        (a, ms, p0, p1)
    };
    if !was_active {
        return;
    }
    skeleton::clear();
    face::clear();
    audio::request_stop_scene_audio();
    camera::set_scene(false, Vec3::ZERO, 0.0, 0, 0);
    // Queue clothing restoration BEFORE unlocking so `request_unlock_all` sees pending restore
    // batches and holds `EntityCmd::Unlock` until clothes re-apply (~220 ms), preventing
    // `CEventShockingSeenNaked` flee triggers on companion peds right after scene exit.
    undress::request_restore_all();
    undress::request_unlock_all();
    undress::request_restore_hidden_props();
    let now = now_ms();
    POST_EXIT_PEDS[0].store(a0, Ordering::Release);
    POST_EXIT_PEDS[1].store(a1, Ordering::Release);
    POST_EXIT_DIAG_AT_MS.store(now.saturating_add(1500), Ordering::Release);
    if was_from_mandy_sink {
        undress::arm_post_resume_warp_watch(a1, 3500);
        mandy_sink::mark_completed_mission_scene(now);
    }
    mandy_sink::release_modal_pause_token();
    mandy_sink::set_suppress_reject(false);
    mandy_sink::set_mission_paused(false);
    bootycall::on_scene_stopped(reason == "user exit");
    escort::on_scene_stopped(reason == "user exit");
    scene_toast("INTIMACY", "Scene ended - outfits & controls restored", 3.0);
    tracing::info!("intimacy: scene STOPPED ({reason}); outfits & camera restored");
}

/// Launches VISF's native scene for Lucia's Street Escort loop once the male client has parked at a
/// secluded spot — supports inside-car (`CarFront`, `CarRear`), pickup `TruckBed`, exterior parked
/// car (`CarHood`, `CarTrunk`, `CarSide`), alley/building `Wall`, indoor furniture, OR open public
/// street (`target == None`, `WorldProbe`-adjusted at Lucia's standing position).
pub(crate) fn start_escort_scene(
    client_ped: usize,
    client_veh: usize,
    naked: bool,
    target: Option<furniture::FurnitureTarget>,
) -> bool {
    let Some(player) = local_player_ped() else {
        return false;
    };
    if !is_ped_live(client_ped) {
        return false;
    }
    let Some(ppos) = entity_world_pos(player) else {
        return false;
    };
    let outfit = if naked {
        OutfitChoice::FullNude
    } else {
        OutfitChoice::MandyBikini
    };
    let roles = resolve_scene_roles(player, client_ped);
    let (anchor, yaw, anchor_filter, exit_spots, lock_veh, kind_label) = if let Some(ft) = target {
        let veh = if ft.kind.is_car() && ft.entity != 0 && rva::is_vehicle_live(ft.entity) {
            Some(ft.entity)
        } else if ft.kind.is_car() && client_veh != 0 && rva::is_vehicle_live(client_veh) {
            Some(client_veh)
        } else {
            None
        };
        tracing::info!(
            "intimacy[escort]: launching {:?} scene (client={client_ped:#x}, veh={:?}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, floor_z={:.2}, surf_z={:.2}, naked={naked})",
            ft.kind,
            veh,
            ft.anchor_pos.x,
            ft.anchor_pos.y,
            ft.anchor_pos.z,
            ft.anchor_yaw,
            ft.floor_z,
            ft.surface_z,
        );
        (
            ft.anchor_pos,
            ft.anchor_yaw,
            Some(ft.kind.anchor_type()),
            ft.exit_spots,
            veh,
            ft.kind.prompt_noun(),
        )
    } else {
        let y = entity_yaw(player);
        let adj = rva::adjust_anchor_for_boundaries(ppos, y);
        tracing::info!(
            "intimacy[escort]: launching public/street scene (client={client_ped:#x}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, naked={naked})",
            adj.x,
            adj.y,
            adj.z,
            y,
        );
        (adj, y, None, None, None, "Public")
    };
    let ok = start_scene(
        roles.actor0,
        roles.actor1,
        roles.player_is_actor1,
        anchor,
        yaw,
        false,
        outfit,
        anchor_filter,
        exit_spots,
        lock_veh,
    );
    if !ok {
        tracing::warn!("intimacy[escort]: start_scene returned false for kind={kind_label}");
    }
    ok
}

/// Runs once per frame from the `PropagateFrame` camera tick.
fn tick_frame() {
    let now = now_ms();
    let prev = LAST_TICK_MS.swap(now, Ordering::Relaxed);
    let dt = if prev == 0 { 0.016 } else { ((now.saturating_sub(prev)) as f32 / 1000.0).clamp(0.001, 0.1) };

    if !ENABLED.load(Ordering::Relaxed) {
        stop_scene("mod disabled");
        bootycall::request_abort();
        escort::request_abort("mod disabled");
        return;
    }

    phone::tick();
    fappages::tick();
    pester::tick();

    // Validate live actors while scene is running.
    let (active, speed, actor0, actor1) = {
        let Ok(s) = SESSION.lock() else { return };
        (s.active, s.speed, s.actor0, s.actor1)
    };
    if active {
        if !is_ped_live(actor0) || !is_ped_live(actor1) {
            stop_scene("actor despawned");
            return;
        }
        skeleton::advance_clock(dt, speed);
        if now.saturating_sub(LAST_REFRESH_MS.load(Ordering::Relaxed)) >= 1000 {
            LAST_REFRESH_MS.store(now, Ordering::Relaxed);
            skeleton::refresh_attached_bones();
        }
        let diag_at = DIAG_FOLLOWUP_AT_MS.load(Ordering::Relaxed);
        if diag_at != 0 && now >= diag_at && DIAG_FOLLOWUP_AT_MS.swap(0, Ordering::Relaxed) != 0 {
            skeleton::refresh_attached_bones();
            skeleton::log_diagnostics("t+2.5s");
            undress::log_worn_summary("t+2.5s actor0", actor0);
            undress::log_worn_summary("t+2.5s actor1", actor1);
            let (ev_skips, ent_skips, task_skips, anim_skips) = mandy_sink::pause_skip_counts();
            let pos_blocks = undress::pos_block_count();
            let (del_blocks, qd_blocks, dp_blocks, dv_blocks) = undress::despawn_block_counts();
            tracing::info!(
                "intimacy[diag] t+2.5s mission_lock: events_stage_skips={ev_skips} entity_stage_skips={ent_skips} ai_task_skips={task_skips} anim_dir_skips={anim_skips} pos_blocks={pos_blocks} despawn_blocks=(can_del={del_blocks}, queue_destroy={qd_blocks}, destroy_ped={dp_blocks}, destroy_veh={dv_blocks})"
            );
        }
    }

    if !game_is_foreground() {
        mouse::set_capture(false);
        let _ = mouse::take_bind_wheel();
        let _ = mouse::take_mouse_activity();
        if let Ok(mut keys) = KEYS.lock() {
            keys.clear();
        }
        bootycall::tick_frame(false, false, false, false, false);
        escort::tick_frame(false, false, active, false);
        return;
    }

    let game_paused = rva::is_game_paused();
    let binds = keybinds::current();
    let wheel_delta = mouse::take_bind_wheel();
    let mouse_active = mouse::take_mouse_activity();

    let Ok(mut keys) = KEYS.lock() else { return };
    let Ok(mut pad) = PAD.lock() else { return };
    keys.poll_frame(wheel_delta);
    pad.poll();

    let kb_any = keys.any_keyboard_key_held();
    let pad_any = pad.any_input_active();
    if pad_any {
        ACTIVE_INPUT_KBM.store(false, Ordering::Relaxed);
    } else if kb_any || mouse_active {
        ACTIVE_INPUT_KBM.store(true, Ordering::Relaxed);
    }

    let kb_move_held = active && !game_paused && keys.action_held(&binds, keybinds::Action::MoveMod);
    let want_mouse = active
        && !game_paused
        && ((camera::enabled() && camera::mode() == camera::CamMode::Orbit) || kb_move_held);
    mouse::set_capture(want_mouse);

    let fappages_book_visible = !active && !game_paused && fappages::wants_book_prompt();
    let pester_match_visible = !active && !game_paused && pester::wants_match_message_prompt();
    if fappages_book_visible || pester_match_visible {
        let prompt_fired = prompt::poll_phone_book_triggered();
        let any_held = pad.held(gamepad::BTN_A)
            || pad.held(gamepad::BTN_Y)
            || keys.held(VK_RETURN as i32)
            || keys.held(VK_SPACE as i32)
            || keys.held(VK_E as i32)
            || keys.held(VK_F as i32);
        let any_pressed = pad.pressed(gamepad::BTN_A)
            || pad.pressed(gamepad::BTN_Y)
            || keys.pressed(VK_RETURN as i32)
            || keys.pressed(VK_SPACE as i32)
            || keys.pressed(VK_E as i32)
            || keys.pressed(VK_F as i32);
        if fappages_book_visible && fappages::step_book_input(now, any_held, any_pressed, prompt_fired) {
            fappages::on_book_prompt_triggered();
        } else if pester_match_visible && pester::step_match_message_input(now, any_held, any_pressed, prompt_fired) {
            pester::on_match_message_triggered();
        }
    } else {
        prompt::reset_phone_book_latch();
    }

    let crib_mods = binds.crib_used_pad_modifiers();
    let freeroam_mods = binds.freeroam_used_pad_modifiers();
    let scene_mods = binds.scene_used_pad_modifiers();
    let crib_kb_mods = binds.crib_used_kb_modifiers();
    let freeroam_kb_mods = binds.freeroam_used_kb_modifiers();
    let scene_kb_mods = binds.scene_used_kb_modifiers();
    let pad_act_ex = |a: keybinds::PadAction, exclude_mods: u32| {
        let pb = binds.get_pad(a);
        pad.bind_pressed_ex(pb.modifier, pb.button, exclude_mods)
    };
    let kb_act_ex = |a: keybinds::Action, exclude_mods: &keybinds::KbModSet| {
        keys.action_pressed_ex(&binds, a, exclude_mods.as_slice())
    };
    let crib_vis = !active && !game_paused && bootycall::crib_prompts_visible();
    let spend_k = binds.get(keybinds::Action::SpendTime);
    let spend_kb_custom = !spend_k.is_none();
    let spend_p = binds.get_pad(keybinds::PadAction::SpendTime);
    let dismiss_k = binds.get(keybinds::Action::SendHome);
    let dismiss_kb_custom = !dismiss_k.is_none();
    let dismiss_kb_is_combo = dismiss_k.0.modifier != 0 || dismiss_k.1.modifier != 0;
    let dismiss_p = binds.get_pad(keybinds::PadAction::SendHome);

    let spend_custom = crib_vis
        && (kb_act_ex(keybinds::Action::SpendTime, &crib_kb_mods)
            || pad_act_ex(keybinds::PadAction::SpendTime, crib_mods));
    let dismiss_kb_pressed = !active && !game_paused && kb_act_ex(keybinds::Action::SendHome, &crib_kb_mods);
    let dismiss_pad_pressed =
        !active && !game_paused && pad_act_ex(keybinds::PadAction::SendHome, crib_mods);
    // Singular binds (e.g. `R`/`V`/`C` on KB or `Y`/`X` on pad) only dismiss at the crib while the
    // prompt is shown so reloading, entering cars, or jumping outside the crib never accidentally
    // dismisses Mandy/escorts; 2-input combos (e.g. `Ctrl+R`, `LB+X`, `LT+X`) dismiss anytime.
    let dismiss_crib = crib_vis && (dismiss_kb_pressed || dismiss_pad_pressed);
    let dismiss_anytime = !active
        && !game_paused
        && bootycall::active_companion_ped().is_some()
        && ((dismiss_kb_is_combo && dismiss_kb_pressed) || (dismiss_p.modifier != 0 && dismiss_pad_pressed));
    let pad_now = pad.any_button_held();
    let pad_prev = pad.prev_any_button_held();
    let stamp = now.max(1);
    if pad_now || pad_prev {
        LAST_PAD_BTN_MS.store(stamp, Ordering::Relaxed);
    }
    if kb_any {
        LAST_KB_KEY_MS.store(stamp, Ordering::Relaxed);
    }
    let kb_active = is_kb_prompt_active(
        stamp,
        pad_now,
        pad_prev,
        LAST_PAD_BTN_MS.load(Ordering::Relaxed),
        kb_any,
        LAST_KB_KEY_MS.load(Ordering::Relaxed),
    );
    let (prompt_primary, prompt_secondary) = if crib_vis {
        prompt::poll_triggered(kb_active)
    } else {
        prompt::reset_trigger_latches();
        (false, false)
    };
    let (furn_primary, furn_secondary) = if !active && !game_paused && bootycall::furniture_prompt_visible() && furniture::has_active_target() {
        prompt::poll_furniture_triggered()
    } else {
        prompt::reset_furniture_latch();
        (false, false)
    };
    let allow_native_primary = should_allow_native_crib_slot(
        kb_active,
        spend_kb_custom,
        spend_p,
        gamepad::BTN_Y,
        prompt::slot_pad_matched(0),
        crib_mods,
        &pad,
        crib_kb_mods.as_slice(),
        &keys,
    );
    let allow_native_secondary = should_allow_native_crib_slot(
        kb_active,
        dismiss_kb_custom,
        dismiss_p,
        gamepad::BTN_X,
        prompt::slot_pad_matched(1),
        crib_mods,
        &pad,
        crib_kb_mods.as_slice(),
        &keys,
    );
    bootycall::tick_frame(
        (prompt_primary && allow_native_primary) || spend_custom,
        (prompt_secondary && allow_native_secondary) || dismiss_crib,
        furn_primary,
        furn_secondary,
        dismiss_anytime,
    );

    let kb_twerk_toggle = !active
        && !game_paused
        && !keys.held(keybinds::VK_CONTROL)
        && !keys.held(keybinds::VK_MENU)
        && !keys.held(VK_SHIFT as i32)
        && keys.pressed(b'T' as i32);
    let pad_twerk_toggle =
        !active && !game_paused && pad.bind_pressed_ex(gamepad::BTN_LB, gamepad::BTN_DPAD_DOWN, 0);
    escort::tick_frame(true, game_paused, active, kb_twerk_toggle || pad_twerk_toggle);

    if !active {
        let post_diag = POST_EXIT_DIAG_AT_MS.load(Ordering::Acquire);
        if post_diag != 0 && now >= post_diag && POST_EXIT_DIAG_AT_MS.swap(0, Ordering::AcqRel) != 0 {
            let p0 = POST_EXIT_PEDS[0].swap(0, Ordering::AcqRel);
            let p1 = POST_EXIT_PEDS[1].swap(0, Ordering::AcqRel);
            if p0 != 0 && is_ped_live(p0) {
                undress::log_worn_summary("post-exit actor0", p0);
            }
            if p1 != 0 && is_ped_live(p1) {
                undress::log_worn_summary("post-exit actor1", p1);
                if let Some(pos) = entity_world_pos(p1) {
                    tracing::info!(
                        "intimacy[diag] post-exit actor1 pos=({:.2}, {:.2}, {:.2})",
                        pos.x,
                        pos.y,
                        pos.z
                    );
                }
            }
        }

        // 0) Fire any scheduled post-sink cigar-box modal (`ig7_crash1_10 + 6.0 s`).
        mandy_sink::poll_pending_modal();

        // 1) Process any selection made on GTA 6's native Modal Choice Dialog (works on KB+M & Controller).
        if let Some((choice, from_mission)) = native_ui::take_choice() {
            match choice {
                native_ui::KitchenChoice::Decline => {
                    furniture::clear_pending_scene();
                    if from_mission {
                        mandy_sink::mark_declined(now);
                    }
                    tracing::info!("intimacy: player declined native choice modal (from_mission={from_mission})");
                }
                native_ui::KitchenChoice::Bikini | native_ui::KitchenChoice::Nude => {
                    let pending_furniture = if !from_mission {
                        furniture::take_pending_scene()
                    } else {
                        furniture::clear_pending_scene();
                        None
                    };
                    if let Some(player) = local_player_ped() {
                        if let Some(ppos) = entity_world_pos(player) {
                            let bootycall_partner = if !from_mission {
                                bootycall::active_mandy_ped()
                                    .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                            } else {
                                None
                            };
                            let partner = bootycall_partner
                                .or_else(|| find_mandy_near(player, ppos, 16.0))
                                .or_else(|| find_nearest_ped(player, ppos, 10.0));
                            if let Some((ped, _mpos)) = partner {
                                let (anchor, yaw, anchor_filter, exit_spots, lock_veh) = if let Some(ft) = pending_furniture {
                                    let veh = (ft.kind.is_car() && ft.entity != 0).then_some(ft.entity);
                                    tracing::info!(
                                        "intimacy: launching {:?} context scene (anchor_type='{}', key={:#018x}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, exit_spots={}, lock_veh={:?})",
                                        ft.kind,
                                        ft.kind.anchor_type(),
                                        ft.key64,
                                        ft.anchor_pos.x,
                                        ft.anchor_pos.y,
                                        ft.anchor_pos.z,
                                        ft.anchor_yaw,
                                        ft.exit_spots.is_some(),
                                        veh,
                                    );
                                    (ft.anchor_pos, ft.anchor_yaw, Some(ft.kind.anchor_type()), ft.exit_spots, veh)
                                } else {
                                    let y = entity_yaw(player);
                                    (rva::adjust_anchor_for_boundaries(ppos, y), y, None, None, None)
                                };
                                let outfit = if choice == native_ui::KitchenChoice::Bikini {
                                    OutfitChoice::MandyBikini
                                } else {
                                    OutfitChoice::FullNude
                                };
                                let roles = resolve_scene_roles(player, ped);
                                if !start_scene(
                                    roles.actor0,
                                    roles.actor1,
                                    roles.player_is_actor1,
                                    anchor,
                                    yaw,
                                    from_mission,
                                    outfit,
                                    anchor_filter,
                                    exit_spots,
                                    lock_veh,
                                ) && from_mission
                                {
                                    undress::request_unlock_all();
                                    mandy_sink::set_mission_paused(false);
                                }
                            } else if from_mission {
                                undress::request_unlock_all();
                                mandy_sink::set_mission_paused(false);
                            }
                        } else if from_mission {
                            undress::request_unlock_all();
                            mandy_sink::set_mission_paused(false);
                        }
                    } else if from_mission {
                        undress::request_unlock_all();
                        mandy_sink::set_mission_paused(false);
                    }
                }
            }
            return;
        }

        // While the native GTA 6 choice dialog is open, let the game's native modal UI own all input.
        if native_ui::is_modal_open() {
            return;
        }

        if game_paused {
            return;
        }
        // Open Choice Dialog (KB default F7 / VODKA-Safe F5, optional custom KB+M or controller bind)
        let quick_uses_shift = binds.get(keybinds::Action::QuickStart).0.modifier == keybinds::VK_SHIFT
            || binds.get(keybinds::Action::QuickStart).1.modifier == keybinds::VK_SHIFT;
        let shift_held = !quick_uses_shift && keys.held(VK_SHIFT as i32);
        if kb_act_ex(keybinds::Action::OpenModal, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::OpenModal, freeroam_mods)
        {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    let partner = bootycall::active_companion_ped()
                        .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                        .or_else(|| find_mandy_near(player, ppos, 16.0))
                        .or_else(|| find_nearest_ped(player, ppos, 10.0));
                    if let Some((ped, _)) = partner {
                        let is_lucia = rva::is_lucia_ped(player);
                        let in_house = !is_lucia && mandy_sink::is_in_mandy_house(ppos);
                        if in_house {
                            undress::request_freeze_for_modal(player, ped);
                            mandy_sink::set_mission_paused(true);
                            native_ui::open_kitchen_choice_modal(true);
                        } else if is_lucia {
                            let name = bootycall::active_companion_name();
                            native_ui::open_companion_crib_choice_modal(name, false, true);
                        } else {
                            native_ui::open_kitchen_choice_modal(false);
                        }
                    } else {
                        undress::request_toast("INTIMACY", "No partner NPC nearby", 3.0);
                    }
                }
            }
        }
        // Quick Start (KB default F8, Controller default LB+DpadUp): Instant start / replay near Mandy or partner
        let quick_start = kb_act_ex(keybinds::Action::QuickStart, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::QuickStart, freeroam_mods);
        if quick_start {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    let partner = bootycall::active_companion_ped()
                        .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                        .or_else(|| find_mandy_near(player, ppos, 14.0))
                        .or_else(|| find_nearest_ped(player, ppos, 8.0));
                    if let Some((ped, _pos)) = partner {
                        // Anchor directly where player is standing, refined via native WorldProbe against
                        // floor surface height and nearby walls/furniture.
                        let yaw = entity_yaw(player);
                        let anchor = rva::adjust_anchor_for_boundaries(ppos, yaw);
                        let roles = resolve_scene_roles(player, ped);
                        let in_house = !roles.player_is_actor1 && mandy_sink::is_in_mandy_house(ppos);
                        let choice = if shift_held { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
                        start_scene(
                            roles.actor0,
                            roles.actor1,
                            roles.player_is_actor1,
                            anchor,
                            yaw,
                            in_house,
                            choice,
                            None,
                            None,
                            None,
                        );
                    } else {
                        undress::request_toast("INTIMACY", "No partner NPC nearby (within 8m)", 3.0);
                        tracing::info!("intimacy: quick-start pressed but no nearby partner ped found within 8 m");
                    }
                }
            }
        }
        return;
    }

    // Active scene controls (Keyboard + Mouse + XInput Controller — all customizable via intimacy-keys.ini).
    // Yield completely while GTA 6's Pause Menu / Mod Settings is open so menu navigation never triggers scene binds.
    if game_paused {
        return;
    }
    let mut wheel_consumed = false;
    let check_kb_scene = |a: keybinds::Action, wc: &mut bool| -> bool {
        let hit = kb_act_ex(a, &scene_kb_mods);
        if hit && binds.get(a).uses_wheel() {
            *wc = true;
        }
        hit
    };
    if check_kb_scene(keybinds::Action::EndScene, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::EndScene, scene_mods)
    {
        stop_scene("user exit");
        return;
    }
    if check_kb_scene(keybinds::Action::NextStage, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::NextStage, scene_mods)
    {
        switch_stage(1);
    } else if check_kb_scene(keybinds::Action::PrevStage, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::PrevStage, scene_mods)
    {
        switch_stage(-1);
    }
    if check_kb_scene(keybinds::Action::NextPack, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::NextPack, scene_mods)
    {
        switch_pack();
    }
    if check_kb_scene(keybinds::Action::SpeedUp, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::SpeedUp, scene_mods)
    {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = (s.speed + 0.2).clamp(0.4, 2.5);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            scene_toast("INTIMACY", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    } else if check_kb_scene(keybinds::Action::SpeedDown, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::SpeedDown, scene_mods)
    {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = (s.speed - 0.2).clamp(0.4, 2.5);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            scene_toast("INTIMACY", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    }
    if check_kb_scene(keybinds::Action::CycleCamera, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::CycleCamera, scene_mods)
    {
        let m = camera::cycle_mode();
        let lbl = m.label();
        scene_toast("CAMERA", &lbl, 2.5);
        tracing::info!("intimacy: camera -> {lbl}");
    }
    if check_kb_scene(keybinds::Action::CycleOutfit, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::CycleOutfit, scene_mods)
    {
        let (next, bikini_mode, player_is_actor1) = {
            let Ok(mut s) = SESSION.lock() else { return };
            let (nl, bm) = match s.strip_level {
                StripLevel::None => (StripLevel::Bikini, true),
                StripLevel::Bikini => (StripLevel::Top, false),
                StripLevel::Top => (StripLevel::Full, false),
                _ => (StripLevel::None, false),
            };
            s.strip_level = nl;
            s.bikini_mode = bm;
            (nl, bm, s.player_is_actor1)
        };
        let toast_label = if bikini_mode {
            if player_is_actor1 {
                undress::request_strip(actor0, StripLevel::BottomsOnly, false);
                undress::request_strip(actor1, StripLevel::Bikini, true);
                "Keep Outfits"
            } else {
                undress::request_strip(actor0, StripLevel::Full, false);
                undress::request_strip(actor1, StripLevel::Bikini, true);
                if is_mandy_ped(actor1) { "Mandy's Bikini" } else { "Partner's Outfit" }
            }
        } else if next == StripLevel::None {
            undress::request_restore_all();
            "Original Outfits"
        } else if next == StripLevel::Top {
            undress::request_strip(actor0, StripLevel::Top, false);
            undress::request_strip(actor1, StripLevel::Top, true);
            "Top Off"
        } else {
            undress::request_strip(actor0, StripLevel::Full, false);
            undress::request_strip(actor1, StripLevel::Full, true);
            "Completely Nude"
        };
        scene_toast("OUTFIT", toast_label, 2.5);
        tracing::info!("intimacy: outfit mode -> {toast_label} (level={next:?}, bikini_mode={bikini_mode})");
    }

    // Drain raw mouse deltas once so orbit camera & optional `kb_move_mod` never fight over them.
    let (mdx, mdy, mwheel) = if want_mouse { mouse::take_deltas() } else { (0, 0, 0) };

    // Orbit camera: Mouse move + Mouse Wheel zoom, I/J/K/L + O/P keys, and Controller Right Stick + LT/RT
    let mut dyaw = 0.0f32;
    let mut dpitch = 0.0f32;
    let mut ddist = 0.0f32;
    if want_mouse && !kb_move_held && camera::enabled() && camera::mode() == camera::CamMode::Orbit {
        if mdx != 0 {
            dyaw += (mdx as f32) * 0.0045;
        }
        if mdy != 0 {
            dpitch += (mdy as f32) * 0.0038;
        }
        if mwheel != 0 && !wheel_consumed {
            // Scroll up (+120) zooms in (-dist), scroll down (-120) zooms out (+dist).
            ddist -= (mwheel as f32 / 120.0) * 0.18;
        }
    }
    if !kb_move_held {
        if keys.action_held(&binds, keybinds::Action::CamYawLeft) { dyaw -= 1.6 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamYawRight) { dyaw += 1.6 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamPitchUp) { dpitch += 1.2 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamPitchDown) { dpitch -= 1.2 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamZoomIn) { ddist -= 1.5 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamZoomOut) { ddist += 1.5 * dt; }
    }
    if pad.connected()
        && !binds.any_action_mod_held(&pad)
        && camera::mode() == camera::CamMode::Orbit
    {
        let (rx, ry) = pad.right_stick();
        let (lt, rt) = pad.triggers();
        dyaw += rx * 2.0 * dt;
        dpitch += ry * 1.4 * dt;
        ddist += (lt - rt) * 1.6 * dt;
    }
    if dyaw != 0.0 || dpitch != 0.0 || ddist != 0.0 {
        camera::adjust_orbit(dyaw, dpitch, ddist);
    }

    // Whole-scene positioning on KB+M: Hold `kb_move_mod` + WASD (move), E/Space (up), Q/C (down), Mouse X (rotate).
    if kb_move_held {
        let kx = (if keys.held(b'D' as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'A' as i32) { 1.0f32 } else { 0.0 });
        let ky = (if keys.held(b'W' as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'S' as i32) { 1.0f32 } else { 0.0 });
        let kz = (if keys.held(b'E' as i32) || keys.held(VK_SPACE as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'Q' as i32) || keys.held(b'C' as i32) { 1.0f32 } else { 0.0 });
        let kyaw = -(mdx as f32) * 0.0055;
        if kx != 0.0 || ky != 0.0 || kz != 0.0 || kyaw != 0.0 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let move_speed = 1.10 * dt;
            let z_speed = 0.85 * dt;
            let dxyz = cam_right
                .scale(kx * move_speed)
                .add(cam_fwd.scale(ky * move_speed))
                .add(Vec3::new(0.0, 0.0, kz * z_speed));
            apply_scene_nudge(dxyz, kyaw, false, false);
        }
    }

    // Whole-scene positioning on Controller: Reset bind + Hold pad_move_mod (RB by default) + Sticks/D-pad
    let mv_mod = binds.move_mod_mask();
    if pad_act_ex(keybinds::PadAction::ResetPos, scene_mods) {
        if apply_scene_nudge(Vec3::ZERO, 0.0, true, true) {
            scene_toast("POSITION", "Scene position reset", 2.0);
        }
    } else if pad.connected() && mv_mod != 0 && pad.held(mv_mod) {
        let (lx, ly) = pad.left_stick();
        let (rx, ry) = pad.right_stick();
        let dpad_z = (if pad.held(gamepad::BTN_DPAD_UP) { 1.0f32 } else { 0.0 })
            - (if pad.held(gamepad::BTN_DPAD_DOWN) { 1.0f32 } else { 0.0 });
        let dpad_yaw = (if pad.held(gamepad::BTN_DPAD_LEFT) { 1.0f32 } else { 0.0 })
            - (if pad.held(gamepad::BTN_DPAD_RIGHT) { 1.0f32 } else { 0.0 });
        let dz_in = if ry.abs() > 0.0 { ry } else { dpad_z };
        let yaw_in = if rx.abs() > 0.0 { -rx } else { dpad_yaw };
        if lx != 0.0 || ly != 0.0 || dz_in != 0.0 || yaw_in != 0.0 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let move_speed = 1.10 * dt;
            let z_speed = 0.85 * dt;
            let yaw_speed = 1.65 * dt;
            let dxyz = cam_right
                .scale(lx * move_speed)
                .add(cam_fwd.scale(ly * move_speed))
                .add(Vec3::new(0.0, 0.0, dz_in * z_speed));
            let dyaw = yaw_in * yaw_speed;
            apply_scene_nudge(dxyz, dyaw, false, false);
        }
    }

    // Live erection angle adjustment (KB default Numpad 1/3 + optional KB+M combo or controller binds)
    if check_kb_scene(keybinds::Action::ErectDown, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::ErectDown, scene_mods)
    {
        let deg = skeleton::adjust_penis_bend(-5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    } else if check_kb_scene(keybinds::Action::ErectUp, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::ErectUp, scene_mods)
    {
        let deg = skeleton::adjust_penis_bend(5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    }

    // Live scene & actor alignment nudge (default Numpad, or Arrow/TKL preset, or custom intimacy-keys.ini)
    if check_kb_scene(keybinds::Action::NudgeTarget, &mut wheel_consumed) {
        let prev = NUDGE_MODE.load(Ordering::Relaxed);
        let next = match prev {
            2 => 1,
            1 => 0,
            _ => 2,
        };
        NUDGE_MODE.store(next, Ordering::Relaxed);
        let p_is_a1 = SESSION.lock().map(|s| s.player_is_actor1).unwrap_or(false);
        let lbl = match (next, p_is_a1) {
            (2, _) => "Whole Scene (Both)",
            (1, true) => "Player (Lucia)",
            (0, true) => "Partner",
            (1, false) => "Partner",
            _ => "Player (Jason)",
        };
        scene_toast("POSITION", &format!("Nudge target: {lbl}"), 2.0);
        tracing::info!("intimacy: alignment nudge target -> {lbl} ({next})");
    }
    let shift_scene = keys.held(VK_SHIFT as i32)
        && !scene_kb_mods.as_slice().contains(&keybinds::VK_SHIFT);
    let mode = if shift_scene { 2 } else { NUDGE_MODE.load(Ordering::Relaxed) };
    let step = if mode == 2 { 0.05f32 } else { 0.02f32 };
    let mut n = Vec3::ZERO;
    if check_kb_scene(keybinds::Action::NudgeLeft, &mut wheel_consumed) { n.x -= step; }
    if check_kb_scene(keybinds::Action::NudgeRight, &mut wheel_consumed) { n.x += step; }
    if check_kb_scene(keybinds::Action::NudgeForward, &mut wheel_consumed) { n.y += step; }
    if check_kb_scene(keybinds::Action::NudgeBack, &mut wheel_consumed) { n.y -= step; }
    if check_kb_scene(keybinds::Action::NudgeDown, &mut wheel_consumed) { n.z -= step; }
    if check_kb_scene(keybinds::Action::NudgeUp, &mut wheel_consumed) { n.z += step; }
    let mut rot_step = 0.0f32;
    if check_kb_scene(keybinds::Action::NudgeRotLeft, &mut wheel_consumed) { rot_step += 15.0f32.to_radians(); }
    if check_kb_scene(keybinds::Action::NudgeRotRight, &mut wheel_consumed) { rot_step -= 15.0f32.to_radians(); }
    let reset = check_kb_scene(keybinds::Action::NudgeReset, &mut wheel_consumed);
    if reset || n != Vec3::ZERO || rot_step != 0.0 {
        if mode == 2 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let dxyz = cam_right
                .scale(n.x)
                .add(cam_fwd.scale(n.y))
                .add(Vec3::new(0.0, 0.0, n.z));
            if apply_scene_nudge(dxyz, rot_step, reset, true) && reset {
                scene_toast("POSITION", "Scene position reset", 2.0);
            }
        } else {
            let target = mode as usize;
            let (off, yaw) = skeleton::nudge_actor(target, n, rot_step, reset);
            if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(target) {
                undress::request_move_actor(ped, pos, wyaw);
            }
            tracing::info!(
                "intimacy: actor {target} alignment offset = ({:.3}, {:.3}, {:.3}), yaw={:.2}",
                off.x,
                off.y,
                off.z,
                yaw
            );
        }
    }
}

extern "C" fn hook_propagate_frame_with_tick(frame: usize) {
    tick_frame();
    camera::hook_propagate_frame(frame);
}

fn env_on(name: &str) -> Option<bool> {
    std::env::var(name).ok().map(|v| {
        let s = v.trim();
        s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes")
    })
}

fn register_switches() {
    use bbc_mods::switches::{Choice, Switch, register, register_choice};

    register(Switch {
        group: "Intimacy",
        key: "intimacy.enabled",
        label: "Intimacy Framework",
        help: "Enable paired animation framework (F7 after Mandy's sink, F8 replay near Mandy/NPC, [ ] stages, F6 camera, F10 exit).",
        get: || ENABLED.load(Ordering::Relaxed),
        set: |on| {
            ENABLED.store(on, Ordering::Relaxed);
            if !on {
                stop_scene("switch off");
                bootycall::request_abort();
                escort::request_abort("switch off");
            }
        },
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.escort_dance",
        label: "Pole Dance & Street Twerk (Lucia)",
        help: "Let Lucia/Mandy/Vicki dance on real stripper poles ([Y/E]) and twerk anywhere on foot (T / LB+D-Pad Down).",
        get: escort::enabled,
        set: escort::set_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.escort_solicit",
        label: "Street Escort Solicitation",
        help: "When Lucia twerks outdoors by a road, a passing male NPC driver can pull up, negotiate a rate, drive to a secluded spot, engage in car sex, and pay real Wallet cash.",
        get: escort::solicit_enabled,
        set: escort::set_solicit_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.mandy_sink",
        label: "Mandy Sink Mission Hook",
        help: "Offer to stay with Mandy after fixing her sink (COM_KBOS_NEIGHB) instead of Jason rejecting her.",
        get: mandy_sink::trigger_enabled,
        set: mandy_sink::set_trigger_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.mandy_bootycall",
        label: "Mandy Phone Contact (Bootycall)",
        help: "Add Mandy to Jason's native Contacts & WhatUp! apps after Pipework (COM_KBOS_NEIGHB) so you can text her anytime in free-roam.",
        get: phone::enabled,
        set: phone::set_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.auto_undress",
        label: "Auto Undress Actors",
        help: "Automatically strip clothing layers defined by each stage, add Mandy's nude body pieces, and restore original outfits on exit.",
        get: || AUTO_UNDRESS.load(Ordering::Relaxed),
        set: |on| AUTO_UNDRESS.store(on, Ordering::Relaxed),
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.erect_pose",
        label: "Male Genital Rig Posing",
        help: "Pose Jason's embedded MH_C_PenisBase..Tip bones upright during active scenes (Numpad 1/3 adjusts angle live).",
        get: skeleton::erect_enabled,
        set: skeleton::set_erect_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.breast_physics",
        label: "Breast Jiggle Physics",
        help: "Real-time 3D spring-damper physics on female SEC_L/R_Full_Breast and SEC_L/R_Mid_Breast bones.",
        get: skeleton::breast_physics_enabled,
        set: skeleton::set_breast_physics_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.butt_physics",
        label: "Booty Jiggle Physics",
        help: "Real-time 3D spring-damper physics on female MH_L_Butt, MH_R_Butt, and BM_pelvisRear bones.",
        get: skeleton::butt_physics_enabled,
        set: skeleton::set_butt_physics_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.scene_camera",
        label: "Scene Orbit & POV Camera",
        help: "Allow F6 / LB+RB to cycle Free Orbit, Jason POV, Mandy POV, and Close-Up camera angles during scenes.",
        get: camera::enabled,
        set: camera::set_enabled,
    });
    register(Switch {
        group: "Intimacy",
        key: "intimacy.scene_toasts",
        label: "Scene Status Notifications",
        help: "Show on-screen popups when starting a scene or switching stage, camera/POV, speed, or outfit (turn OFF for a clean HUD).",
        get: || SCENE_TOASTS.load(Ordering::Relaxed),
        set: |on| SCENE_TOASTS.store(on, Ordering::Relaxed),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pack",
        label: "Animation Pack",
        help: "Choose which drop-in animation pack from mods/intimacy/packs/ plays when a scene starts.",
        values: || {
            let Ok(g) = packs().lock() else { return vec!["default".into()] };
            if g.is_empty() {
                return vec!["MISSING! Extract mods/intimacy/packs/".into()];
            }
            g.iter().map(|p| format!("{} ({} stages)", p.name, p.stages.len())).collect()
        },
        get: || SELECTED_PACK.load(Ordering::Relaxed),
        set: |i| {
            SELECTED_PACK.store(i, Ordering::Relaxed);
            SELECTED_STAGE.store(0, Ordering::Relaxed);
        },
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_preset",
        label: "KB+M Preset",
        help: "Switch all VISF keyboard & mouse binds at once (Default Full KB, TKL/60% without Numpad, VODKA-Safe without F7/F10, or Custom in intimacy-keys.ini / BBC Mod Manager).",
        values: || vec![
            keybinds::Preset::Default.label().to_owned(),
            keybinds::Preset::Tkl.label().to_owned(),
            keybinds::Preset::VodkaSafe.label().to_owned(),
            keybinds::Preset::VodkaTkl.label().to_owned(),
            keybinds::Preset::Custom.label().to_owned(),
        ],
        get: || keybinds::current().preset as usize,
        set: |i| keybinds::apply_preset(keybinds::Preset::from_choice_idx(i)),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.controller_swap",
        label: "Controller Preset",
        help: "Switch all VISF controller binds at once (Standard LB Actions / RB Move, Swapped RB Actions / LB Move, or Custom in BBC Mod Manager).",
        values: || vec![
            "Standard (LB Actions / RB Move)".to_owned(),
            "Swapped (RB Actions / LB Move)".to_owned(),
            "Custom (intimacy-keys.ini)".to_owned(),
        ],
        get: || match keybinds::current().detect_pad_preset() {
            "standard" => 0,
            "swapped" => 1,
            _ => 2,
        },
        set: |i| match i {
            0 => keybinds::set_controller_swap(false),
            1 => keybinds::set_controller_swap(true),
            _ => {}
        },
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_spend_time",
        label: "Pad: Spend Time (Partner)",
        help: "Optional custom controller combo for 'Spend Time With Mandy / Escort' at a safehouse.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpendTime),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpendTime),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpendTime, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_send_home",
        label: "Pad: Dismiss Partner",
        help: "Optional custom controller combo to Send Mandy / Escort Home anytime during a hangout.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SendHome),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SendHome),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SendHome, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_quick_start",
        label: "Pad: Quick Start",
        help: "Controller combo to quick-start or replay a scene near Mandy or an escort (saved in intimacy-keys.ini).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::QuickStart),
        get: || keybinds::pad_choice_get(keybinds::PadAction::QuickStart),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::QuickStart, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_end_scene",
        label: "Pad: End Scene",
        help: "Controller combo to end an active scene and restore outfits & camera.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::EndScene),
        get: || keybinds::pad_choice_get(keybinds::PadAction::EndScene),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::EndScene, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_open_modal",
        label: "Pad: Choice Dialog",
        help: "Optional controller combo to open the native Choice Dialog.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::OpenModal),
        get: || keybinds::pad_choice_get(keybinds::PadAction::OpenModal),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::OpenModal, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_next_stage",
        label: "Pad: Next Stage",
        help: "Controller combo to advance to the next animation stage.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextStage),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextStage),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextStage, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_prev_stage",
        label: "Pad: Previous Stage",
        help: "Controller combo to go back to the previous animation stage.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::PrevStage),
        get: || keybinds::pad_choice_get(keybinds::PadAction::PrevStage),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::PrevStage, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_speed_up",
        label: "Pad: Speed Up",
        help: "Controller combo to increase scene playback speed.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpeedUp),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpeedUp),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpeedUp, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_speed_down",
        label: "Pad: Speed Down",
        help: "Controller combo to decrease scene playback speed.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpeedDown),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpeedDown),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpeedDown, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_cycle_camera",
        label: "Pad: Cycle Camera",
        help: "Controller combo to cycle Orbit / POV / Close-Up camera angles.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CycleCamera),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CycleCamera),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CycleCamera, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_cycle_outfit",
        label: "Pad: Cycle Outfit",
        help: "Controller combo to cycle Bikini / Top Off / Full Nude / Original Outfits.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CycleOutfit),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CycleOutfit),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CycleOutfit, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_next_pack",
        label: "Pad: Switch Pack",
        help: "Controller combo to switch animation packs mid-scene.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextPack),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextPack),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextPack, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.pad_move_mod",
        label: "Pad: Move Scene (Hold)",
        help: "Controller button held with sticks/D-pad to move, lift, and rotate the whole scene.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::MoveMod),
        get: || keybinds::pad_choice_get(keybinds::PadAction::MoveMod),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::MoveMod, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_spend_time",
        label: "KB+M: Spend Time (Partner)",
        help: "Native keycap KB+M bind (e.g. Game Prompt F, E, Ctrl+E, Q+E) for 'Spend Time With Mandy / Escort' at a safehouse.",
        values: || keybinds::choice_values(keybinds::Action::SpendTime),
        get: || keybinds::choice_get(keybinds::Action::SpendTime),
        set: |i| keybinds::choice_set(keybinds::Action::SpendTime, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_send_home",
        label: "KB+M: Dismiss Partner",
        help: "Native keycap KB+M bind (e.g. Game Prompt Space, Ctrl+R, Shift+R, Q+R) to Send Mandy / Escort Home.",
        values: || keybinds::choice_values(keybinds::Action::SendHome),
        get: || keybinds::choice_get(keybinds::Action::SendHome),
        set: |i| keybinds::choice_set(keybinds::Action::SendHome, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_quick_start",
        label: "KB+M: Quick Start",
        help: "KB+M key, combo, or mouse button to quick-start or replay a scene near Mandy or an escort (saved in intimacy-keys.ini).",
        values: || keybinds::choice_values(keybinds::Action::QuickStart),
        get: || keybinds::choice_get(keybinds::Action::QuickStart),
        set: |i| keybinds::choice_set(keybinds::Action::QuickStart, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_end_scene",
        label: "KB+M: End Scene",
        help: "KB+M key, combo, or mouse button to end an active scene and restore outfits & camera.",
        values: || keybinds::choice_values(keybinds::Action::EndScene),
        get: || keybinds::choice_get(keybinds::Action::EndScene),
        set: |i| keybinds::choice_set(keybinds::Action::EndScene, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_open_modal",
        label: "KB+M: Choice Dialog",
        help: "KB+M key or combo to open the native Choice Dialog (saved in intimacy-keys.ini).",
        values: || keybinds::choice_values(keybinds::Action::OpenModal),
        get: || keybinds::choice_get(keybinds::Action::OpenModal),
        set: |i| keybinds::choice_set(keybinds::Action::OpenModal, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_next_stage",
        label: "KB+M: Next Stage",
        help: "KB+M key, combo, mouse button, or scroll wheel to advance to the next animation stage.",
        values: || keybinds::choice_values(keybinds::Action::NextStage),
        get: || keybinds::choice_get(keybinds::Action::NextStage),
        set: |i| keybinds::choice_set(keybinds::Action::NextStage, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_prev_stage",
        label: "KB+M: Previous Stage",
        help: "KB+M key, combo, mouse button, or scroll wheel to go back to the previous animation stage.",
        values: || keybinds::choice_values(keybinds::Action::PrevStage),
        get: || keybinds::choice_get(keybinds::Action::PrevStage),
        set: |i| keybinds::choice_set(keybinds::Action::PrevStage, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_speed_up",
        label: "KB+M: Speed Up",
        help: "KB+M key, combo, or scroll wheel to increase scene playback speed.",
        values: || keybinds::choice_values(keybinds::Action::SpeedUp),
        get: || keybinds::choice_get(keybinds::Action::SpeedUp),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedUp, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_speed_down",
        label: "KB+M: Speed Down",
        help: "KB+M key, combo, or scroll wheel to decrease scene playback speed.",
        values: || keybinds::choice_values(keybinds::Action::SpeedDown),
        get: || keybinds::choice_get(keybinds::Action::SpeedDown),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedDown, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_cycle_camera",
        label: "KB+M: Cycle Camera",
        help: "KB+M key, combo, or mouse button to cycle Orbit / POV / Close-Up camera angles.",
        values: || keybinds::choice_values(keybinds::Action::CycleCamera),
        get: || keybinds::choice_get(keybinds::Action::CycleCamera),
        set: |i| keybinds::choice_set(keybinds::Action::CycleCamera, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_cycle_outfit",
        label: "KB+M: Cycle Outfit",
        help: "KB+M key, combo, or mouse button to cycle Bikini / Top Off / Full Nude / Original Outfits.",
        values: || keybinds::choice_values(keybinds::Action::CycleOutfit),
        get: || keybinds::choice_get(keybinds::Action::CycleOutfit),
        set: |i| keybinds::choice_set(keybinds::Action::CycleOutfit, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_next_pack",
        label: "KB+M: Switch Pack",
        help: "KB+M key, combo, or mouse button to switch animation packs mid-scene.",
        values: || keybinds::choice_values(keybinds::Action::NextPack),
        get: || keybinds::choice_get(keybinds::Action::NextPack),
        set: |i| keybinds::choice_set(keybinds::Action::NextPack, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_move_mod",
        label: "KB+M: Move Scene (Hold)",
        help: "Optional KB+M modifier (Alt, Ctrl, Shift, RMB, Mouse4/5) held with WASD / E / Q + mouse drag to move, lift, and rotate the whole scene.",
        values: || keybinds::choice_values(keybinds::Action::MoveMod),
        get: || keybinds::choice_get(keybinds::Action::MoveMod),
        set: |i| keybinds::choice_set(keybinds::Action::MoveMod, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_nudge_reset",
        label: "KB+M: Reset Position",
        help: "KB+M key, combo, or mouse button to reset scene & actor alignment offsets.",
        values: || keybinds::choice_values(keybinds::Action::NudgeReset),
        get: || keybinds::choice_get(keybinds::Action::NudgeReset),
        set: |i| keybinds::choice_set(keybinds::Action::NudgeReset, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_erect_up",
        label: "KB+M: Erection Up",
        help: "KB+M key or combo to angle male genital pose upward during active scenes.",
        values: || keybinds::choice_values(keybinds::Action::ErectUp),
        get: || keybinds::choice_get(keybinds::Action::ErectUp),
        set: |i| keybinds::choice_set(keybinds::Action::ErectUp, i),
    });
    register_choice(Choice {
        group: "Intimacy",
        key: "intimacy.key_erect_down",
        label: "KB+M: Erection Down",
        help: "KB+M key or combo to angle male genital pose downward during active scenes.",
        values: || keybinds::choice_values(keybinds::Action::ErectDown),
        get: || keybinds::choice_get(keybinds::Action::ErectDown),
        set: |i| keybinds::choice_set(keybinds::Action::ErectDown, i),
    });
}

/// Installs the Intimacy Framework hooks before the title starts.
pub fn install(base: usize) {
    oral_addon::init();
    let _ = START_INSTANT.set(Instant::now());
    keybinds::init();
    if env_on("BBC_MOD_INTIMACY") == Some(false) {
        tracing::info!("intimacy: disabled by BBC_MOD_INTIMACY=0 (no hooks placed)");
        return;
    }
    if env_on("BBC_MOD_INTIMACY") == Some(true) {
        ENABLED.store(true, Ordering::Relaxed);
    }

    BASE.store(base, Ordering::Release);
    if let Err(e) = verify_all_entries(base) {
        tracing::warn!("intimacy: entry-byte check failed ({e}) — 0/3 hooks placed (different game build?)");
        return;
    }

    let hooks: &[(&str, usize, &[u8], usize, &AtomicUsize)] = &[
        (
            "crSkeleton::Update",
            RVA_CR_SKELETON_UPDATE,
            ENTRY_CR_SKELETON_UPDATE,
            skeleton::hook_skel_update as *const () as usize,
            &skeleton::ORIG_SKEL_UPDATE,
        ),
        (
            "crSkeleton::PoseAndUpdateFused",
            RVA_CR_SKELETON_POSE_UPDATE,
            ENTRY_CR_SKELETON_POSE_UPDATE,
            skeleton::hook_pose_update as *const () as usize,
            &skeleton::ORIG_POSE_UPDATE,
        ),
        (
            "crExpressions::ProcessAll (FaceEngine)",
            RVA_CR_EXPR_PROCESS_ALL,
            ENTRY_CR_EXPR_PROCESS_ALL,
            skeleton::hook_expr_process_all as *const () as usize,
            &skeleton::ORIG_EXPR_PROCESS_ALL,
        ),
        (
            "smhGroomInstance::UpdateBBox",
            RVA_SMH_UPDATE_BBOX,
            ENTRY_SMH_UPDATE_BBOX,
            skeleton::hook_update_groom_bbox as *const () as usize,
            &skeleton::ORIG_SMH_UPDATE_BBOX,
        ),
        (
            "smhGroomInstance::BuildSimDispatch (scene strand-hair sim suppression)",
            RVA_SMH_BUILD_SIM_DISPATCH,
            ENTRY_SMH_BUILD_SIM_DISPATCH,
            skeleton::hook_smh_build_sim_dispatch as *const () as usize,
            &skeleton::ORIG_SMH_BUILD_SIM_DISPATCH,
        ),
        (
            "CAnimDirectorComponentSecMo::SyncNodeFlags (scene cloth/secmo suppression)",
            RVA_SECMO_SYNC_NODE_FLAGS,
            ENTRY_SECMO_SYNC_NODE_FLAGS,
            skeleton::hook_secmo_sync_node_flags as *const () as usize,
            &skeleton::ORIG_SECMO_SYNC_NODE_FLAGS,
        ),
        (
            "CAnimDirectorComponentSecMo::InitNodeFlags (scene cloth/secmo init suppression)",
            RVA_SECMO_INIT_NODE_FLAGS,
            ENTRY_SECMO_INIT_NODE_FLAGS,
            skeleton::hook_secmo_init_node_flags as *const () as usize,
            &skeleton::ORIG_SECMO_INIT_NODE_FLAGS,
        ),
        (
            "camManager::PropagateFrame",
            RVA_PROPAGATE_FRAME,
            ENTRY_PROPAGATE_FRAME,
            hook_propagate_frame_with_tick as *const () as usize,
            &camera::ORIG_PROPAGATE,
        ),
        (
            "aud_speech_line_play_q",
            RVA_AUD_SPEECH_PLAY,
            ENTRY_AUD_SPEECH_PLAY,
            mandy_sink::hook_speech_line_play as *const () as usize,
            &mandy_sink::ORIG_SPEECH_PLAY,
        ),
        (
            "scrThread::UpdateAll (Pipework mission pause)",
            RVA_SCR_UPDATE_ALL,
            ENTRY_SCR_UPDATE_ALL,
            mandy_sink::hook_scr_update_all as *const () as usize,
            &mandy_sink::ORIG_SCR_UPDATE_ALL,
        ),
        (
            "CControl::Update (scene gameplay control lock)",
            rva::RVA_CONTROL_UPDATE,
            rva::ENTRY_CONTROL_UPDATE,
            mandy_sink::hook_control_update as *const () as usize,
            &mandy_sink::ORIG_CONTROL_UPDATE,
        ),
        (
            "scrFiberScheduler::DrainPending (Pipework async fibers)",
            RVA_SCR_FIBER_DRAIN,
            ENTRY_SCR_FIBER_DRAIN,
            mandy_sink::hook_scr_fiber_drain as *const () as usize,
            &mandy_sink::ORIG_SCR_FIBER_DRAIN,
        ),
        (
            "CConversationDirector::Update (Pipework dialogue pause)",
            RVA_CONV_DIR_UPDATE,
            ENTRY_CONV_DIR_UPDATE,
            mandy_sink::hook_conv_dir_update as *const () as usize,
            &mandy_sink::ORIG_CONV_DIR_UPDATE,
        ),
        (
            "audNorthAudioEngine::UnPause (Phase B speech-only audio pause)",
            RVA_AUDIO_UNPAUSE,
            ENTRY_AUDIO_UNPAUSE,
            mandy_sink::hook_audio_unpause as *const () as usize,
            &mandy_sink::ORIG_AUDIO_UNPAUSE,
        ),
        (
            "ComputeSpeechTimerId (isolate gameplay speech onto Timer[6])",
            RVA_COMPUTE_SPEECH_TIMER_ID,
            ENTRY_COMPUTE_SPEECH_TIMER_ID,
            mandy_sink::hook_compute_speech_timer_id as *const () as usize,
            &mandy_sink::ORIG_COMPUTE_SPEECH_TIMER_ID,
        ),
        (
            "StopLiveSpeech (intimacy vocalization stop-reason observer)",
            RVA_STOP_LIVE_SPEECH,
            ENTRY_STOP_LIVE_SPEECH,
            audio::hook_stop_live_speech as *const () as usize,
            &audio::ORIG_STOP_LIVE_SPEECH,
        ),
        (
            "CAnimSceneManager::Update (Pipework AnimScene pause)",
            RVA_ANIM_SCENE_MGR_UPDATE,
            ENTRY_ANIM_SCENE_MGR_UPDATE,
            mandy_sink::hook_anim_scene_mgr_update as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_MGR_UPDATE,
        ),
        (
            "CAnimSceneManager::UpdateStage (Pipework AnimScene transform pause)",
            RVA_ANIM_SCENE_UPDATE_STAGE,
            ENTRY_ANIM_SCENE_UPDATE_STAGE,
            mandy_sink::hook_anim_scene_update_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_UPDATE_STAGE,
        ),
        (
            "CAnimSceneManager::UpdateEventsStage (Pipework AnimScene events 0..8)",
            RVA_ANIM_SCENE_EVENTS_STAGE,
            ENTRY_ANIM_SCENE_EVENTS_STAGE,
            mandy_sink::hook_anim_scene_events_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_EVENTS_STAGE,
        ),
        (
            "CAnimSceneEntity::UpdateAllStages (Pipework AnimSceneEntity list)",
            RVA_ANIM_SCENE_ENTITY_STAGE,
            ENTRY_ANIM_SCENE_ENTITY_STAGE,
            mandy_sink::hook_anim_scene_entity_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_ENTITY_STAGE,
        ),
        (
            "aiTaskTree::UpdateTask (per-actor CTask freeze)",
            RVA_AI_TASK_UPDATE,
            ENTRY_AI_TASK_UPDATE,
            mandy_sink::hook_ai_task_update as *const () as usize,
            &mandy_sink::ORIG_AI_TASK_UPDATE,
        ),
        (
            "fwAnimDirector::UpdateMotionTree (per-actor clip freeze)",
            RVA_ANIM_DIR_UPDATE_MOTION,
            ENTRY_ANIM_DIR_UPDATE_MOTION,
            mandy_sink::hook_anim_dir_update_motion as *const () as usize,
            &mandy_sink::ORIG_ANIM_DIR_UPDATE_MOTION,
        ),
        (
            "Native::GET_GAME_TIMER (script pause-delta compensation)",
            RVA_NATIVE_GET_GAME_TIMER,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_game_timer as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_GAME_TIMER,
        ),
        (
            "Native::GET_UNSCALED_TIMER (script pause-delta compensation)",
            RVA_NATIVE_GET_UNSCALED_TIMER,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_unscaled_timer as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_UNSCALED_TIMER,
        ),
        (
            "Native::GET_FRAME_COUNT (script pause-delta compensation)",
            RVA_NATIVE_GET_FRAME_COUNT,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_frame_count as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_FRAME_COUNT,
        ),
        (
            "Native::GET_GAME_TIMER_SECS (script pause-delta compensation)",
            RVA_NATIVE_GET_GAME_TIMER_SECS,
            ENTRY_NATIVE_GET_GAME_TIMER_SECS,
            mandy_sink::hook_native_get_game_timer_secs as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_GAME_TIMER_SECS,
        ),
        (
            "CPed::SetMatrix (locked actor snap-back guard)",
            RVA_PED_SET_MATRIX,
            ENTRY_PED_SET_MATRIX,
            undress::hook_ped_set_matrix as *const () as usize,
            &undress::ORIG_PED_SET_MATRIX,
        ),
        (
            "CEntity::SetPosition (locked actor snap-back guard)",
            RVA_ENTITY_SET_POSITION,
            ENTRY_ENTITY_SET_POSITION,
            undress::hook_entity_set_position as *const () as usize,
            &undress::ORIG_ENTITY_SET_POSITION,
        ),
        (
            "CanPedBeDeleted (active scene partner despawn guard)",
            RVA_CAN_PED_BE_DELETED,
            ENTRY_CAN_PED_BE_DELETED,
            undress::hook_can_ped_be_deleted as *const () as usize,
            &undress::ORIG_CAN_PED_BE_DELETED,
        ),
        (
            "CEntity::QueueDestroy (active scene partner destroy guard)",
            RVA_QUEUE_DESTROY_ENTITY,
            ENTRY_QUEUE_DESTROY_ENTITY,
            undress::hook_queue_destroy_entity as *const () as usize,
            &undress::ORIG_QUEUE_DESTROY_ENTITY,
        ),
        (
            "CPed::Destroy (direct ped destroy guard)",
            RVA_DESTROY_PED,
            ENTRY_DESTROY_PED,
            undress::hook_destroy_ped as *const () as usize,
            &undress::ORIG_DESTROY_PED,
        ),
        (
            "CVehicle::Destroy (direct vehicle destroy guard)",
            RVA_DESTROY_VEHICLE,
            ENTRY_DESTROY_VEHICLE,
            undress::hook_destroy_vehicle as *const () as usize,
            &undress::ORIG_DESTROY_VEHICLE,
        ),
        (
            "RVA_UNLOCK (standalone script pump)",
            RVA_UNLOCK,
            ENTRY_UNLOCK,
            undress::hook_unlock as *const () as usize,
            &undress::ORIG_UNLOCK,
        ),
        (
            "UIEventBus::Dispatch (native modal choice)",
            RVA_UI_EVENT_BUS_DISPATCH,
            ENTRY_UI_EVENT_BUS_DISPATCH,
            native_ui::hook_ui_event_dispatch as *const () as usize,
            &native_ui::ORIG_UI_EVENT_DISPATCH,
        ),
        (
            "UIItemCreator::OnFullRefresh (native Contacts & WhatUp! Mandy injection)",
            RVA_UI_ITEM_CREATOR_FULL_REFRESH,
            ENTRY_UI_ITEM_CREATOR_FULL_REFRESH,
            phone::hook_ui_item_creator_full_refresh as *const () as usize,
            &phone::ORIG_UI_ITEM_CREATOR_FULL_REFRESH,
        ),
        (
            "UIItemCreator::OnCollectionChanged (Mandy chatroom protection)",
            RVA_UI_ITEM_CREATOR_COLL_CHANGED,
            ENTRY_UI_ITEM_CREATOR_COLL_CHANGED,
            phone::hook_ui_item_creator_coll_changed as *const () as usize,
            &phone::ORIG_UI_ITEM_CREATOR_COLL_CHANGED,
        ),
        (
            "UIObjTemplate::OnFullRefresh (Mandy phone binding probe)",
            RVA_UI_OBJ_TEMPLATE_FULL_REFRESH,
            ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH,
            phone::hook_ui_obj_template_full_refresh as *const () as usize,
            &phone::ORIG_UI_OBJ_TEMPLATE_FULL_REFRESH,
        ),
        (
            "UIDataModelPath::Canonicalize (Mandy chatroom native binding router)",
            RVA_UI_DATAMODEL_PATH_CANONICALIZE,
            ENTRY_UI_DATAMODEL_PATH_CANONICALIZE,
            phone::hook_ui_datamodel_path_canonicalize as *const () as usize,
            &phone::ORIG_UI_DATAMODEL_PATH_CANONICALIZE,
        ),
        (
            "UIDataModel::PushPropertyToTarget (Fappages home screen app banner)",
            RVA_UI_DATAMODEL_PUSH_PROP,
            ENTRY_UI_DATAMODEL_PUSH_PROP,
            fappages::hook_ui_datamodel_push_prop as *const () as usize,
            &fappages::ORIG_UI_DATAMODEL_PUSH_PROP,
        ),
    ];

    let mut placed = 0usize;
    let total_hooks = hooks.len() + 2;
    for &(name, rva, entry, hook_fn, orig) in hooks {
        match bbc_mods::host::detour(base + rva, entry, hook_fn, orig) {
            Ok(()) => placed += 1,
            Err(e) => tracing::warn!("intimacy: failed to hook {name} (+{rva:#x}): {e}"),
        }
    }
    match install_or_chain_detour(
        base + RVA_UI_SCRIPT_EVENT_PUSH,
        ENTRY_UI_SCRIPT_EVENT_PUSH,
        phone::hook_ui_script_event_push as *const () as usize,
        &phone::ORIG_UI_SCRIPT_EVENT_PUSH,
    ) {
        Ok(chained) => {
            placed += 1;
            if chained {
                tracing::info!("intimacy: chained UIScriptEventMgr::PushEvent (+{RVA_UI_SCRIPT_EVENT_PUSH:#x}) cleanly ahead of existing detour");
            }
        }
        Err(e) => tracing::warn!("intimacy: failed to hook UIScriptEventMgr::PushEvent (+{RVA_UI_SCRIPT_EVENT_PUSH:#x}): {e}"),
    }
    match bbc_mods::host::detour_rip(
        base + RVA_EVERY_FRAME_STREAM,
        ENTRY_EVERY_FRAME_STREAM,
        RIP_REL_EVERY_FRAME_STREAM,
        undress::hook_every_frame_stream as *const () as usize,
        &undress::ORIG_EVERY_FRAME_STREAM,
    ) {
        Ok(()) => placed += 1,
        Err(e) => tracing::warn!(
            "intimacy: failed to hook EveryFrameStreamTick (+{RVA_EVERY_FRAME_STREAM:#x}): {e}"
        ),
    }

    native_ui::register_labels();
    phone::register_labels();
    fappages::register_labels();
    pester::register_labels();
    let pack_count = packs().lock().map(|g| g.len()).unwrap_or(0);
    mouse::start();
    register_switches();
    let _ = Duration::from_millis(0);
    let ini_display = bbc_mods::switches::resolved_ini_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<none>".into());
    tracing::info!(
        "intimacy: {placed}/{total_hooks} hooks placed ({pack_count} animation pack(s) ready, enabled={}, phone={}, fappages={}, pester={}, ini={ini_display})",
        is_enabled(),
        phone::enabled(),
        fappages::is_enabled(),
        pester::is_enabled(),
    );
}

/// Installs an inline detour on `target` if its entry bytes are pristine, OR chains cleanly onto an
/// existing detour (such as `wardrobe.rs` on `UIScriptEventMgr::PushEvent`), supporting both:
/// 1. `larp_loader::detour`'s 5-byte relative jump `E9 <rel32>` to a relay slot `[FF 25 00 00 00 00 <u64 hook>]`, and
/// 2. an inline 14-byte `FF 25 00 00 00 00 <u64 hook>` jump directly at `target`.
/// Saves the previous hook pointer into `original` and atomically replaces the 8-byte jump slot.
/// Returns `Ok(true)` if chained onto an existing detour, `Ok(false)` if freshly detoured.
fn install_or_chain_detour(
    target: usize,
    expected_entry: &[u8],
    hook_fn: usize,
    original: &AtomicUsize,
) -> Result<bool, String> {
    if rva::check_bytes(target, expected_entry) {
        bbc_mods::host::detour(target, expected_entry, hook_fn, original)?;
        return Ok(false);
    }
    const ABS_JMP: &[u8; 6] = &[0xFF, 0x25, 0x00, 0x00, 0x00, 0x00];
    let jmp_site = if rva::check_bytes(target, ABS_JMP) {
        target
    } else if unsafe { rva::rd::<u8>(target) } == Some(0xE9) {
        let rel32 = unsafe { rva::rd::<i32>(target + 1) }
            .ok_or_else(|| format!("failed reading E9 rel32 at {target:#x}"))?;
        let relay = (target + 5).wrapping_add_signed(rel32 as isize);
        if !rva::is_valid_ptr(relay) || !rva::check_bytes(relay, ABS_JMP) {
            return Err(format!("E9 relay {relay:#x} does not begin with FF 25 00 00 00 00"));
        }
        relay
    } else {
        return Err("target prologue matches neither expected bytes, E9 relay, nor FF 25 detour".to_owned());
    };
    let prev = unsafe { rva::rd::<usize>(jmp_site + 6) }.unwrap_or(0);
    if !rva::is_valid_ptr(prev) {
        return Err(format!("existing detour target {prev:#x} at {jmp_site:#x}+6 is invalid"));
    }
    original.store(prev, Ordering::Release);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn VirtualProtect(
            addr: *const std::ffi::c_void,
            size: usize,
            new_protect: u32,
            old_protect: *mut u32,
        ) -> i32;
        fn FlushInstructionCache(
            process: *mut std::ffi::c_void,
            base: *const std::ffi::c_void,
            size: usize,
        ) -> i32;
    }
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    let slot = (jmp_site + 6) as *mut usize;
    let mut old_prot: u32 = 0;
    if unsafe { VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), PAGE_EXECUTE_READWRITE, &mut old_prot) } == 0 {
        return Err(format!("VirtualProtect failed at {jmp_site:#x}+6"));
    }
    unsafe {
        std::ptr::write_volatile(slot, hook_fn);
        let _ = FlushInstructionCache(GetCurrentProcess(), jmp_site as *const _, 14);
        let mut ignored: u32 = 0;
        let _ = VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), old_prot, &mut ignored);
    }
    Ok(true)
}

#[cfg(test)]
mod anchor_filter_tests {
    use super::*;

    fn stub_pack(id: &str, anchor_type: &str) -> AnimPack {
        AnimPack {
            id: id.into(),
            name: id.into(),
            anchor_type: anchor_type.into(),
            stages: Vec::new(),
        }
    }

    #[test]
    fn anchor_filter_selects_strictly_matching_packs() {
        let list = vec![
            stub_pack("mandy_bedroom_core", "bed"),
            stub_pack("crib_couch", "couch"),
            stub_pack("crib_chair", "chair"),
            stub_pack("crib_table", "table"),
            stub_pack("crib_bed_extra", "bed"),
            stub_pack("public_wall", "wall"),
            stub_pack("car_front", "car_front"),
            stub_pack("car_rear", "car_rear"),
        ];
        // Standing/free-roam (`None`) must return bed/general packs, never couch/chair/table/wall/car.
        assert_eq!(select_matching_pack_index(&list, 1, None, false, false), Some(0));
        assert_eq!(select_matching_pack_index(&list, 4, None, false, false), Some(4));
        // Context-specific furniture, wall & car filters strictly select matching anchor_type.
        assert_eq!(select_matching_pack_index(&list, 0, Some("couch"), false, false), Some(1));
        assert_eq!(select_matching_pack_index(&list, 0, Some("chair"), false, false), Some(2));
        assert_eq!(select_matching_pack_index(&list, 0, Some("table"), false, false), Some(3));
        assert_eq!(select_matching_pack_index(&list, 1, Some("bed"), false, false), Some(0));
        assert_eq!(select_matching_pack_index(&list, 0, Some("wall"), false, false), Some(5));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_front"), false, false), Some(6));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_rear"), false, false), Some(7));
        // Unknown anchor_type must return None (zero silent fallback).
        assert_eq!(select_matching_pack_index(&list, 0, Some("hot_tub"), false, false), None);

        // Role-decoupled pairing check: Jason -> (player, partner), Lucia -> (partner, player)
        let j_roles = resolve_scene_roles_for(0x1000, 0x2000, false);
        assert_eq!(j_roles, SceneRoles { actor0: 0x1000, actor1: 0x2000, player_is_actor1: false });
        let l_roles = resolve_scene_roles_for(0x1000, 0x2000, true);
        assert_eq!(l_roles, SceneRoles { actor0: 0x2000, actor1: 0x1000, player_is_actor1: true });

        // Lucia auto-prioritizes `lucia_*` packs unless the player manually switched packs.
        let mut with_lucia = list;
        with_lucia.push(stub_pack("lucia_pleasure_bed", "bed"));
        with_lucia.push(stub_pack("lucia_furniture_pleasure", "couch"));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, true, false), Some(8));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, Some("bed"), true, false), Some(8));
        assert_eq!(select_matching_pack_index(&with_lucia, 1, Some("couch"), true, false), Some(9));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, true, true), Some(0));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, false, false), Some(0));

        // Seamless cross-pack stage cycling across matching bed packs (Lucia -> Jason bedroom packs).
        let stub_with_stages = |id: &str, anchor: &str, count: usize| {
            let mut p = stub_pack(id, anchor);
            p.stages = (0..count)
                .map(|i| crate::pack::Stage {
                    id: format!("s{i}"),
                    label: format!("Stage {i}"),
                    strip: crate::pack::StripLevel::Full,
                    default_speed: 1.0,
                    penis_bend_deg: 0.0,
                    oral_mouth_open: 0.0,
                    oral_role: crate::pack::OralRole::None,
                    clip: crate::pack::PanimClip { fps: 30.0, frame_count: 1, duration: 0.0, looping: true, actors: Vec::new() },
                })
                .collect();
            p
        };
        let multi = vec![
            stub_with_stages("mandy_bedroom_core", "bed", 11),
            stub_with_stages("lucia_pleasure_bed", "bed", 14),
            stub_with_stages("crib_couch", "couch", 10),
            stub_with_stages("lucia_femdom_riding", "bed", 12),
        ];
        // Within `lucia_pleasure_bed` (idx 1, bed pack 2/3)
        assert_eq!(step_stage_across_packs(&multi, 1, 0, None, 1), Some((1, 1, 2, 3)));
        // Past last stage of `lucia_pleasure_bed` -> seamlessly enters `lucia_femdom_riding` (idx 3, stage 0)
        assert_eq!(step_stage_across_packs(&multi, 1, 13, None, 1), Some((3, 0, 3, 3)));
        // Past last stage of `lucia_femdom_riding` -> seamlessly enters `mandy_bedroom_core` (idx 0, stage 0)
        assert_eq!(step_stage_across_packs(&multi, 3, 11, None, 1), Some((0, 0, 1, 3)));
        // Stepping backward from stage 0 of `mandy_bedroom_core` -> wraps to last stage of `lucia_femdom_riding`
        assert_eq!(step_stage_across_packs(&multi, 0, 0, None, -1), Some((3, 11, 3, 3)));
        // Single matching couch pack wraps within itself
        assert_eq!(step_stage_across_packs(&multi, 2, 9, Some("couch"), 1), Some((2, 0, 1, 1)));
    }
}

#[cfg(test)]
mod tests {
    use super::{is_kb_prompt_active, should_allow_native_crib_slot};
    use crate::gamepad::{BTN_LB, BTN_LT, BTN_X, BTN_Y, PadState};
    use crate::keybinds::PadBind;
    use crate::prompt::slots_share_physical_button;

    #[test]
    fn kb_prompt_active_never_fires_on_controller_release_frame() {
        // Controller pressed Y at t=1000, released at t=1016 (no KB key held).
        assert!(!is_kb_prompt_active(1000, true, false, 1000, false, 0));
        assert!(!is_kb_prompt_active(1016, false, true, 1016, false, 0));
        assert!(!is_kb_prompt_active(1050, false, false, 1016, false, 0));
        assert!(!is_kb_prompt_active(2000, false, false, 1016, false, 0));
        // Even if a KB key had been pressed earlier, pad release cooldown (<200ms) keeps kb_active=false.
        assert!(!is_kb_prompt_active(1100, false, false, 1016, true, 1100));
        // Pure keyboard player pressing F (with optional 1-frame release lag) activates cleanly.
        assert!(is_kb_prompt_active(5000, false, false, 0, true, 5000));
        assert!(is_kb_prompt_active(5016, false, false, 0, false, 5000));
        assert!(!is_kb_prompt_active(5200, false, false, 0, false, 5000));
        // Switching from controller to keyboard after >=200ms works immediately.
        assert!(is_kb_prompt_active(1300, false, false, 1016, true, 1300));
    }

    #[test]
    fn crib_slot_rules_preserve_singular_binds_and_prevent_combo_double_glitch() {
        use super::KeyLatch;
        use crate::keybinds::VK_CONTROL;
        let idle_keys = KeyLatch::from_test_state(&[], &[], 0);
        let no_kb_mods: &[i32] = &[];

        // Case 1: Spend = Y (singular), Dismiss = LT+X (combo)
        let spend_p = PadBind::single(BTN_Y);
        let dismiss_p = PadBind::combo(BTN_LT, BTN_X);
        assert!(!slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        let tap_y = PadState::from_masks(0, BTN_Y);
        let tap_x = PadState::from_masks(0, BTN_X);
        let combo_lt_x = PadState::from_masks(BTN_LT, BTN_LT | BTN_X);
        assert!(should_allow_native_crib_slot(false, false, spend_p, BTN_Y, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(!tap_x.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(combo_lt_x.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 2: Spend = LT+X (combo), Dismiss = Y (singular) -> bare Y dismisses cleanly!
        let spend_p = PadBind::combo(BTN_LT, BTN_X);
        let dismiss_p = PadBind::single(BTN_Y);
        assert!(!slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 3: Spend = LT+Y (combo), Dismiss = Y (singular) sharing Y!
        // Native FLAG_ALLOW_SHARED_CONTROL keeps BOTH prompts visible with full glyphs;
        // bare Y -> Dismiss ONLY; LT+Y -> Spend ONLY (no double glitch, including 1-frame release lag!).
        let spend_p = PadBind::combo(BTN_LT, BTN_Y);
        let dismiss_p = PadBind::single(BTN_Y);
        assert!(slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        let combo_lt_y = PadState::from_masks(BTN_LT, BTN_LT | BTN_Y);
        let release_lt_lag = PadState::from_masks(BTN_LT | BTN_Y, BTN_Y);
        assert!(!tap_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(combo_lt_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(!should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &combo_lt_y, no_kb_mods, &idle_keys));
        assert!(!combo_lt_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(!should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &release_lt_lag, no_kb_mods, &idle_keys));
        assert!(!release_lt_lag.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 4: Shared modifier Spend = LB+Y, Dismiss = LB+X -> BOTH keep full native 2-control
        // glyphs via FLAG_ALLOW_SHARED_CONTROL (flag 13); bare Y/X blocked by eval_slot_down(2,...)
        // and bind_pressed_ex; combos & default KB still fire cleanly!
        let spend_p = PadBind::combo(BTN_LB, BTN_Y);
        let dismiss_p = PadBind::combo(BTN_LB, BTN_X);
        assert!(slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        assert!(should_allow_native_crib_slot(false, false, spend_p, BTN_Y, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_x, no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(true, false, dismiss_p, BTN_X, true, mods, &PadState::from_masks(0, 0), no_kb_mods, &idle_keys));
        assert!(PadState::from_masks(BTN_LB, BTN_LB | BTN_Y).bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(PadState::from_masks(BTN_LB, BTN_LB | BTN_X).bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 5: KB default slot (`F`) must NOT fire when another KB crib combo holds `Ctrl` (e.g. `Ctrl+F`)!
        let ctrl_f = KeyLatch::from_test_state(&[VK_CONTROL], &[VK_CONTROL, b'F' as i32], 0);
        let kb_mods = [VK_CONTROL];
        assert!(!should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), &kb_mods, &ctrl_f));
        let bare_f = KeyLatch::from_test_state(&[], &[b'F' as i32], 0);
        assert!(should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), &kb_mods, &bare_f));
    }

    #[test]
    fn kbm_chords_combos_mouse_and_wheel_coexist_without_double_trigger() {
        use super::KeyLatch;
        use crate::keybinds::{KeyChord, VK_CONTROL, VK_MENU, VK_WHEEL_UP, VK_XBUTTON1};

        let alt_e = KeyChord::combo(VK_MENU, b'E' as i32);
        let bare_e = KeyChord::single(b'E' as i32);
        let mouse4 = KeyChord::single(VK_XBUTTON1);
        let ctrl_wheel = KeyChord::combo(VK_CONTROL, VK_WHEEL_UP);
        let bare_wheel = KeyChord::single(VK_WHEEL_UP);
        let mods = [VK_MENU, VK_CONTROL];

        // Bare E fires when no modifier held, does NOT fire Alt+E.
        let k_e = KeyLatch::from_test_state(&[], &[b'E' as i32], 0);
        assert!(k_e.chord_pressed_ex(bare_e, &mods));
        assert!(!k_e.chord_pressed_ex(alt_e, &mods));

        // Alt+E fires Alt+E and suppresses bare E!
        let k_alt_e = KeyLatch::from_test_state(&[VK_MENU], &[VK_MENU, b'E' as i32], 0);
        assert!(k_alt_e.chord_pressed_ex(alt_e, &mods));
        assert!(!k_alt_e.chord_pressed_ex(bare_e, &mods));
        // Holding Alt+E next frame does not re-fire.
        let k_held = KeyLatch::from_test_state(&[VK_MENU, b'E' as i32], &[VK_MENU, b'E' as i32], 0);
        assert!(!k_held.chord_pressed_ex(alt_e, &mods));

        // Mouse4 single click fires cleanly.
        let k_m4 = KeyLatch::from_test_state(&[], &[VK_XBUTTON1], 0);
        assert!(k_m4.chord_pressed_ex(mouse4, &mods));

        // Ctrl+WheelUp fires Ctrl+WheelUp and suppresses bare WheelUp; bare WheelUp fires without Ctrl.
        let k_cw = KeyLatch::from_test_state(&[VK_CONTROL], &[VK_CONTROL], 120);
        assert!(k_cw.chord_pressed_ex(ctrl_wheel, &mods));
        assert!(!k_cw.chord_pressed_ex(bare_wheel, &mods));
        let k_w = KeyLatch::from_test_state(&[], &[], 120);
        assert!(k_w.chord_pressed_ex(bare_wheel, &mods));
        assert!(!k_w.chord_pressed_ex(ctrl_wheel, &mods));
    }
}
