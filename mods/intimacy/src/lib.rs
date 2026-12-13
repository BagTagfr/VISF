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
mod face;
mod fappages;
mod furniture;
mod furniture_catalog;
mod gamepad;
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
mod undress;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_DIVIDE, VK_E, VK_F, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_MULTIPLY, VK_NEXT,
    VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8,
    VK_NUMPAD9, VK_OEM_4, VK_OEM_6, VK_OEM_MINUS, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::math::Vec3;
use crate::pack::{AnimPack, StripLevel};
use crate::rva::{
    BASE, ENTRY_AI_TASK_UPDATE, ENTRY_ANIM_DIR_UPDATE_MOTION, ENTRY_ANIM_SCENE_ENTITY_STAGE,
    ENTRY_ANIM_SCENE_EVENTS_STAGE, ENTRY_ANIM_SCENE_MGR_UPDATE, ENTRY_ANIM_SCENE_UPDATE_STAGE, ENTRY_AUD_SPEECH_PLAY,
    ENTRY_AUDIO_UNPAUSE, ENTRY_COMPUTE_SPEECH_TIMER_ID, ENTRY_CONV_DIR_UPDATE, ENTRY_CR_EXPR_PROCESS_ALL,
    ENTRY_CR_SKELETON_POSE_UPDATE, ENTRY_CR_SKELETON_UPDATE, ENTRY_ENTITY_SET_POSITION, ENTRY_EVERY_FRAME_STREAM,
    ENTRY_NATIVE_GET_GAME_TIMER_SECS, ENTRY_NATIVE_SIMPLE_TIMER, ENTRY_PED_SET_MATRIX, ENTRY_PROPAGATE_FRAME,
    ENTRY_SCR_FIBER_DRAIN, ENTRY_SCR_UPDATE_ALL, ENTRY_SECMO_INIT_NODE_FLAGS, ENTRY_SECMO_SYNC_NODE_FLAGS,
    ENTRY_SMH_BUILD_SIM_DISPATCH, ENTRY_SMH_UPDATE_BBOX, ENTRY_STOP_LIVE_SPEECH,
    ENTRY_UI_DATAMODEL_PATH_CANONICALIZE, ENTRY_UI_DATAMODEL_PUSH_PROP, ENTRY_UI_EVENT_BUS_DISPATCH,
    ENTRY_UI_ITEM_CREATOR_COLL_CHANGED, ENTRY_UI_ITEM_CREATOR_FULL_REFRESH, ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH,
    ENTRY_UI_SCRIPT_EVENT_PUSH, ENTRY_UNLOCK,
    RIP_REL_EVERY_FRAME_STREAM, RVA_AI_TASK_UPDATE, RVA_ANIM_DIR_UPDATE_MOTION, RVA_ANIM_SCENE_ENTITY_STAGE,
    RVA_ANIM_SCENE_EVENTS_STAGE, RVA_ANIM_SCENE_MGR_UPDATE, RVA_ANIM_SCENE_UPDATE_STAGE, RVA_AUD_SPEECH_PLAY,
    RVA_AUDIO_UNPAUSE, RVA_COMPUTE_SPEECH_TIMER_ID, RVA_CONV_DIR_UPDATE, RVA_CR_EXPR_PROCESS_ALL,
    RVA_CR_SKELETON_POSE_UPDATE, RVA_CR_SKELETON_UPDATE, RVA_ENTITY_SET_POSITION, RVA_EVERY_FRAME_STREAM,
    RVA_NATIVE_GET_FRAME_COUNT, RVA_NATIVE_GET_GAME_TIMER, RVA_NATIVE_GET_GAME_TIMER_SECS,
    RVA_NATIVE_GET_UNSCALED_TIMER, RVA_PED_SET_MATRIX, RVA_PROPAGATE_FRAME, RVA_SCR_FIBER_DRAIN, RVA_SCR_UPDATE_ALL,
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

struct SceneSession {
    active: bool,
    from_mandy_sink: bool,
    bikini_mode: bool,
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

struct KeyLatch {
    prev: [bool; 256],
}

impl KeyLatch {
    fn pressed(&mut self, vk: i32) -> bool {
        let idx = (vk as usize) & 0xFF;
        let down = unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
        let edge = down && !self.prev[idx];
        self.prev[idx] = down;
        edge
    }

    fn held(&self, vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }
}

static KEYS: Mutex<KeyLatch> = Mutex::new(KeyLatch { prev: [false; 256] });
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

fn select_matching_pack_index(packs: &[AnimPack], preferred: usize, anchor_filter: Option<&str>) -> Option<usize> {
    if packs
        .get(preferred)
        .is_some_and(|p| pack_matches_anchor(p, anchor_filter))
    {
        return Some(preferred);
    }
    packs.iter().position(|p| pack_matches_anchor(p, anchor_filter))
}

fn start_scene(
    actor0: usize,
    actor1: usize,
    anchor: Vec3,
    anchor_yaw: f32,
    from_mandy_sink: bool,
    outfit_choice: OutfitChoice,
    anchor_filter: Option<&'static str>,
    car_exit: Option<((Vec3, f32), (Vec3, f32))>,
    lock_veh: Option<usize>,
) -> bool {
    let preferred_pack = SELECTED_PACK.load(Ordering::Relaxed);
    let (pack_idx, pack_name, stage_id, stage_label, stage_total, fps, fc, looping, speed, strip, penis_bend_deg, oral_mouth_open, clips) = {
        let Ok(guard) = packs().lock() else { return false };
        let Some(resolved_idx) = select_matching_pack_index(&guard, preferred_pack, anchor_filter) else {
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
        (Some(e0), Some(e1))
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

    camera::set_scene(true, anchor, anchor_yaw, actor0, actor1);
    native_ui::dismiss_kitchen_choice_modal();
    if from_mandy_sink {
        mandy_sink::set_mission_paused(true);
        mandy_sink::set_suppress_reject(true);
    } else if bootycall::active_mandy_ped() == Some(actor1) {
        bootycall::on_scene_started();
    }

    let (bikini_mode, applied_strip) = match outfit_choice {
        OutfitChoice::MandyBikini => {
            undress::request_strip(actor0, StripLevel::Full, false);
            undress::request_strip(actor1, StripLevel::Bikini, true);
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
    audio::start_scene_audio(actor0, actor1, &stage_id, &stage_label, oral_mouth_open, speed, now);
    face::start_scene(&stage_id, &stage_label, oral_mouth_open, speed, now);
    DIAG_FOLLOWUP_AT_MS.store(now + 4500, Ordering::Relaxed);
    let outfit_tag = if bikini_mode { " [Bikini]" } else if applied_strip == StripLevel::Full { " [Nude]" } else { "" };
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
    scene_toast(
        "INTIMACY",
        &format!("{anchor_tag}{stage_label}{outfit_tag} [1/{stage_total}] | LB+D-Pad: stage | RB+Stick: move | LB+B: exit"),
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
    let (actor0, actor1, anchor, anchor_yaw, from_mandy_sink, bikini_mode, anchor_filter, car_exit, locked_vehicle, cur_pack) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (
            s.actor0,
            s.actor1,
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
    SELECTED_PACK.store(next, Ordering::Relaxed);
    let (live_anchor, live_yaw) = skeleton::current_scene_anchor().unwrap_or((anchor, anchor_yaw));
    let choice = if bikini_mode { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
    start_scene(actor0, actor1, live_anchor, live_yaw, from_mandy_sink, choice, anchor_filter, car_exit, locked_vehicle);
}

fn switch_stage(delta: isize) {
    let (actor0, actor1, anchor, anchor_yaw, pack_idx, cur_stage, cur_strip, bikini_mode) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (s.actor0, s.actor1, s.anchor, s.anchor_yaw, s.pack_idx, s.stage_idx, s.strip_level, s.bikini_mode)
    };

    let (new_idx, stage_total, stage_id, label, fps, fc, looping, speed, strip, penis_bend_deg, oral_mouth_open, clips) = {
        let Ok(guard) = packs().lock() else { return };
        let Some(p) = guard.get(pack_idx).or_else(|| guard.first()) else { return };
        let n = p.stages.len();
        if n == 0 {
            return;
        }
        let next = ((cur_stage as isize + delta).rem_euclid(n as isize)) as usize;
        let st = &p.stages[next];
        (
            next,
            n,
            st.id.clone(),
            st.label.clone(),
            st.clip.fps,
            st.clip.frame_count,
            st.clip.looping,
            st.default_speed,
            st.strip,
            st.penis_bend_deg,
            st.oral_mouth_open,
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
        true,
    ) {
        SELECTED_STAGE.store(new_idx, Ordering::Relaxed);
        if let Some((ped0, pos0, yaw0)) = skeleton::actor_world_transform(0) {
            undress::update_locked_target(ped0, pos0, yaw0);
        }
        if let Some((ped1, pos1, yaw1)) = skeleton::actor_world_transform(1) {
            undress::update_locked_target(ped1, pos1, yaw1);
        }
        if !bikini_mode && AUTO_UNDRESS.load(Ordering::Relaxed) && strip != StripLevel::None && strip != cur_strip {
            undress::request_strip(actor0, strip, false);
            undress::request_strip(actor1, strip, true);
        }
        if let Ok(mut s) = SESSION.lock() {
            s.stage_idx = new_idx;
            s.speed = speed;
            if !bikini_mode && AUTO_UNDRESS.load(Ordering::Relaxed) && strip != StripLevel::None {
                s.strip_level = strip;
            }
        }
        scene_toast("INTIMACY", &format!("{label} [{}/{stage_total}]", new_idx + 1), 3.5);
        let now = now_ms();
        audio::update_stage(&stage_id, &label, oral_mouth_open, speed, now);
        face::update_stage(&stage_id, &label, oral_mouth_open, speed, now);
        tracing::info!("intimacy: switched to stage #{new_idx} '{label}' (speed={speed:.2}x, mouth_open={oral_mouth_open:.2})");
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
    undress::request_unlock_all();
    undress::request_restore_hidden_props();
    undress::request_restore_all();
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
    scene_toast("INTIMACY", "Scene ended - outfits & controls restored", 3.0);
    tracing::info!("intimacy: scene STOPPED ({reason}); outfits & camera restored");
}

/// Runs once per frame from the `PropagateFrame` camera tick.
fn tick_frame() {
    let now = now_ms();
    let prev = LAST_TICK_MS.swap(now, Ordering::Relaxed);
    let dt = if prev == 0 { 0.016 } else { ((now.saturating_sub(prev)) as f32 / 1000.0).clamp(0.001, 0.1) };

    if !ENABLED.load(Ordering::Relaxed) {
        stop_scene("mod disabled");
        bootycall::request_abort();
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
            tracing::info!(
                "intimacy[diag] t+2.5s mission_lock: events_stage_skips={ev_skips} entity_stage_skips={ent_skips} ai_task_skips={task_skips} anim_dir_skips={anim_skips} pos_blocks={pos_blocks}"
            );
        }
    }

    if !game_is_foreground() {
        mouse::set_capture(false);
        bootycall::tick_frame(false, false, false, false);
        return;
    }

    let want_mouse = active && camera::enabled() && camera::mode() == camera::CamMode::Orbit;
    mouse::set_capture(want_mouse);

    let Ok(mut keys) = KEYS.lock() else { return };
    let Ok(mut pad) = PAD.lock() else { return };
    pad.poll();

    let fappages_book_visible = !active && fappages::wants_book_prompt();
    let pester_match_visible = !active && pester::wants_match_message_prompt();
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

    let (crib_primary, crib_secondary) = if !active && bootycall::crib_prompts_visible() {
        prompt::poll_triggered()
    } else {
        prompt::reset_trigger_latches();
        (false, false)
    };
    let (furn_primary, furn_secondary) = if !active && bootycall::furniture_prompt_visible() && furniture::has_active_target() {
        prompt::poll_furniture_triggered()
    } else {
        prompt::reset_furniture_latch();
        (false, false)
    };
    bootycall::tick_frame(crib_primary, crib_secondary, furn_primary, furn_secondary);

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
                                if !start_scene(player, ped, anchor, yaw, from_mission, outfit, anchor_filter, exit_spots, lock_veh) && from_mission {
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

        // F7: Manually open the native GTA 6 Mandy Choice Dialog anytime near Mandy (or nearest partner)
        let shift_held = keys.held(VK_SHIFT as i32);
        if keys.pressed(VK_F7 as i32) {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    let partner = find_mandy_near(player, ppos, 16.0)
                        .or_else(|| find_nearest_ped(player, ppos, 10.0));
                    if let Some((ped, _)) = partner {
                        let in_house = mandy_sink::is_in_mandy_house(ppos);
                        if in_house {
                            undress::request_freeze_for_modal(player, ped);
                            mandy_sink::set_mission_paused(true);
                        }
                        native_ui::open_kitchen_choice_modal(in_house);
                    } else {
                        undress::request_toast("INTIMACY", "No partner NPC nearby", 3.0);
                    }
                }
            }
        }
        // F8 or Controller LB+D-Pad Up: Instant start / replay near Mandy (or nearest live NPC)
        let quick_start = keys.pressed(VK_F8 as i32) || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_DPAD_UP);
        if quick_start {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    let partner = find_mandy_near(player, ppos, 14.0).or_else(|| find_nearest_ped(player, ppos, 8.0));
                    if let Some((ped, _pos)) = partner {
                        // Anchor directly where Jason is standing, refined via native WorldProbe against
                        // floor surface height and nearby walls/furniture.
                        let yaw = entity_yaw(player);
                        let anchor = rva::adjust_anchor_for_boundaries(ppos, yaw);
                        let in_house = mandy_sink::is_in_mandy_house(ppos);
                        let choice = if shift_held { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
                        start_scene(player, ped, anchor, yaw, in_house, choice, None, None, None);
                    } else {
                        undress::request_toast("INTIMACY", "No partner NPC nearby (within 8m)", 3.0);
                        tracing::info!("intimacy: quick-start pressed but no nearby partner ped found within 8 m");
                    }
                }
            }
        }
        return;
    }

    // Active scene controls (Keyboard + XInput Controller)
    if keys.pressed(VK_F10 as i32)
        || keys.pressed(VK_BACK as i32)
        || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_B)
    {
        stop_scene("user exit");
        return;
    }
    if keys.pressed(VK_OEM_6 as i32)
        || keys.pressed(VK_PRIOR as i32)
        || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_DPAD_RIGHT)
    {
        switch_stage(1);
    } else if keys.pressed(VK_OEM_4 as i32)
        || keys.pressed(VK_NEXT as i32)
        || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_DPAD_LEFT)
    {
        switch_stage(-1);
    }
    if pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_X) {
        switch_pack();
    }
    if keys.pressed(VK_OEM_PLUS as i32) || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_DPAD_UP) {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = (s.speed + 0.2).clamp(0.4, 2.5);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            scene_toast("INTIMACY", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    } else if keys.pressed(VK_OEM_MINUS as i32) || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_DPAD_DOWN) {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = (s.speed - 0.2).clamp(0.4, 2.5);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            scene_toast("INTIMACY", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    }
    if keys.pressed(VK_F6 as i32) || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_RB) {
        let m = camera::cycle_mode();
        scene_toast("CAMERA", m.label(), 2.5);
        tracing::info!("intimacy: camera -> {}", m.label());
    }
    if keys.pressed(VK_F9 as i32) || pad.combo_pressed(gamepad::BTN_LB, gamepad::BTN_Y) {
        let (next, bikini_mode) = {
            let Ok(mut s) = SESSION.lock() else { return };
            let (nl, bm) = match s.strip_level {
                StripLevel::None => (StripLevel::Bikini, true),
                StripLevel::Bikini => (StripLevel::Top, false),
                StripLevel::Top => (StripLevel::Full, false),
                _ => (StripLevel::None, false),
            };
            s.strip_level = nl;
            s.bikini_mode = bm;
            (nl, bm)
        };
        let toast_label = if bikini_mode {
            undress::request_strip(actor0, StripLevel::Full, false);
            undress::request_strip(actor1, StripLevel::Bikini, true);
            if is_mandy_ped(actor1) { "Mandy's Bikini" } else { "Partner's Outfit" }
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

    // Orbit camera: Mouse move + Mouse Wheel zoom, I/J/K/L + O/P keys, and Controller Right Stick + LT/RT
    let mut dyaw = 0.0f32;
    let mut dpitch = 0.0f32;
    let mut ddist = 0.0f32;
    if want_mouse {
        let (mdx, mdy, mwheel) = mouse::take_deltas();
        if mdx != 0 {
            dyaw += (mdx as f32) * 0.0045;
        }
        if mdy != 0 {
            dpitch += (mdy as f32) * 0.0038;
        }
        if mwheel != 0 {
            // Scroll up (+120) zooms in (-dist), scroll down (-120) zooms out (+dist).
            ddist -= (mwheel as f32 / 120.0) * 0.18;
        }
    }
    if keys.held(b'J' as i32) { dyaw -= 1.6 * dt; }
    if keys.held(b'L' as i32) { dyaw += 1.6 * dt; }
    if keys.held(b'I' as i32) { dpitch += 1.2 * dt; }
    if keys.held(b'K' as i32) { dpitch -= 1.2 * dt; }
    if keys.held(b'O' as i32) { ddist -= 1.5 * dt; }
    if keys.held(b'P' as i32) { ddist += 1.5 * dt; }
    if pad.connected()
        && !pad.held(gamepad::BTN_LB)
        && !pad.held(gamepad::BTN_RB)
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

    // Whole-scene positioning on Controller: Hold RB (without LB)
    // - Left Stick: move Left / Right / Forward / Back (camera-relative)
    // - Right Stick Up/Down or D-Pad Up/Down: move Up / Down (raise onto beds/couches/tables)
    // - Right Stick Left/Right or D-Pad Left/Right: rotate whole scene
    // - L3 or R3: reset scene position & rotation back to starting spot
    if pad.connected() && pad.held(gamepad::BTN_RB) && !pad.held(gamepad::BTN_LB) {
        let reset_scene = pad.combo_pressed(gamepad::BTN_RB, gamepad::BTN_LTHUMB)
            || pad.combo_pressed(gamepad::BTN_RB, gamepad::BTN_RTHUMB);
        if reset_scene {
            if apply_scene_nudge(Vec3::ZERO, 0.0, true, true) {
                scene_toast("POSITION", "Scene position reset", 2.0);
            }
        } else {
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
    }

    // Live erection angle adjustment (Numpad 1 down, Numpad 3 up)
    if keys.pressed(VK_NUMPAD1 as i32) {
        let deg = skeleton::adjust_penis_bend(-5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    } else if keys.pressed(VK_NUMPAD3 as i32) {
        let deg = skeleton::adjust_penis_bend(5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    }

    // Live scene & actor alignment nudge (Numpad 4/6 X, 8/2 Y, 7/9 Z, / * rotate, 0 cycle target, 5 reset)
    if keys.pressed(VK_NUMPAD0 as i32) {
        let prev = NUDGE_MODE.load(Ordering::Relaxed);
        let next = match prev {
            2 => 1,
            1 => 0,
            _ => 2,
        };
        NUDGE_MODE.store(next, Ordering::Relaxed);
        let lbl = match next {
            2 => "Whole Scene (Both)",
            1 => "Partner (Mandy)",
            _ => "Player (Jason)",
        };
        scene_toast("POSITION", &format!("Nudge target: {lbl}"), 2.0);
        tracing::info!("intimacy: alignment nudge target -> {lbl} ({next})");
    }
    let shift_scene = keys.held(VK_SHIFT as i32);
    let mode = if shift_scene { 2 } else { NUDGE_MODE.load(Ordering::Relaxed) };
    let step = if mode == 2 { 0.05f32 } else { 0.02f32 };
    let mut n = Vec3::ZERO;
    if keys.pressed(VK_NUMPAD4 as i32) { n.x -= step; }
    if keys.pressed(VK_NUMPAD6 as i32) { n.x += step; }
    if keys.pressed(VK_NUMPAD8 as i32) { n.y += step; }
    if keys.pressed(VK_NUMPAD2 as i32) { n.y -= step; }
    if keys.pressed(VK_NUMPAD7 as i32) { n.z -= step; }
    if keys.pressed(VK_NUMPAD9 as i32) { n.z += step; }
    let mut rot_step = 0.0f32;
    if keys.pressed(VK_DIVIDE as i32) { rot_step += 15.0f32.to_radians(); }
    if keys.pressed(VK_MULTIPLY as i32) { rot_step -= 15.0f32.to_radians(); }
    let reset = keys.pressed(VK_NUMPAD5 as i32);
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
            }
        },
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
}

/// Installs the Intimacy Framework hooks before the title starts.
pub fn install(base: usize) {
    let _ = START_INSTANT.set(Instant::now());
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
        assert_eq!(select_matching_pack_index(&list, 1, None), Some(0));
        assert_eq!(select_matching_pack_index(&list, 4, None), Some(4));
        // Context-specific furniture, wall & car filters strictly select matching anchor_type.
        assert_eq!(select_matching_pack_index(&list, 0, Some("couch")), Some(1));
        assert_eq!(select_matching_pack_index(&list, 0, Some("chair")), Some(2));
        assert_eq!(select_matching_pack_index(&list, 0, Some("table")), Some(3));
        assert_eq!(select_matching_pack_index(&list, 1, Some("bed")), Some(0));
        assert_eq!(select_matching_pack_index(&list, 0, Some("wall")), Some(5));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_front")), Some(6));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_rear")), Some(7));
        // Unknown anchor_type must return None (zero silent fallback).
        assert_eq!(select_matching_pack_index(&list, 0, Some("hot_tub")), None);
    }
}
