//! Mandy Sink Mission (`COM_KBOS_NEIGHB`, "Pipework") trigger & rejection-line suppression.
//!
//! Verified offline from `story000.rpf/data/lang/american_story000.rpf/com_kbos_nbrau.json`,
//! `story000_script.rpf` streams `0x3FE4000..0x3FF0000`, and `larp-game` `aud_speech_line_play_q` (`0x01AA_9BB0`):
//! - Mandy's Key Lento house world footprint: `X in [-2238, -2196], Y in [-5470, -5444], Z in [1.5, 8.0]`.
//! - Speech context hook (`aud_speech_line_play_q(line, params)`):
//!   `desc = *(usize*)(line + 48)` -> plaintext ASCII strings at `*(desc + 0)` and `*(desc + 8)`.
//!   - Post-sink kitchen cigar-box outro cues (`com_kbos_nbrau.json` + `story000.speech.scripted.ac.rpf`):
//!     - `com_kbos_nbr_ig7_crash1_10` / `com_kbos_nbrau_aana` (+6.0s right as Mandy lifts the box lid!)
//!     - `com_kbos_nbr_mandyoutropos` / `com_kbos_nbr_moutropostalk` ("These are my dad's... for fixing my sink")
//!     - `com_kbos_nbr_mandyoutroneg` / `com_kbos_nbr_moutronegtalk` (cigar box handoff outro)
//!     - `com_kbos_nbr_ig8_conv` / `com_kbos_nbr_ig8_conv_j` (gated on having passed sink/crash stage!)
//!     - `com_kbos_nbr_mandyendidle1` / `outro_return`
//!   - Pre-sink & bedroom-area cues (`gottoolbox1`, `ig6_flirt_ent`, `ig6_flirt_m`, `flirt_j`, `ig5_finger`,
//!     `mandybedilo`, `bedroomdoor`, `returnbedroom`) explicitly DO NOT trigger the modal — it ONLY
//!     appears after fixing the sink during the kitchen cigar-box outro.
//!   - When triggered in Mandy's kitchen, opens GTA 6's native `ModalDialogFeed` choice UI
//!     (`Have Sex (Her Bikini)` / `Have Sex (Completely Nude)` / `Not Now`) working natively on
//!     Keyboard+Mouse and Controller.
//!   - Vanilla rejection cues suppressed once the player accepts Mandy:
//!     `mandyoutroneg`, `moutronegtalk`, `mandy_leave`, `mandyleave`, `leave_house`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::math::Vec3;
use crate::rva::{
    ENT_KIND_OFF, RVA_ANIM_SCENE_DRAIN_CMDS, RVA_ANIM_SCENE_GAME_FRAME, RVA_ANIM_SCENE_POOL_PTR,
    RVA_ANIM_SCENE_SYS_FRAME, RVA_AUDIO_PAUSED_FLAG, RVA_AUDIO_TIMER_GRP0_MS, RVA_AUDIO_TIMER_GRP0_PAUSED,
    RVA_AUDIO_TIMER_GRP0_SCALE, RVA_AUDIO_TIMER_GRP6_MS, RVA_AUDIO_TIMER_GRP6_PAUSED, RVA_AUDIO_TIMER_GRP6_SCALE,
    RVA_AUDIO_TIMER_GRP8_PAUSED, RVA_AUDIO_UNPAUSE_STREAMS, RVA_GAME_CLOCK_MAIN, RVA_GAME_CLOCK_UNSCALED,
    RVA_GET_AUDIO_ENGINE, RVA_SCR_THREADS_COUNT, RVA_SCR_THREADS_DATA, RVA_SYS_CLOCK_MAIN, RVA_TIMER_ADD_PAUSE_REQ,
    RVA_TIMER_REMOVE_PAUSE_REQ, SCR_THREAD_ID_OFF, SCR_THREAD_STATE_OFF, base, entity_world_pos, find_mandy_near,
    for_each_live_ped, for_each_live_vehicle, freeze_entity_locked, freeze_vehicle_locked, is_ped_live, is_valid_ptr,
    is_vehicle_live, local_player_ped, rd,
};

pub static ORIG_SPEECH_PLAY: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_COMPUTE_SPEECH_TIMER_ID: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_AUDIO_UNPAUSE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SCR_UPDATE_ALL: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_SCR_FIBER_DRAIN: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_CONV_DIR_UPDATE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ANIM_SCENE_MGR_UPDATE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ANIM_SCENE_UPDATE_STAGE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ANIM_SCENE_EVENTS_STAGE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ANIM_SCENE_ENTITY_STAGE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_AI_TASK_UPDATE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_ANIM_DIR_UPDATE_MOTION: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_NATIVE_GET_GAME_TIMER: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_NATIVE_GET_UNSCALED_TIMER: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_NATIVE_GET_FRAME_COUNT: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_NATIVE_GET_GAME_TIMER_SECS: AtomicUsize = AtomicUsize::new(0);

/// Latest live `CConversationDirector*` captured from `hook_conv_dir_update` so active 30s
/// conversation deadlines (`[conv + 0x1AC]`) can be shifted cleanly on resume.
static LAST_CONV_DIR_PTR: AtomicUsize = AtomicUsize::new(0);

/// Clocks snapshotted when `WAS_PAUSED` turns `true`, and cumulative offsets subtracted strictly
/// from RAGE script timer natives (`GET_GAME_TIMER`, `GET_UNSCALED_GAME_TIMER`, `GET_FRAME_COUNT`,
/// `GET_GAME_TIMER_IN_SECONDS`) without ever touching `fwTimer::Update` or engine frame clocks!
static PAUSE_START_GAME_MS: AtomicU32 = AtomicU32::new(0);
static PAUSE_START_UNSCALED_MS: AtomicU32 = AtomicU32::new(0);
static PAUSE_START_FRAME: AtomicU32 = AtomicU32::new(0);
static PAUSE_START_SYS_FRAME: AtomicU32 = AtomicU32::new(0);
static PAUSE_START_ASC_GAME_FRAME: AtomicU32 = AtomicU32::new(0);
static PAUSE_START_ASC_SYS_FRAME: AtomicU32 = AtomicU32::new(0);
static SCRIPT_GAME_TIME_OFFSET_MS: AtomicU64 = AtomicU64::new(0);
static SCRIPT_UNSCALED_TIME_OFFSET_MS: AtomicU64 = AtomicU64::new(0);
static SCRIPT_FRAME_OFFSET: AtomicU64 = AtomicU64::new(0);

/// Native `fwTimer` pause token acquired via `fwTimer::AddPauseRequest(1)` (`0x1422269B0`) while
/// the Channel 7 choice modal is open (Phase A), and released via `fwTimer::RemovePauseRequest`
/// (`0x1459A31D0`) the instant the player picks an option (handing off to Phase B or resuming).
static MODAL_PAUSE_TOKEN: Mutex<usize> = Mutex::new(0);
/// Tracks whether `hook_audio_unpause` has run its one-shot Phase B ambient stream unpause
/// (`AudioUnPauseStreams` `0x140A788D0`) while holding ONLY speech (`Timer[6]`) paused.
static AUDIO_SPEECH_PAUSED_PHASE_B: AtomicBool = AtomicBool::new(false);
static AUDIO_UNPAUSE_BLOCKED_COUNT: AtomicU64 = AtomicU64::new(0);
static SPEECH_TIMER_LOGGED: AtomicBool = AtomicBool::new(false);
static INTIMACY_SPEECH_TIMER0_LOGGED: AtomicBool = AtomicBool::new(false);
static SPEECH_TIMER_REDIRECTED_COUNT: AtomicU64 = AtomicU64::new(0);

/// Nearby Pipework world vehicles (Bert's truck + parked cars) and NPCs (Bert) frozen via
/// `FREEZE_ENTITY_POSITION` at `tid == 0` while `is_engine_paused()` so Bert does not crash outside
/// behind our back during the kitchen modal/scene.
static FROZEN_WORLD_VEHICLES: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static FROZEN_WORLD_PEDS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

const MANDY_BLOCK_CENTER: Vec3 = Vec3 { x: -2217.0, y: -5457.0, z: 4.0 };
const MANDY_BLOCK_RADIUS_SQ: f32 = 60.0 * 60.0;

#[inline]
pub(crate) fn is_in_mandy_block(pos: Vec3) -> bool {
    let dx = pos.x - MANDY_BLOCK_CENTER.x;
    let dy = pos.y - MANDY_BLOCK_CENTER.y;
    dx * dx + dy * dy <= MANDY_BLOCK_RADIUS_SQ
}

/// Diagnostic counters for calls cleanly skipped while paused/frozen (logged on resume & diag).
static SKIP_EVENTS_STAGE: AtomicU64 = AtomicU64::new(0);
static SKIP_ENTITY_STAGE: AtomicU64 = AtomicU64::new(0);
static SKIP_AI_TASKS: AtomicU64 = AtomicU64::new(0);
static SKIP_ANIM_DIR_MOTION: AtomicU64 = AtomicU64::new(0);
static SECMO_COLLIDERS_CLEARED: AtomicU64 = AtomicU64::new(0);
static SECMO_COLLIDER_LOG_BUDGET: AtomicU64 = AtomicU64::new(6);

/// Live `CPed*` pointers whose `aiTaskTree::UpdateTask` is frozen (`FSM_Continue`) while the
/// Pipework choice modal is open or an intimacy scene is running (never deletes/aborts tasks).
static FROZEN_TASK_PEDS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

static TRIGGER_ENABLED: AtomicBool = AtomicBool::new(true);
/// Epoch ms of the last time we automatically opened the kitchen modal dialog.
static LAST_AUTO_MODAL_MS: AtomicU64 = AtomicU64::new(0);
/// Epoch ms until which auto-opening the kitchen modal is paused (after player picks "Not Now").
static DECLINED_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
/// Set while the player accepted Mandy (suppresses ONLY the cigar-box / post-box rejection lines).
static SUPPRESS_REJECT: AtomicBool = AtomicBool::new(false);
/// Set while the Pipework cigar-box choice modal is open OR the Pipework intimacy scene is running.
/// Skips `rage::scrThread::UpdateAll` (`0x143DEC110`, including BOTH the `0x141D608B0` fiber/callback
/// scheduler and `sm_Threads`) completely cleanly without touching any thread state, so 100% of
/// Pipework mission logic, timers, and objectives stay frozen until the scene ends or is declined.
static MISSION_PAUSED: AtomicBool = AtomicBool::new(false);
static WAS_PAUSED: AtomicBool = AtomicBool::new(false);
/// Set once Pipework reaches the sink-repair or post-sink crash beat (resets on arrival/toolbox cues).
static SAW_SINK_OR_CRASH: AtomicBool = AtomicBool::new(false);
/// Optional scheduled timestamp (epoch ms) to open the native kitchen choice modal right as Mandy
/// lifts the lid on the cigar box (`ig7_crash1_10` + 6.0 s). `0` = none pending.
static PENDING_MODAL_AT_MS: AtomicU64 = AtomicU64::new(0);
/// Throttle repeated `muted Pipework cue` log lines when `CAnimScene` retries a muted cue every 150 ms.
static LAST_MUTE_LOG_MS: AtomicU64 = AtomicU64::new(0);

const CIGAR_BOX_OPEN_DELAY_MS: u64 = 6_000;

const AUTO_MODAL_COOLDOWN_MS: u64 = 25_000;
const DECLINE_COOLDOWN_MS: u64 = 45_000;
const COMPLETED_SCENE_COOLDOWN_MS: u64 = 180_000;

/// Measured bounding box of Mandy's Key Lento house + driveway (`story000_script.rpf` `0x3FE4000..0x3FF0000`).
pub fn is_in_mandy_house(pos: Vec3) -> bool {
    pos.x >= -2238.0 && pos.x <= -2196.0 && pos.y >= -5470.0 && pos.y <= -5444.0 && pos.z >= 1.5 && pos.z <= 8.0
}

pub fn set_trigger_enabled(on: bool) {
    TRIGGER_ENABLED.store(on, Ordering::Relaxed);
}

pub fn trigger_enabled() -> bool {
    TRIGGER_ENABLED.load(Ordering::Relaxed)
}

pub fn set_suppress_reject(on: bool) {
    SUPPRESS_REJECT.store(on, Ordering::Relaxed);
}

/// Pauses or resumes the Pipework mission script (`COM_KBOS_NEIGHB`), conversation director,
/// and active `CAnimScene`s cleanly in lockstep without killing or resetting any mission state.
pub fn set_mission_paused(paused: bool) {
    MISSION_PAUSED.store(paused, Ordering::Release);
}

#[inline]
fn is_engine_paused() -> bool {
    MISSION_PAUSED.load(Ordering::Acquire) || WAS_PAUSED.load(Ordering::Acquire)
}

/// Freezes `aiTaskTree::UpdateTask` (`0x14044BE70`) for the 2 active scene/modal actors (`0` = none).
pub fn set_frozen_task_peds(a0: usize, a1: usize) {
    FROZEN_TASK_PEDS[0].store(a0, Ordering::Release);
    FROZEN_TASK_PEDS[1].store(a1, Ordering::Release);
    if a0 != 0 || a1 != 0 {
        SECMO_COLLIDERS_CLEARED.store(0, Ordering::Relaxed);
        SECMO_COLLIDER_LOG_BUDGET.store(6, Ordering::Relaxed);
    }
}

/// Clears one actor ped from `FROZEN_TASK_PEDS` when unlocked (or despawned).
pub fn clear_frozen_task_ped(ped: usize) {
    if ped == 0 {
        return;
    }
    let _ = FROZEN_TASK_PEDS[0].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
    let _ = FROZEN_TASK_PEDS[1].compare_exchange(ped, 0, Ordering::AcqRel, Ordering::Acquire);
}

/// Clears all frozen task peds immediately.
pub fn clear_all_frozen_task_peds() {
    FROZEN_TASK_PEDS[0].store(0, Ordering::Release);
    FROZEN_TASK_PEDS[1].store(0, Ordering::Release);
}

/// Returns `(events_stage, entity_stage, ai_tasks, anim_dir_motion)` skip counts since last pause start.
pub fn pause_skip_counts() -> (u64, u64, u64, u64) {
    (
        SKIP_EVENTS_STAGE.load(Ordering::Relaxed),
        SKIP_ENTITY_STAGE.load(Ordering::Relaxed),
        SKIP_AI_TASKS.load(Ordering::Relaxed),
        SKIP_ANIM_DIR_MOTION.load(Ordering::Relaxed),
    )
}

/// Detour of `CConversationDirector::Update(CConversationDirector*)` (`0x140AD6640`).
/// Freezes scripted speech timelines (`ig7_crash1..4`) in lockstep with `scrThread::UpdateAll`
/// while the Pipework choice dialog or intimacy scene is active.
pub extern "system" fn hook_conv_dir_update(this: usize) {
    if is_valid_ptr(this) {
        LAST_CONV_DIR_PTR.store(this, Ordering::Release);
    }
    if is_engine_paused() {
        return;
    }
    let orig_addr = ORIG_CONV_DIR_UPDATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(this);
    }
}

/// Shared helper for script timer native wrappers (`ctx: scrNativeCallContext*`):
/// calls `orig(ctx)` first (preserving `ctx->m_ArgCount < 0` boot hash lookup), then subtracts
/// `offset` from the `i64` return value at `*(*(usize*)(ctx + 8))` when `ctx->m_ArgCount >= 0`.
#[inline]
unsafe fn adjust_script_timer_native(ctx: usize, orig_addr: usize, offset: u64) {
    if orig_addr == 0 {
        return;
    }
    let orig: extern "win64" fn(usize) = unsafe { std::mem::transmute(orig_addr) };
    orig(ctx);
    if offset == 0 || !is_valid_ptr(ctx) {
        return;
    }
    let arg_count = unsafe { rd::<i32>(ctx + 0x10) }.unwrap_or(-1);
    if arg_count < 0 {
        return;
    }
    if let Some(ret_ptr) = unsafe { rd::<usize>(ctx + 8) }.filter(|&p| is_valid_ptr(p)) {
        if let Some(val) = unsafe { rd::<i64>(ret_ptr) } {
            let adjusted = (val as u64).saturating_sub(offset) as i64;
            unsafe { (ret_ptr as *mut i64).write_unaligned(adjusted) };
        }
    }
}

pub extern "win64" fn hook_native_get_game_timer(ctx: usize) {
    unsafe {
        adjust_script_timer_native(
            ctx,
            ORIG_NATIVE_GET_GAME_TIMER.load(Ordering::Acquire),
            SCRIPT_GAME_TIME_OFFSET_MS.load(Ordering::Acquire),
        );
    }
}

pub extern "win64" fn hook_native_get_unscaled_timer(ctx: usize) {
    unsafe {
        adjust_script_timer_native(
            ctx,
            ORIG_NATIVE_GET_UNSCALED_TIMER.load(Ordering::Acquire),
            SCRIPT_UNSCALED_TIME_OFFSET_MS.load(Ordering::Acquire),
        );
    }
}

pub extern "win64" fn hook_native_get_frame_count(ctx: usize) {
    unsafe {
        adjust_script_timer_native(
            ctx,
            ORIG_NATIVE_GET_FRAME_COUNT.load(Ordering::Acquire),
            SCRIPT_FRAME_OFFSET.load(Ordering::Acquire),
        );
    }
}

pub extern "win64" fn hook_native_get_game_timer_secs(ctx: usize) {
    unsafe {
        adjust_script_timer_native(
            ctx,
            ORIG_NATIVE_GET_GAME_TIMER_SECS.load(Ordering::Acquire),
            SCRIPT_GAME_TIME_OFFSET_MS.load(Ordering::Acquire) / 1000,
        );
    }
}

/// Acquires a native Rockstar `fwTimer` UI pause token (`0x1422269B0(1)`) while our Channel 7
/// choice modal is open, freezing the entire world, audio, subtitles, `CAnimScene`, `CConversation`,
/// physics, and `scrThread` cleanly while Channel 7 UI remains 100% interactive on KB+M & Controller.
pub fn acquire_modal_pause_token() {
    let b = base();
    if b == 0 {
        return;
    }
    let Ok(mut slot) = MODAL_PAUSE_TOKEN.lock() else { return };
    if *slot != 0 {
        return;
    }
    let add_req: unsafe extern "win64" fn(u8) -> usize = unsafe { std::mem::transmute(b + RVA_TIMER_ADD_PAUSE_REQ) };
    let tok = unsafe { add_req(1) };
    *slot = tok;
    tracing::info!("intimacy: acquired native fwTimer modal PauseToken={tok:#x} (Phase A full world/audio pause)");
}

/// Releases our native Rockstar `fwTimer` UI pause token (`0x1459A31D0(&mut token)`) immediately on
/// modal dismissal/selection so either Pipework resumes or Phase B intimacy animation runs at 60 FPS.
pub fn release_modal_pause_token() {
    let b = base();
    if b == 0 {
        return;
    }
    let Ok(mut slot) = MODAL_PAUSE_TOKEN.lock() else { return };
    if *slot == 0 {
        return;
    }
    let old = *slot;
    let rem_req: unsafe extern "win64" fn(*mut usize) = unsafe { std::mem::transmute(b + RVA_TIMER_REMOVE_PAUSE_REQ) };
    unsafe { rem_req(&mut *slot) };
    *slot = 0;
    // Reset so the very first Phase B frame after Phase A calls `AudioUnPauseStreams` cleanly
    // (undoing the `AudioPauseStreams` that Rockstar's pause path ran while the modal was open).
    AUDIO_SPEECH_PAUSED_PHASE_B.store(false, Ordering::Release);
    tracing::info!("intimacy: released native fwTimer modal PauseToken={old:#x}");
}

/// Detour of `ComputeSpeechTimerId(audSpeechInitParams*) -> u32` (`0x142A9B750`, sole caller
/// `inner_sound::BaseInit` at `0x140C25811`).
/// Redirects normal gameplay speech (`orig == 0`, which otherwise shares `Timer[0]` with ambient
/// world audio) onto `Timer[6]` (`0x14AA31B40`, already inside Rockstar's `g_AudioPauseGroups = [0, 6]`).
/// During normal gameplay and native Pause Menu / Phase A modal pause, `Timer[6]` behaves identically
/// to `Timer[0]`; during Phase B (sex scene), `hook_audio_unpause` holds ONLY `Timer[6]` paused so
/// ambient background sounds on `Timer[0]` continue playing uninterrupted.
pub extern "win64" fn hook_compute_speech_timer_id(init_params: usize) -> u32 {
    let orig_addr = ORIG_COMPUTE_SPEECH_TIMER_ID.load(Ordering::Acquire);
    let tid = if orig_addr != 0 {
        let orig: extern "win64" fn(usize) -> u32 = unsafe { std::mem::transmute(orig_addr) };
        orig(init_params)
    } else {
        0
    };
    if tid != 0 {
        return tid;
    }
    // Keep our own intimacy vocalizations (Lucia/Jason `moan_intimate`, `kiss`, `laugh_intimate`,
    // `sigh_low`/`sigh_high`) on unpaused `Timer[0]` so they play naturally during Phase B while
    // all Pipework mission dialogue stays isolated and frozen on `Timer[6]`.
    if is_valid_ptr(init_params) {
        let ctx_hash = unsafe { rd::<u32>(init_params + 0x130) }.unwrap_or(0);
        if crate::audio::is_intimacy_speech_context(ctx_hash) {
            if !INTIMACY_SPEECH_TIMER0_LOGGED.swap(true, Ordering::AcqRel) {
                tracing::info!(
                    "intimacy[audio]: ComputeSpeechTimerId kept intimacy '{}' ({ctx_hash:#x}) on timer_id=0 (unpaused)",
                    crate::audio::context_name(ctx_hash)
                );
            }
            return 0;
        }
    }
    let b = base();
    if b == 0 {
        return 0;
    }
    let t0_scale = unsafe { rd::<f32>(b + RVA_AUDIO_TIMER_GRP0_SCALE) }.unwrap_or(0.0);
    let t6_scale = unsafe { rd::<f32>(b + RVA_AUDIO_TIMER_GRP6_SCALE) }.unwrap_or(0.0);
    let out = if t6_scale > 0.5 {
        SPEECH_TIMER_REDIRECTED_COUNT.fetch_add(1, Ordering::Relaxed);
        6
    } else {
        0
    };
    if !SPEECH_TIMER_LOGGED.swap(true, Ordering::AcqRel) {
        let t0_ms = unsafe { rd::<u32>(b + RVA_AUDIO_TIMER_GRP0_MS) }.unwrap_or(0);
        let t6_ms = unsafe { rd::<u32>(b + RVA_AUDIO_TIMER_GRP6_MS) }.unwrap_or(0);
        let t6_paused = unsafe { rd::<u8>(b + RVA_AUDIO_TIMER_GRP6_PAUSED) }.unwrap_or(0);
        tracing::info!(
            "intimacy: ComputeSpeechTimerId first gameplay speech -> timer_id={out} (t0_scale={t0_scale:.2}, t6_scale={t6_scale:.2}, t0_ms={t0_ms}, t6_ms={t6_ms}, t6_paused={t6_paused})"
        );
    }
    out
}

/// Detour of `audNorthAudioEngine::UnPause()` (`0x140A78620`, sole caller `0x140A7830D`).
/// Runs every frame whenever `fwTimer` is unpaused.
/// - During Phase B (animated intimacy scene active while `is_engine_paused()` is true):
///   holds ONLY `Timer[6]` (`0x14AA31B40 = 1`, speech isolated via `hook_compute_speech_timer_id`)
///   paused — never writing `0` to `Timer[6]` across the Phase A -> Phase B transition — while
///   unpausing `Timer[0]` (ambient world/house audio), `Timer[8]`, `0x149E585C8`, and calling
///   `AudioUnPauseStreams` (`0x140A788D0`) once so ambient background sounds keep playing cleanly!
/// - On the first frame after `is_engine_paused()` clears, falls straight through to `orig()` so
///   `Timer[6]` unpauses and paused speech waves resume cleanly.
pub extern "win64" fn hook_audio_unpause() {
    if is_engine_paused() {
        let b = base();
        if b != 0 {
            let n = AUDIO_UNPAUSE_BLOCKED_COUNT.fetch_add(1, Ordering::Relaxed);
            unsafe {
                // Hold ONLY Timer[6] (gameplay speech) paused — never drop to 0 between Phase A & B.
                ((b + RVA_AUDIO_TIMER_GRP6_PAUSED) as *mut u8).write_volatile(1);
                // Keep ambient world/house audio (Timer[0]), Timer[8], and global pause flag unpaused.
                ((b + RVA_AUDIO_TIMER_GRP0_PAUSED) as *mut u8).write_volatile(0);
                ((b + RVA_AUDIO_TIMER_GRP8_PAUSED) as *mut u8).write_volatile(0);
                ((b + RVA_AUDIO_PAUSED_FLAG) as *mut u8).write_volatile(0);
                if !AUDIO_SPEECH_PAUSED_PHASE_B.swap(true, Ordering::AcqRel) {
                    let get_eng: unsafe extern "win64" fn() -> usize = std::mem::transmute(b + RVA_GET_AUDIO_ENGINE);
                    let eng = get_eng();
                    if is_valid_ptr(eng) {
                        let unpause_streams: unsafe extern "win64" fn(usize) =
                            std::mem::transmute(b + RVA_AUDIO_UNPAUSE_STREAMS);
                        unpause_streams(eng);
                    }
                    let redir = SPEECH_TIMER_REDIRECTED_COUNT.load(Ordering::Relaxed);
                    tracing::info!(
                        "intimacy: Phase B speech-only audio pause active (Timer[6]=1 held, Timer[0,8]=0 + UnPauseStreams -> ambient running; redirected_speech={redir}, call #{n})"
                    );
                }
            }
        }
        return;
    }

    if AUDIO_SPEECH_PAUSED_PHASE_B.swap(false, Ordering::AcqRel) {
        let blocks = AUDIO_UNPAUSE_BLOCKED_COUNT.swap(0, Ordering::Relaxed);
        tracing::info!(
            "intimacy: releasing Phase B speech-only audio pause via native audNorthAudioEngine::UnPause (held {blocks} frames)"
        );
    }
    let orig_addr = ORIG_AUDIO_UNPAUSE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn() = unsafe { std::mem::transmute(orig_addr) };
        orig();
    }
}

/// Freezes all nearby vehicles (Bert's truck + parked cars) and nearby non-actor NPCs (Bert) in
/// Mandy's block (`<= 60 m`) via `FREEZE_ENTITY_POSITION` at `tid == 0` under `RVA_NATIVES_LOCK`.
fn freeze_mandy_block_entities() -> (usize, usize) {
    let p0 = FROZEN_TASK_PEDS[0].load(Ordering::Acquire);
    let p1 = FROZEN_TASK_PEDS[1].load(Ordering::Acquire);
    let mut vehs = Vec::new();
    let mut peds = Vec::new();
    for_each_live_vehicle(|veh, pos| {
        if is_in_mandy_block(pos) {
            vehs.push(veh);
        }
    });
    for_each_live_ped(0, |ped, pos, _| {
        if ped != p0 && ped != p1 && is_in_mandy_block(pos) {
            peds.push(ped);
        }
    });
    if vehs.is_empty() && peds.is_empty() {
        return (0, 0);
    }
    crate::undress::with_natives_lock(|| {
        for &v in &vehs {
            unsafe { freeze_vehicle_locked(v, true) };
        }
        for &p in &peds {
            unsafe { freeze_entity_locked(p, true) };
        }
    });
    let nv = vehs.len();
    let np = peds.len();
    if let Ok(mut g) = FROZEN_WORLD_VEHICLES.lock() {
        *g = vehs;
    }
    if let Ok(mut g) = FROZEN_WORLD_PEDS.lock() {
        *g = peds;
    }
    (nv, np)
}

/// Unfreezes all nearby vehicles & non-actor NPCs frozen during the Pipework pause (`tid == 0`).
fn unfreeze_mandy_block_entities() -> (usize, usize) {
    let vehs: Vec<usize> = FROZEN_WORLD_VEHICLES.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    let peds: Vec<usize> = FROZEN_WORLD_PEDS.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    if vehs.is_empty() && peds.is_empty() {
        return (0, 0);
    }
    let p0 = FROZEN_TASK_PEDS[0].load(Ordering::Acquire);
    let p1 = FROZEN_TASK_PEDS[1].load(Ordering::Acquire);
    let mut nv = 0usize;
    let mut np = 0usize;
    crate::undress::with_natives_lock(|| {
        for v in vehs {
            if is_vehicle_live(v) {
                unsafe { freeze_vehicle_locked(v, false) };
                nv += 1;
            }
        }
        for p in peds {
            if p != p0 && p != p1 && is_ped_live(p) {
                unsafe { freeze_entity_locked(p, false) };
                np += 1;
            }
        }
    });
    (nv, np)
}

/// Logs active `CConversationDirector` conversations (state, current line index, 30s deadline).
unsafe fn log_active_conversations(tag: &str) -> usize {
    let conv_dir = LAST_CONV_DIR_PTR.load(Ordering::Acquire);
    if !is_valid_ptr(conv_dir) {
        return 0;
    }
    let count = unsafe { rd::<i32>(conv_dir + 0xB78) }.unwrap_or(0).clamp(0, 36) as usize;
    for i in 0..count {
        let Some(conv) = (unsafe { rd::<usize>(conv_dir + 0xA58 + i * 8) }).filter(|&p| is_valid_ptr(p)) else {
            continue;
        };
        let state = unsafe { rd::<u32>(conv + 0x19C) }.unwrap_or(0);
        let line_idx = unsafe { rd::<i32>(conv + 0x1E4) }.unwrap_or(-1);
        let line_cnt = unsafe { rd::<u16>(conv + 0x30) }.unwrap_or(0);
        let dl = unsafe { rd::<u32>(conv + 0x1AC) }.unwrap_or(0);
        tracing::info!(
            "intimacy[diag] {tag} conv[{i}]={conv:#x} state={state} line={line_idx}/{line_cnt} deadline_1ac={dl}"
        );
    }
    count
}

/// Shifts active `CAnimScene` deadline/start-frame timestamps and active `CConversationDirector`
/// 30s line deadlines forward by the exact pause duration ONCE right before unpausing (while both
/// managers are still paused on the main thread — zero concurrency race, zero `fwTimer` mutation).
unsafe fn shift_active_mission_deadlines(
    b: usize,
    delta_game_ms: u32,
    delta_unscaled_ms: u32,
    delta_asc_frames: u32,
    delta_asc_sys_frames: u32,
) -> (usize, usize) {
    let mut shifted_scenes = 0usize;
    let mut logged_active = 0usize;
    if let Some(pool) = unsafe { rd::<usize>(b + RVA_ANIM_SCENE_POOL_PTR) }.filter(|&p| is_valid_ptr(p)) {
        let count = unsafe { rd::<u32>(pool + 0x1C) }.unwrap_or(0).min(256) as usize;
        if let Some(arr) = unsafe { rd::<usize>(pool + 0x20) }.filter(|&p| is_valid_ptr(p)) {
            for i in 0..count {
                let Some(scene) = unsafe { rd::<usize>(arr + i * 8) }.filter(|&p| is_valid_ptr(p)) else {
                    continue;
                };
                let flags_497 = unsafe { rd::<u8>(scene + 0x497) }.unwrap_or(0);
                let df = if (flags_497 & 0x40) != 0 { delta_asc_sys_frames } else { delta_asc_frames };
                let state = unsafe { rd::<u32>(scene + 0x43C) }.unwrap_or(0);
                let cur_time = unsafe { rd::<f32>(scene + 0x460) }.unwrap_or(0.0);

                for &(off, add) in &[
                    (0xB1Cusize, df),
                    (0xE44usize, df),
                    (0xE48usize, df),
                    (0x448usize, delta_asc_sys_frames),
                    (0x4B4usize, delta_asc_sys_frames),
                    (0xAE0usize, delta_unscaled_ms),
                ] {
                    if add != 0 {
                        if let Some(v) = unsafe { rd::<u32>(scene + off) } {
                            if v != 0 {
                                unsafe { ((scene + off) as *mut u32).write_unaligned(v.wrapping_add(add)) };
                            }
                        }
                    }
                }
                shifted_scenes += 1;
                if (state != 0 || cur_time > 0.0) && logged_active < 10 {
                    logged_active += 1;
                    tracing::info!(
                        "intimacy: shifted active CAnimScene={scene:#x} (state={state} time={cur_time:.2}s flags497={flags_497:#x}) by +{df}f / +{delta_unscaled_ms}ms"
                    );
                }
            }
        }
    }

    let mut shifted_convs = 0usize;
    let conv_dir = LAST_CONV_DIR_PTR.load(Ordering::Acquire);
    if delta_game_ms != 0 && is_valid_ptr(conv_dir) {
        let count = unsafe { rd::<i32>(conv_dir + 0xB78) }.unwrap_or(0).clamp(0, 36) as usize;
        for i in 0..count {
            let Some(conv) = unsafe { rd::<usize>(conv_dir + 0xA58 + i * 8) }.filter(|&p| is_valid_ptr(p)) else {
                continue;
            };
            if let Some(dl) = unsafe { rd::<u32>(conv + 0x1AC) } {
                if dl != 0 {
                    unsafe { ((conv + 0x1AC) as *mut u32).write_unaligned(dl.wrapping_add(delta_game_ms)) };
                    shifted_convs += 1;
                }
            }
        }
    }
    (shifted_scenes, shifted_convs)
}

/// Detour of `rage::scrFiberScheduler::DrainPending() -> u8` (`0x141D608B0`).
/// Freezes all 8 pre-/post-physics and worker script fiber pumps in lockstep with `scrThread::UpdateAll`
/// so Pipework's mission fibers cannot advance or teleport Mandy while the choice modal or scene is active.
pub extern "system" fn hook_scr_fiber_drain() -> u8 {
    if is_engine_paused() {
        return 0;
    }
    let orig_addr = ORIG_SCR_FIBER_DRAIN.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn() -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig()
    } else {
        0
    }
}

/// Detour of `CAnimSceneManager::UpdateStage(u32 stage)` (`0x143158910`).
/// Prevents active `CAnimScene`s from pushing stale entity transforms onto Mandy or props while paused.
pub extern "system" fn hook_anim_scene_update_stage(stage: u32) {
    if is_engine_paused() {
        return;
    }
    let orig_addr = ORIG_ANIM_SCENE_UPDATE_STAGE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(u32) = unsafe { std::mem::transmute(orig_addr) };
        orig(stage);
    }
}

/// Detour of `CAnimSceneManager::UpdateEventsStage(u32 stage)` (`0x140BB47E0`).
/// Runs 17 times per frame across stages 0..8 outside `CAnimSceneManager::Update`, executing
/// `CAnimScenePlayAnimEvent::OnUpdate` (`0x140661330`) & `CAnimScenePlayObjectAnimEvent::OnUpdate`
/// (`0x140661620`) on Pipework's Mandy & cigar box. While paused, we STILL drain the global
/// main-thread deferred callback queue (`0x140C387B0`, `[0x14A9ECAC8 + 0x1D8]`) so worker-thread
/// cleanup callbacks never go stale and UAF on resume, then return early before `g_AnimSceneManager`
/// (`0x148003108`) event updates execute.
pub extern "system" fn hook_anim_scene_events_stage(stage: u32) {
    if is_engine_paused() {
        SKIP_EVENTS_STAGE.fetch_add(1, Ordering::Relaxed);
        let b = base();
        if b != 0 {
            let drain: unsafe extern "system" fn() = unsafe { std::mem::transmute(b + RVA_ANIM_SCENE_DRAIN_CMDS) };
            unsafe { drain() };
        }
        return;
    }
    let orig_addr = ORIG_ANIM_SCENE_EVENTS_STAGE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(u32) = unsafe { std::mem::transmute(orig_addr) };
        orig(stage);
    }
}

/// Detour of `CAnimSceneEntity::UpdateAllStages(u32 stage)` (`0x14552D250`).
/// Called directly from `0x143156970` across stages 0, 1, 2, 4, 8 to tick the active
/// `CAnimSceneEntity` linked list (`0x148002EF8`). Returning early matches the engine's own pause check.
pub extern "system" fn hook_anim_scene_entity_stage(stage: u32) {
    if is_engine_paused() {
        SKIP_ENTITY_STAGE.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let orig_addr = ORIG_ANIM_SCENE_ENTITY_STAGE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(u32) = unsafe { std::mem::transmute(orig_addr) };
        orig(stage);
    }
}

/// Detour of `aiTaskTree::UpdateTask(aiTaskTree* tree, aiTask* task, f32 dt) -> i32` (`0x14044BE70`).
/// Freezes all primary, secondary, and motion `CTask`s (`CTaskAnimScene`, `CTaskMotionPed`, navmesh,
/// scenario, ambient idle) ONLY on our 2 active modal/scene actors by returning `0` (`FSM_Continue`),
/// leaving Pipework's task tree 100% intact for a clean, crash-free resume on exit.
pub extern "win64" fn hook_ai_task_update(tree: usize, task: usize, dt: f32) -> i32 {
    if is_valid_ptr(task) {
        let ent = unsafe { rd::<usize>(task + 0x10) }.unwrap_or(0);
        if ent != 0 {
            let p0 = FROZEN_TASK_PEDS[0].load(Ordering::Acquire);
            let p1 = FROZEN_TASK_PEDS[1].load(Ordering::Acquire);
            let should_freeze = ent == p0
                || ent == p1
                || (is_engine_paused()
                    && is_valid_ptr(ent)
                    && entity_world_pos(ent).is_some_and(is_in_mandy_block));
            if should_freeze {
                SKIP_AI_TASKS.fetch_add(1, Ordering::Relaxed);
                return 0; // FSM_Continue — task stays alive at its exact state/time without advancing
            }
        }
    }
    let orig_addr = ORIG_AI_TASK_UPDATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, usize, f32) -> i32 = unsafe { std::mem::transmute(orig_addr) };
        orig(tree, task, dt)
    } else {
        0
    }
}

/// Mirrors Rockstar's own SecMo-disabled clear path (`0x144EECDEC..0x144EECE28` -> `0x14007A7D0`):
/// looks up `CAnimDirectorComponentSecMo` via `[base + RVA_SECMO_COMP_TYPE]` and zeroes
/// `[secmo + 0xC4] = 0` (`m_ColliderCount`). Without this, skipping `0x144EECDC0` leaves the
/// actor's standing-pose body OBB/capsule colliders frozen in `[secmo + 0xC8]`, which `0x1403B0D70`
/// uploads to GPU buffer `t20` and `smh_pose_0:CS_UpdatePosePosition` pushes kneeling/lying hair
/// outward against (causing flat cuts and crown ridges).
unsafe fn clear_stale_secmo_colliders(anim_dir: usize, ent: usize) {
    let b = base();
    if b == 0 || !is_valid_ptr(anim_dir) {
        return;
    }
    let Some(comp_type) = (unsafe { rd::<u8>(b + crate::rva::RVA_SECMO_COMP_TYPE) }) else {
        return;
    };
    if comp_type >= 22 {
        return;
    }
    let slot_base = (comp_type as usize) * 6;
    let mut slot: u8 = 0x1E;
    for k in 0..6 {
        let s = unsafe { rd::<u8>(anim_dir + 0x18 + slot_base + k) }.unwrap_or(0x1E);
        if s < 0x1E {
            slot = s;
            break;
        }
    }
    if slot >= 0x1E {
        return;
    }
    let secmo = unsafe { rd::<usize>(anim_dir + 0xA0 + (slot as usize) * 8) }.unwrap_or(0);
    if !is_valid_ptr(secmo) {
        return;
    }
    let prev_cnt = unsafe { rd::<u32>(secmo + 0xC4) }.unwrap_or(0);
    if prev_cnt != 0 {
        unsafe { ((secmo + 0xC4) as *mut u32).write_unaligned(0) };
        SECMO_COLLIDERS_CLEARED.fetch_add(1, Ordering::Relaxed);
        if SECMO_COLLIDER_LOG_BUDGET
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .is_ok()
        {
            tracing::info!(
                "intimacy[secmo_col] cleared stale body colliders on ped={ent:#x} secmo={secmo:#x} (count {prev_cnt} -> 0)"
            );
        }
    }
}

pub fn secmo_colliders_cleared_count() -> u64 {
    SECMO_COLLIDERS_CLEARED.load(Ordering::Relaxed)
}

/// Detour of `fwAnimDirector::UpdateSecondaryMotion(fwAnimDirector*, f32 dt, void*)` (`0x144EECDC0`).
/// Runs right AFTER `crSkeleton::PoseAndUpdateFused` (`0x142BB4564`). Skipping for `FROZEN_TASK_PEDS`
/// AND nearby Pipework block entities (Bert, truck, props) while `is_engine_paused()` freezes both
/// Mandy's cigar-box clip and Bert's outside sequence in place while still letting our pose driver
/// run at full FPS. For our two active scene actors (`p0`/`p1`), zeroes `[secmo + 0xC4] = 0` per
/// `0x14007A7D0` so frozen standing colliders never deform kneeling/lying strand hair.
pub extern "win64" fn hook_anim_dir_update_motion(anim_dir: usize, dt: f32, arg2: usize) {
    if is_valid_ptr(anim_dir) {
        let ent = unsafe { rd::<usize>(anim_dir) }.unwrap_or(0);
        if ent != 0 {
            let p0 = FROZEN_TASK_PEDS[0].load(Ordering::Acquire);
            let p1 = FROZEN_TASK_PEDS[1].load(Ordering::Acquire);
            let is_scene_actor = ent == p0 || ent == p1;
            let should_freeze = is_scene_actor
                || (is_engine_paused()
                    && is_valid_ptr(ent)
                    && matches!(unsafe { rd::<u8>(ent + ENT_KIND_OFF) }, Some(2 | 3 | 4))
                    && entity_world_pos(ent).is_some_and(is_in_mandy_block));
            if should_freeze {
                if is_scene_actor {
                    unsafe { clear_stale_secmo_colliders(anim_dir, ent) };
                }
                SKIP_ANIM_DIR_MOTION.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
    }
    let orig_addr = ORIG_ANIM_DIR_UPDATE_MOTION.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, f32, usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(anim_dir, dt, arg2);
    }
}

/// Detour of `CAnimSceneManager::Update()` (`0x143155FF0`).
/// Freezes Mandy's cigar-box `CAnimScene` and Bert's car-crash `CAnimScene` at their exact frame
/// in lockstep with `scrThread::UpdateAll` without wiping `g_AnimSceneManager->m_Scenes`, so
/// Pipework resumes seamlessly when the scene ends.
pub extern "system" fn hook_anim_scene_mgr_update() {
    if is_engine_paused() {
        return;
    }
    let orig_addr = ORIG_ANIM_SCENE_MGR_UPDATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn() = unsafe { std::mem::transmute(orig_addr) };
        orig();
    }
}

pub static ORIG_CONTROL_UPDATE: AtomicUsize = AtomicUsize::new(0);

/// Detour of `CControlMgr::UpdateIdleCheck()` (`0x14085EA30`, called immediately after
/// `CControl::Update()` + VODKA/LARP `native_actions` finish, BEFORE Weapon Wheel, Cellphone,
/// HUD, Camera, Movement, or `scrThread` read any control input).
pub extern "win64" fn hook_control_update() {
    if crate::is_scene_active() {
        unsafe { crate::rva::lock_gameplay_controls_for_frame(crate::rva::ControlLockMode::FullScene) };
    } else if crate::bootycall::crib_prompts_visible() {
        let kb = crate::keybinds::current();
        let (pad_mask, kb_mods) = if crate::is_kbm_input_active() {
            (0, kb.crib_used_kb_modifiers())
        } else {
            (kb.crib_used_pad_modifiers(), crate::keybinds::KbModSet::EMPTY)
        };
        if pad_mask != 0 || !kb_mods.is_empty() {
            unsafe {
                crate::rva::lock_gameplay_controls_for_frame(
                    crate::rva::ControlLockMode::CribModifiers { pad_mask, kb_mods },
                );
            }
        }
    }
    let orig_addr = ORIG_CONTROL_UPDATE.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn() = unsafe { std::mem::transmute(orig_addr) };
        orig();
    }
}

/// Detour of `rage::scrThread::UpdateAll(u32 arg)` (`0x143DEC110`, verified self-contained at
/// `0x1429ED097` & `0x140CDD0F0..0x140CDD23B`).
/// While `MISSION_PAUSED` is true (Pipework cigar-box modal open OR Pipework sex scene running),
/// we skip `orig(arg)` completely so NEITHER the `0x141D608B0` async script fiber/callback runner
/// NOR `sm_Threads` advances — freezing 100% of `COM_KBOS_NEIGHB` without mutating or killing any
/// script thread! When `MISSION_PAUSED` clears, we drain pending unlocks/prop restores FIRST and
/// only THEN clear `WAS_PAUSED` so `CAnimScene::Update`, `CConversationDirector::Update`, and
/// `scrThread::UpdateAll` resume together in exact lockstep after Mandy & the cigar box are back.
pub extern "system" fn hook_scr_update_all(ins_count: u32) {
    let want_pause = MISSION_PAUSED.load(Ordering::Acquire);
    let was_paused = WAS_PAUSED.load(Ordering::Acquire);

    if want_pause {
        let b = base();
        if !was_paused {
            SKIP_EVENTS_STAGE.store(0, Ordering::Relaxed);
            SKIP_ENTITY_STAGE.store(0, Ordering::Relaxed);
            SKIP_AI_TASKS.store(0, Ordering::Relaxed);
            SKIP_ANIM_DIR_MOTION.store(0, Ordering::Relaxed);
            crate::undress::reset_pos_block_count();
            WAS_PAUSED.store(true, Ordering::Release);
            let mut active = 0usize;
            let mut active_convs = 0usize;
            if b != 0 {
                let gm = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_MAIN) }.unwrap_or(0);
                let um = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_UNSCALED) }.unwrap_or(0);
                let gf = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_MAIN + 4) }.unwrap_or(0);
                let sf = unsafe { rd::<u32>(b + RVA_SYS_CLOCK_MAIN + 4) }.unwrap_or(0);
                let asc_gf = unsafe { rd::<u32>(b + RVA_ANIM_SCENE_GAME_FRAME) }.unwrap_or(gf);
                let asc_sf = unsafe { rd::<u32>(b + RVA_ANIM_SCENE_SYS_FRAME) }.unwrap_or(sf);
                PAUSE_START_GAME_MS.store(gm, Ordering::Release);
                PAUSE_START_UNSCALED_MS.store(um, Ordering::Release);
                PAUSE_START_FRAME.store(gf, Ordering::Release);
                PAUSE_START_SYS_FRAME.store(sf, Ordering::Release);
                PAUSE_START_ASC_GAME_FRAME.store(asc_gf, Ordering::Release);
                PAUSE_START_ASC_SYS_FRAME.store(asc_sf, Ordering::Release);
                active_convs = unsafe { log_active_conversations("pause-start") };
                if let Some(data) = unsafe { rd::<usize>(b + RVA_SCR_THREADS_DATA) }.filter(|&p| is_valid_ptr(p)) {
                    let count = unsafe { rd::<u16>(b + RVA_SCR_THREADS_COUNT) }.unwrap_or(0).min(512) as usize;
                    for i in 0..count {
                        if let Some(thr) = unsafe { rd::<usize>(data + i * 8) }.filter(|&p| is_valid_ptr(p)) {
                            let tid = unsafe { rd::<u32>(thr + SCR_THREAD_ID_OFF) }.unwrap_or(0);
                            let state = unsafe { rd::<u8>(thr + SCR_THREAD_STATE_OFF) }.unwrap_or(7);
                            if tid != 0 && state != 5 && state != 6 {
                                active += 1;
                            }
                        }
                    }
                }
            }
            let (frozen_vehs, frozen_npcs) = freeze_mandy_block_entities();
            tracing::info!(
                "intimacy: paused full mission engine (sm_Threads active={active}, active_convs={active_convs}, froze block vehs={frozen_vehs} npcs={frozen_npcs})"
            );
        }
        crate::undress::pump_under_natives_lock();
        crate::audio::tick_on_main_thread(crate::now_ms());
        return;
    }

    if was_paused {
        // 1) Compensate script timer natives (`GET_GAME_TIMER`, `GET_UNSCALED_GAME_TIMER`,
        //    `GET_FRAME_COUNT`, `GET_GAME_TIMER_IN_SECONDS`) and shift active `CAnimScene` /
        //    `CConversationDirector` deadlines ONCE while managers are still paused so Pipework
        //    sees 0 ms / 0 frames elapsed across the intimacy scene (without touching `fwTimer`!).
        let b = base();
        let (mut d_gm, mut d_gf, mut shifted_scenes, mut shifted_convs) = (0u32, 0u32, 0usize, 0usize);
        if b != 0 {
            let cur_gm = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_MAIN) }.unwrap_or(0);
            let cur_um = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_UNSCALED) }.unwrap_or(0);
            let cur_gf = unsafe { rd::<u32>(b + RVA_GAME_CLOCK_MAIN + 4) }.unwrap_or(0);
            let cur_sf = unsafe { rd::<u32>(b + RVA_SYS_CLOCK_MAIN + 4) }.unwrap_or(0);
            let cur_asc_gf = unsafe { rd::<u32>(b + RVA_ANIM_SCENE_GAME_FRAME) }.unwrap_or(cur_gf);
            let cur_asc_sf = unsafe { rd::<u32>(b + RVA_ANIM_SCENE_SYS_FRAME) }.unwrap_or(cur_sf);
            d_gm = cur_gm.wrapping_sub(PAUSE_START_GAME_MS.load(Ordering::Acquire));
            let d_um = cur_um.wrapping_sub(PAUSE_START_UNSCALED_MS.load(Ordering::Acquire));
            d_gf = cur_gf.wrapping_sub(PAUSE_START_FRAME.load(Ordering::Acquire));
            let _d_sf = cur_sf.wrapping_sub(PAUSE_START_SYS_FRAME.load(Ordering::Acquire));
            let d_asc_gf = cur_asc_gf.wrapping_sub(PAUSE_START_ASC_GAME_FRAME.load(Ordering::Acquire));
            let d_asc_sf = cur_asc_sf.wrapping_sub(PAUSE_START_ASC_SYS_FRAME.load(Ordering::Acquire));
            if d_gm < 3_600_000 {
                SCRIPT_GAME_TIME_OFFSET_MS.fetch_add(u64::from(d_gm), Ordering::AcqRel);
            }
            if d_um < 3_600_000 {
                SCRIPT_UNSCALED_TIME_OFFSET_MS.fetch_add(u64::from(d_um), Ordering::AcqRel);
            }
            if d_gf < 500_000 {
                SCRIPT_FRAME_OFFSET.fetch_add(u64::from(d_gf), Ordering::AcqRel);
            }
            if d_gm < 3_600_000 && d_asc_gf < 500_000 {
                (shifted_scenes, shifted_convs) =
                    unsafe { shift_active_mission_deadlines(b, d_gm, d_um, d_asc_gf, d_asc_sf) };
            }
            let _ = unsafe { log_active_conversations("resume") };
        }
        // 2) Unfreeze nearby vehicles/NPCs (Bert + truck) and drain queued actor unlocks, Mandy
        //    position restore, hidden prop restores, and atomic outfit restore BEFORE CAnimScene,
        //    CConversationDirector, audio, or scrThread tick again!
        let (unfroze_vehs, unfroze_npcs) = unfreeze_mandy_block_entities();
        crate::audio::tick_on_main_thread(crate::now_ms());
        crate::undress::pump_under_natives_lock();
        clear_all_frozen_task_peds();
        crate::undress::clear_all_locked_pos_peds();
        WAS_PAUSED.store(false, Ordering::Release);
        let (ev_skips, ent_skips, task_skips, anim_skips) = pause_skip_counts();
        let pos_blocks = crate::undress::pos_block_count();
        tracing::info!(
            "intimacy: resumed full mission engine (skipped: events_stage={ev_skips}, entity_stage={ent_skips}, ai_tasks={task_skips}, anim_dir={anim_skips}, pos_blocks={pos_blocks}; compensated +{d_gm}ms/+{d_gf}f, shifted scenes={shifted_scenes} convs={shifted_convs}, unfroze vehs={unfroze_vehs} npcs={unfroze_npcs})"
        );
    }

    let orig_addr = ORIG_SCR_UPDATE_ALL.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(u32) = unsafe { std::mem::transmute(orig_addr) };
        orig(ins_count);
    }

    // Always drain pending clothing restoration / toasts even if no script called RVA_NATIVES_LOCK this frame.
    if crate::undress::has_work() {
        crate::undress::pump_under_natives_lock();
    }
    if crate::audio::has_work() {
        crate::audio::tick_on_main_thread(crate::now_ms());
    }
}

/// Records that the player completed a Pipework kitchen scene so resuming Pipework outro dialogue
/// does not immediately re-open the choice modal and re-pause the mission right after exiting.
pub fn mark_completed_mission_scene(now_ms: u64) {
    PENDING_MODAL_AT_MS.store(0, Ordering::Release);
    DECLINED_UNTIL_MS.store(now_ms.saturating_add(COMPLETED_SCENE_COOLDOWN_MS), Ordering::Release);
}

/// Records that the player explicitly picked "Not Now" on the native kitchen choice dialog,
/// unfreezing the actors, resuming the Pipework mission script, and pausing automatic re-prompting.
pub fn mark_declined(now_ms: u64) {
    PENDING_MODAL_AT_MS.store(0, Ordering::Release);
    release_modal_pause_token();
    crate::undress::request_unlock_all();
    set_mission_paused(false);
    DECLINED_UNTIL_MS.store(now_ms.saturating_add(DECLINE_COOLDOWN_MS), Ordering::Release);
}

/// Polled each frame from `lib.rs::tick()` to fire a delayed cigar-box modal (`ig7_crash1_10 + 6.0s`)
/// right as Mandy opens the wooden cigar box on the kitchen counter.
pub fn poll_pending_modal() {
    if !TRIGGER_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let due = PENDING_MODAL_AT_MS.load(Ordering::Acquire);
    if due == 0 {
        return;
    }
    let now = crate::now_ms();
    if now < due {
        return;
    }
    if PENDING_MODAL_AT_MS
        .compare_exchange(due, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    if crate::is_scene_active() || crate::native_ui::is_modal_open() {
        return;
    }
    let declined_until = DECLINED_UNTIL_MS.load(Ordering::Acquire);
    let last_auto = LAST_AUTO_MODAL_MS.load(Ordering::Acquire);
    if now < declined_until || (last_auto != 0 && now.saturating_sub(last_auto) < AUTO_MODAL_COOLDOWN_MS) {
        return;
    }
    if let Some(player) = local_player_ped() {
        if let Some(ppos) = entity_world_pos(player) {
            if is_in_mandy_house(ppos) {
                if let Some((mandy, _)) = find_mandy_near(player, ppos, 14.0) {
                    LAST_AUTO_MODAL_MS.store(now, Ordering::Release);
                    crate::undress::request_freeze_for_modal(player, mandy);
                    set_mission_paused(true);
                    crate::native_ui::open_kitchen_choice_modal(true);
                    tracing::info!("intimacy: COM_KBOS_NEIGHB cigar-box open beat reached -> paused all mission scripts, froze actors & opened native GTA 6 choice modal");
                }
            }
        }
    }
}

unsafe fn read_cstr_lower(ptr: usize, buf: &mut [u8; 96]) -> &str {
    if !is_valid_ptr(ptr) {
        return "";
    }
    let mut len = 0usize;
    while len < buf.len() {
        let Some(b) = (unsafe { rd::<u8>(ptr + len) }) else { break };
        if b == 0 {
            break;
        }
        buf[len] = b.to_ascii_lowercase();
        len += 1;
    }
    std::str::from_utf8(&buf[..len]).unwrap_or("")
}

pub(crate) fn is_mandy_early_pre_sink_cue(s: &str) -> bool {
    s.contains("com_kbos_nbr_ig1_")
        || s.contains("com_kbos_nbr_ig2_")
        || s.contains("com_kbos_nbr_gottoolbox")
        || s.contains("com_kbos_nbr_ig6_flirt")
        || s.contains("com_kbos_nbr_drop_plunger")
        || s.contains("com_kbos_nbr_plungeralt")
}

pub(crate) fn is_mandy_sink_or_crash_cue(s: &str) -> bool {
    s.contains("com_kbos_nbr_sink_ent")
        || s.contains("com_kbos_nbr_sink_started")
        || s.contains("com_kbos_nbr_sink_hurry")
        || s.contains("com_kbos_nbr_sinkalt")
        || s.contains("com_kbos_nbr_ig5_sink_bant")
        || s.contains("com_kbos_nbr_ig5_finger")
        || s.contains("com_kbos_nbr_plumbing")
        || s.contains("com_kbos_nbr_ig7_crash")
        || s.contains("com_kbos_nbr_crash_complain")
        || s.contains("com_kbos_nbr_crash_rant")
}

/// Verified from live `play.log` (`02:24:01.608Z`) & `com_kbos_nbr_ig7_crash1.awc` durations:
/// `ig7_crash1_1..9` (19.0 s) is Bert crashing outside; `ig7_crash1_10..16` (`com_kbos_nbrau_aana..aang`,
/// 18.2 s) is Mandy returning to the kitchen counter and opening the wooden cigar box for Jason.
pub(crate) fn is_mandy_cigar_box_start_cue(s: &str) -> bool {
    s.contains("com_kbos_nbr_ig7_crash1_10") || s.contains("com_kbos_nbrau_aana")
}

pub(crate) fn is_mandy_kitchen_choice_context(s: &str, saw_sink_or_crash: bool) -> bool {
    // Only actual post-sink kitchen cigar-box outro cues may open the modal; bedroom-area idle/door
    // lines (`mandybedilo`, `bedroomdoor`, `returnbedroom`) can fire BEFORE fixing the sink when
    // walking past Mandy's bedroom and must NEVER trigger the modal.
    let explicit_post_sink = s.contains("mandyoutropos")
        || s.contains("moutropostalk")
        || s.contains("mandyoutroneg")
        || s.contains("moutronegtalk")
        || s.contains("mandyendidle")
        || s.contains("outro_return")
        || (s.contains("com_kbos_nbr") && s.contains("outro"));
    if explicit_post_sink {
        return true;
    }
    saw_sink_or_crash && s.contains("ig8_conv")
}

/// Selective box/post-box rejection & rant lines muted ONLY while the Pipework choice modal or
/// intimacy scene is active (leaving all earlier and later mission dialogue 100% intact).
pub(crate) fn is_mandy_reject_context(s: &str) -> bool {
    s.contains("com_kbos_nbr")
        || s.contains("com_kbos_nbrau")
        || s.contains("mandyoutroneg")
        || s.contains("moutronegtalk")
}

/// Detour of `aud_speech_line_play_q(line, params) -> u8` (`0x141AA9BB0`).
pub extern "system" fn hook_speech_line_play(line: usize, params: usize) -> u8 {
    if TRIGGER_ENABLED.load(Ordering::Relaxed) && is_valid_ptr(line) {
        let desc = unsafe { rd::<usize>(line + 48) }.unwrap_or(0);
        if is_valid_ptr(desc) {
            let p0 = unsafe { rd::<usize>(desc) }.unwrap_or(0);
            let p1 = unsafe { rd::<usize>(desc + 8) }.unwrap_or(0);
            let mut b0 = [0u8; 96];
            let mut b1 = [0u8; 96];
            let s0 = unsafe { read_cstr_lower(p0, &mut b0) };
            let s1 = unsafe { read_cstr_lower(p1, &mut b1) };

            let muted_window = SUPPRESS_REJECT.load(Ordering::Relaxed) || crate::native_ui::is_modal_open();
            let is_kbos = s0.contains("com_kbos_nbr") || s1.contains("com_kbos_nbr");
            if is_kbos {
                if !muted_window {
                    tracing::info!("intimacy[kbos]: speech cue=({s0} / {s1})");
                }
                if is_mandy_early_pre_sink_cue(s0) || is_mandy_early_pre_sink_cue(s1) {
                    SAW_SINK_OR_CRASH.store(false, Ordering::Release);
                    PENDING_MODAL_AT_MS.store(0, Ordering::Release);
                    DECLINED_UNTIL_MS.store(0, Ordering::Release);
                } else if is_mandy_sink_or_crash_cue(s0) || is_mandy_sink_or_crash_cue(s1) {
                    SAW_SINK_OR_CRASH.store(true, Ordering::Release);
                }
            }

            if muted_window && (is_mandy_reject_context(s0) || is_mandy_reject_context(s1)) {
                let now = crate::now_ms();
                let prev = LAST_MUTE_LOG_MS.load(Ordering::Relaxed);
                if now.saturating_sub(prev) >= 3_000
                    && LAST_MUTE_LOG_MS
                        .compare_exchange(prev, now, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                {
                    tracing::info!("intimacy: muted Pipework cue ({s0} / {s1}) while choice/scene active");
                }
                return 0;
            }

            // Primary trigger: `ig7_crash1_10` starts the 18s cigar-box kitchen counter sequence.
            // Let ALL `ig7_crash1_10..16` lines queue normally in `CConversation` (do NOT abort
            // `12..16` with `return 0`!), then at +6.0s pause `CConversationDirector` AND Rockstar's
            // native `audSoundManager` gameplay timer groups (`0x14AA31A80`) so `ig7_crash1` freezes
            // silently mid-conversation and resumes seamlessly after the scene ends.
            if !crate::is_scene_active()
                && !crate::native_ui::is_modal_open()
                && (is_mandy_cigar_box_start_cue(s0) || is_mandy_cigar_box_start_cue(s1))
            {
                let now = crate::now_ms();
                let declined_until = DECLINED_UNTIL_MS.load(Ordering::Acquire);
                let last_auto = LAST_AUTO_MODAL_MS.load(Ordering::Acquire);
                if now >= declined_until
                    && (last_auto == 0 || now.saturating_sub(last_auto) >= AUTO_MODAL_COOLDOWN_MS)
                    && PENDING_MODAL_AT_MS.load(Ordering::Acquire) == 0
                {
                    PENDING_MODAL_AT_MS.store(now.saturating_add(CIGAR_BOX_OPEN_DELAY_MS), Ordering::Release);
                    tracing::info!(
                        "intimacy: COM_KBOS_NEIGHB cigar-box cue ({s0} / {s1}) -> scheduled native GTA 6 choice modal in {:.1}s",
                        CIGAR_BOX_OPEN_DELAY_MS as f32 / 1000.0
                    );
                }
            }

            let post_sink = SAW_SINK_OR_CRASH.load(Ordering::Acquire);
            if !crate::is_scene_active()
                && !crate::native_ui::is_modal_open()
                && PENDING_MODAL_AT_MS.load(Ordering::Acquire) == 0
                && (is_mandy_kitchen_choice_context(s0, post_sink) || is_mandy_kitchen_choice_context(s1, post_sink))
            {
                let now = crate::now_ms();
                let declined_until = DECLINED_UNTIL_MS.load(Ordering::Acquire);
                let last_auto = LAST_AUTO_MODAL_MS.load(Ordering::Acquire);
                if now >= declined_until && (last_auto == 0 || now.saturating_sub(last_auto) >= AUTO_MODAL_COOLDOWN_MS)
                {
                    if let Some(player) = local_player_ped() {
                        if let Some(ppos) = entity_world_pos(player) {
                            if is_in_mandy_house(ppos) {
                                if let Some((mandy, _)) = find_mandy_near(player, ppos, 14.0) {
                                    LAST_AUTO_MODAL_MS.store(now, Ordering::Release);
                                    crate::undress::request_freeze_for_modal(player, mandy);
                                    set_mission_paused(true);
                                    crate::native_ui::open_kitchen_choice_modal(true);
                                    tracing::info!(
                                        "intimacy: COM_KBOS_NEIGHB kitchen/box cue ({s0} / {s1}) -> paused all mission scripts, froze actors & opened native GTA 6 choice modal"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let orig_addr = ORIG_SPEECH_PLAY.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize, usize) -> u8 = unsafe { std::mem::transmute(orig_addr) };
        orig(line, params)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitchen_box_outro_cues_only_open_native_choice_modal_after_sink() {
        // Pre-sink plunger/toolbox, early flirt & bedroom-area cues must NEVER open the modal.
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_gottoolbox1_1", false));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_ig6_flirt_ent_1", false));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_ig6_flirt_ent_1", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_ig6_flirt_m_1", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_flirt_j_1", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_ig5_finger_1", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_bert_flee", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_mandybedilo_1_1", false));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_mandybedilo_1_1", true));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_bedroomdoor1_1", false));
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_returnbedroom_1", false));

        // `ig8_conv` only opens after sink/crash beat is observed.
        assert!(!is_mandy_kitchen_choice_context("com_kbos_nbr_ig8_conv_1", false));
        assert!(is_mandy_kitchen_choice_context("com_kbos_nbr_ig8_conv_1", true));
        assert!(is_mandy_sink_or_crash_cue("com_kbos_nbr_sink_started_1"));
        assert!(is_mandy_sink_or_crash_cue("com_kbos_nbr_ig7_crash1_1"));
        assert!(is_mandy_early_pre_sink_cue("com_kbos_nbr_gottoolbox1_1"));

        // Cigar-box opening sequence cue (`ig7_crash1_10` / `com_kbos_nbrau_aana`) triggers delayed modal,
        // while `ig7_crash1_1..9` (Bert's crash outside) only arms the post-sink flag.
        assert!(is_mandy_cigar_box_start_cue("com_kbos_nbr_ig7_crash1_10"));
        assert!(is_mandy_cigar_box_start_cue("com_kbos_nbrau_aana"));
        assert!(!is_mandy_cigar_box_start_cue("com_kbos_nbr_ig7_crash1_1"));
        assert!(!is_mandy_cigar_box_start_cue("com_kbos_nbr_ig7_crash1_9"));

        // Explicit cigar-box outro cues always open the modal (even on a post-sink reload).
        assert!(is_mandy_kitchen_choice_context("com_kbos_nbr_mandyoutropos", false));
        assert!(is_mandy_kitchen_choice_context("com_kbos_nbr_moutropostalk", false));
        assert!(is_mandy_kitchen_choice_context("com_kbos_nbr_outro_return", false));
        assert!(is_mandy_reject_context("com_kbos_nbr_mandyoutroneg"));
        assert!(is_mandy_reject_context("com_kbos_nbr_moutronegtalk"));
        assert!(is_mandy_reject_context("com_kbos_nbr_leave_house_1"));
        assert!(is_in_mandy_block(Vec3::new(-2218.5, -5452.5, 3.68)));
        assert!(!is_in_mandy_block(Vec3::new(0.0, 0.0, 4.0)));
    }
}
